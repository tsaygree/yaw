// Release inputs and outputs, never executed. The NSIS payload is compressed, so the app must
// also pass in its own right immediately before bundling.
import { lstatSync, readdirSync, readFileSync, realpathSync } from 'node:fs';
import { join, resolve } from 'node:path';

export const ARM64 = 'aarch64-pc-windows-msvc';

/** Cargo accepts a unit separator between arguments, including ones with spaces in a path. */
export function releaseEnv(env, root, home) {
  const separator = '\x1f';
  const inherited = env.CARGO_ENCODED_RUSTFLAGS ?? env.RUSTFLAGS?.trim().split(/\s+/).join(separator);
  const cargo = env.CARGO_HOME ? resolve(root, env.CARGO_HOME) : join(home, '.cargo');
  const mappings = new Map();
  for (const [source, destination] of [
    [home, '/yaw-home'],
    [root, '/yaw-src'],
    [cargo, '/yaw-cargo'],
    [join(cargo, 'registry', 'src'), '/yaw-deps'],
  ]) {
    const paths = [source];
    try {
      paths.push(realpathSync.native(source));
    } catch {
      // Cargo may not have created its cache yet.
    }
    for (const path of paths) {
      mappings.set(path, destination);
      mappings.set(path.replaceAll('\\', '/'), destination);
    }
  }
  // rustc uses the last matching prefix. A checkout or a registry can live under another root.
  const flags = inherited ? [inherited] : [];
  for (const [from, to] of [...mappings].sort(([a], [b]) => a.length - b.length)) {
    flags.push(`--remap-path-prefix=${from}=${to}`);
  }
  return { CARGO_ENCODED_RUSTFLAGS: flags.join(separator) };
}

// Rust can concatenate constants without a delimiter before a path. An extra separator or
// file extension distinguishes these from a scheme suffix and short binary fragments.
// For a single directory, require a complete string. Compressed bytes can look like a
// drive followed by a few letters in the middle of otherwise non-text data.
const RULES = [
  ['drive path', /[a-z]:[\\/][\p{L}\p{N}_. -]{1,255}(?:[\\/][\p{L}\p{N}_.-]|\.[a-z]{2,})/iu],
  ['drive path', /(?<!\w)[a-z]:[\\/][\w-][\w -]{2,254}(?=[\0"']|$)/i],
  ['network share', /\\\\[\w-][\w.-]*\\+[\w$.-]+/],
  ['home directory', /[\\/](?:Users|home)[\\/][\p{L}\p{N}_.-]+/iu],
  ['Cargo cache', /(?:\.cargo[\\/](?:registry|git)|registry[\\/](?:src|cache))\b/i],
  ['build directory', /(?<!\/yaw-src)[\\/]target[\\/](?:[\w-]+[\\/])?(?:release|debug)\b/i],
  ['debug symbols', /[\\/][\p{L}\p{N}_. -]{1,255}\.pdb/iu],
];

export function binaryFindings(kind, bytes) {
  if (kind !== 'app' && kind !== 'installer') return ['unsupported release output'];
  const out = new Set();
  // Bound decoding memory and overlap the windows so paths spanning the join are visible.
  const stride = 1024 * 1024;
  for (let start = 0; start < bytes.length; start += stride) {
    const chunk = bytes.subarray(start, start + stride + 4096);
    for (const raw of [chunk.toString('utf8'), chunk.toString('utf16le'), chunk.toString('utf16le', 1)]) {
      // Public URLs can also contain a home or build segment. Stop before any concatenated drive.
      const text = raw.replace(/(?:https?|wss?):\/\/(?:(?![a-z]:)[\w./%~-])+/gi, ' ');
      for (const [label, pattern] of RULES) {
        if (pattern.test(text)) out.add(`${kind}: ${label}`);
      }
    }
  }
  return [...out];
}

/** Inspect every file the release upload glob can select, including stale extra installers. */
export function checkOutputs(root, kind, target) {
  if (target !== undefined && target !== ARM64) return ['unsupported release target'];
  if (kind !== 'app' && kind !== 'installer') return ['unsupported release output'];
  const failed = `${kind}: missing or unreadable release output`;
  try {
    let dir = root;
    const parts = ['target', ...(target ? [target] : []), 'release'];
    if (kind === 'installer') parts.push('bundle', 'nsis');
    for (const part of parts) {
      dir = join(dir, part);
      if (!lstatSync(dir).isDirectory()) return [failed];
    }
    const names = kind === 'app' ? ['yaw.exe'] : readdirSync(dir).filter((n) => /-setup\.exe$/i.test(n));
    if (!names.length) return [failed];
    const out = new Set();
    for (const name of names) {
      const file = join(dir, name);
      if (!lstatSync(file).isFile()) {
        out.add(failed);
        continue;
      }
      const bytes = readFileSync(file);
      if (!bytes.length) out.add(failed);
      for (const finding of binaryFindings(kind, bytes)) out.add(finding);
    }
    return [...out];
  } catch {
    return [failed];
  }
}
