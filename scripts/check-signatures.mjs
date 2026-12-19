// Verify existing Windows release outputs without executing them (docs/RELEASING.md).
// Usage: node scripts/check.mjs verify-signatures
import { spawnSync } from 'node:child_process';
import { closeSync, lstatSync, openSync, readdirSync, realpathSync } from 'node:fs';
import { homedir } from 'node:os';
import { delimiter, isAbsolute, join, parse, relative, resolve, sep } from 'node:path';
import { ARM64 } from './check-artifacts.mjs';
import { versionOf } from './check-release.mjs';
import { isMain, ROOT, report } from './lib.mjs';

// Inspect each component before descending. A link or junction fails the directory check.
function directory(base, parts) {
  let dir = base;
  for (const part of parts) {
    dir = join(dir, part);
    if (!lstatSync(dir).isDirectory()) return;
  }
  return dir;
}

function readableFile(dir, name) {
  const file = join(dir, name);
  const stat = lstatSync(file);
  if (!stat.isFile() || !stat.size) return;
  closeSync(openSync(file, 'r'));
  return file;
}

function outside(root, file) {
  const path = relative(root, file);
  return isAbsolute(path) || path === '..' || path.startsWith(`..${sep}`);
}

function findSignTool(root, programFiles) {
  if (typeof programFiles !== 'string' || !isAbsolute(programFiles)) return;
  // A rooted Windows path with no drive still depends on the process's current drive.
  if (sep === '\\' && parse(programFiles).root.length === 1) return;
  const base = resolve(programFiles);
  if (!outside(root, base)) return;
  const drive = parse(base).root;
  const bin = directory(drive, [...base.slice(drive.length).split(sep), 'Windows Kits', '10', 'bin']);
  if (!bin) return;
  const versions = readdirSync(bin)
    .filter((v) => /^\d+(?:\.\d+){3}$/.test(v))
    .sort((a, b) => b.localeCompare(a, 'en', { numeric: true }));
  for (const version of versions) {
    try {
      const dir = directory(bin, [version, 'x64']);
      if (!dir || !outside(root, dir)) continue;
      const tool = readableFile(dir, 'signtool.exe');
      if (tool && outside(realpathSync.native(root), realpathSync.native(tool))) return tool;
    } catch {
      // An installed SDK version may lack the x64 signing tools.
    }
  }
}

function releaseFile(root, arch, kind, version) {
  const parts = ['target', ...(arch === 'arm64' ? [ARM64] : []), 'release'];
  if (kind === 'installer') parts.push('bundle', 'nsis');
  try {
    const dir = directory(root, parts);
    if (!dir) return;
    if (kind === 'app') return readableFile(dir, 'yaw.exe');
    const expected = `YAW_${version}_${arch}-setup.exe`;
    const setups = readdirSync(dir).filter((name) => /-setup\.exe$/i.test(name));
    if (setups.length === 1 && setups[0] === expected) return readableFile(dir, expected);
  } catch {
    // Missing and unreadable inputs get the same target-specific finding.
  }
}

export function checkSignatures({
  root = ROOT,
  platform = process.platform,
  env = process.env,
  run = spawnSync,
} = {}) {
  if (platform !== 'win32') return ['signature verification requires Windows'];
  const pin = env?.YAW_SIGNER_THUMBPRINT;
  if (typeof pin !== 'string' || !/^[0-9a-f]{40}$/i.test(pin))
    return ['one approved signer thumbprint is required'];

  let tool;
  try {
    tool = findSignTool(root, env['ProgramFiles(x86)']);
  } catch {
    // Never fall back to PATH or the checkout.
  }
  if (!tool) return ['Windows SDK SignTool unavailable'];

  const invoke = (command, args) => {
    try {
      const result = run(command, args, {
        cwd: root,
        env: { ...env, PATH: [env.PATH, join(homedir(), '.cargo', 'bin')].filter(Boolean).join(delimiter) },
        shell: false,
        windowsHide: true,
        encoding: 'utf8',
        stdio: 'pipe',
        timeout: 60_000,
      });
      if (Number.isInteger(result?.status) && !result.error && !result.signal) return result;
    } catch {
      // Child output and exceptions can contain paths and certificate data.
    }
  };

  const metadata = invoke('cargo', ['metadata', '--no-deps', '--format-version', '1', '--locked']);
  if (metadata?.status !== 0) return ['could not read locked Cargo metadata'];
  let version;
  try {
    version = versionOf(JSON.parse(metadata.stdout));
  } catch {
    return ['invalid Cargo metadata'];
  }
  if (!version || !/^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/.test(version))
    return ['missing or invalid stable yaw version'];

  const findings = [];
  const files = [];
  for (const arch of ['x64', 'arm64']) {
    for (const kind of ['app', 'installer']) {
      const label = `${arch} ${kind}`;
      const file = releaseFile(root, arch, kind, version);
      if (file) files.push({ label, file });
      else findings.push(`${label}: invalid release input`);
    }
  }
  if (findings.length) return findings;

  // /tw makes an absent timestamp a warning. Only exit zero is a pass, regardless of locale.
  for (const { label, file } of files) {
    const result = invoke(tool, ['verify', '/pa', '/all', '/v', '/tw', '/sha1', pin, file]);
    if (!result) findings.push(`${label}: SignTool could not run`);
    else if (result.status !== 0) findings.push(`${label}: signature verification failed`);
  }
  return findings;
}

if (isMain(import.meta.url))
  report('signatures', process.argv.length === 2 ? checkSignatures() : ['usage: no arguments accepted']);
