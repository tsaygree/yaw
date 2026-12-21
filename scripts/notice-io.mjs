// Build-only inputs. Never print paths, upstream text, redirect URLs or child diagnostics.
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import {
  lstatSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  realpathSync,
  renameSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { dirname, isAbsolute, join, parse, relative, resolve, sep } from 'node:path';
import { ROOT } from './lib.mjs';

export const hash = (bytes) => createHash('sha256').update(bytes).digest('hex');

export function requireMatch(ok) {
  if (!ok) throw new Error('Notice verification failed');
}

export function verified(bytes, digest) {
  requireMatch(Buffer.isBuffer(bytes) && bytes.length && hash(bytes) === digest);
  return bytes;
}

export function safeName(name) {
  requireMatch(
    typeof name === 'string' &&
      name
        .split('/')
        .every(
          (part) =>
            /^[\w.@+() -]+$/.test(part) &&
            !/[. ]$/.test(part) &&
            !/^(?:con|prn|aux|nul|com\d|lpt\d)(?:\.|$)/i.test(part),
        ),
  );
  return name;
}

// A Windows temp directory may use short names. Compare canonical parents
// instead of requiring the same spelling, and check every ancestor for links.
function sameParent(path) {
  return relative(dirname(realpathSync.native(path)), realpathSync.native(dirname(path))) === '';
}

export function directory(path, create = false) {
  requireMatch(isAbsolute(path) && resolve(path) === path);
  const root = parse(path).root;
  let current = root;
  for (const part of relative(root, path).split(sep).filter(Boolean)) {
    current = join(current, part);
    if (create && !lstatSync(current, { throwIfNoEntry: false })) mkdirSync(current);
    requireMatch(lstatSync(current).isDirectory() && sameParent(current));
  }
  return path;
}

export function regular(path, { cargoApp = false } = {}) {
  directory(dirname(path));
  const stat = lstatSync(path);
  // Cargo exposes the release app as a second name for its build output.
  // Only this read-only comparison input can have another hard link.
  requireMatch(
    stat.isFile() &&
      (stat.nlink === 1 || (cargoApp && stat.nlink === 2)) &&
      stat.size > 0 &&
      sameParent(path),
  );
  return path;
}

export const read = (path) => readFileSync(regular(path));

export function walk(dir) {
  directory(dir);
  const names = [];
  function collect(parent) {
    const seen = new Set();
    for (const item of readdirSync(join(dir, parent), { withFileTypes: true })) {
      const rel = parent ? `${parent}/${item.name}` : item.name;
      safeName(rel);
      const key = item.name.toLowerCase();
      requireMatch(!seen.has(key));
      seen.add(key);
      if (item.isDirectory()) {
        directory(join(dir, rel));
        collect(rel);
      } else {
        requireMatch(item.isFile() && lstatSync(join(dir, rel)).nlink === 1);
        names.push(rel);
      }
    }
    if (parent) requireMatch(seen.size);
  }
  collect('');
  return names.sort();
}

export function checkTree(dir, tree) {
  const pairs = walk(dir).map((name) => [name, hash(readFileSync(join(dir, name)))]);
  requireMatch(pairs.length && hash(JSON.stringify(pairs)) === tree);
}

export function execute(command, args, { run = spawnSync, maxBuffer = 32 * 1024 * 1024 } = {}) {
  const result = run(command, args, {
    cwd: ROOT,
    windowsHide: true,
    shell: false,
    stdio: ['ignore', 'pipe', 'pipe'],
    timeout: 90000,
    maxBuffer,
  });
  requireMatch(
    result.status === 0 &&
      !result.error &&
      !result.signal &&
      result.stderr?.length === 0 &&
      Buffer.isBuffer(result.stdout) &&
      result.stdout.length <= maxBuffer,
  );
  return result.stdout;
}

// Callers supply fixed HTTPS endpoints or coordinates pinned before interpolation.
// Only the two GitHub release assets need a signed redirect.
export async function download(url, sha256) {
  const signal = AbortSignal.timeout(60000);
  const get = (address) => fetch(address, { redirect: 'manual', credentials: 'omit', signal });
  let response = await get(url);
  if (response.status === 302 && url.startsWith('https://github.com/tauri-apps/')) {
    const redirect = new URL(response.headers.get('location'));
    requireMatch(
      redirect.origin === 'https://release-assets.githubusercontent.com' &&
        redirect.pathname.startsWith('/github-production-release-asset/') &&
        !redirect.username &&
        !redirect.password,
    );
    await response.body?.cancel();
    response = await get(redirect);
  }
  const limit = 16 * 1024 * 1024;
  requireMatch(response.status === 200 && Number(response.headers.get('content-length')) <= limit);
  const parts = [];
  let size = 0;
  for await (const chunk of response.body) {
    size += chunk.length;
    requireMatch(size <= limit);
    parts.push(chunk);
  }
  return verified(Buffer.concat(parts), sha256);
}

export function tar(...args) {
  return execute(join(process.env.SystemRoot, 'System32', 'tar.exe'), args);
}

// Windows tar needs a seekable file for ZIPs. Only parse a verified, private copy.
export function fromArchive(parent, bytes, sha256, consume) {
  const temp = mkdtempSync(join(directory(parent), 'input-'));
  try {
    const archive = join(temp, 'archive');
    writeFileSync(archive, verified(bytes, sha256), { flag: 'wx' });
    verified(read(archive), sha256);
    const names = tar('-tf', archive).toString().trimEnd().split(/\r?\n/);
    return consume((name) => {
      requireMatch(names.filter((entry) => entry === name).length === 1);
      return tar('-xOf', archive, safeName(name));
    });
  } finally {
    rmSync(temp, { recursive: true, force: true });
  }
}

export async function ensureTool({ root, dir, sha256, tree, download, unpack }) {
  const dest = join(directory(root), safeName(dir));
  const parent = directory(dirname(dest), true);
  if (!lstatSync(dest, { throwIfNoEntry: false })) {
    const bytes = verified(await download(), sha256);
    const temp = mkdtempSync(join(directory(parent), 'tool-'));
    try {
      const archive = join(temp, 'tool.zip');
      writeFileSync(archive, bytes, { flag: 'wx' });
      verified(read(archive), sha256);
      const fresh = directory(join(temp, 'tree'), true);
      await unpack(archive, fresh);
      checkTree(fresh, tree);
      requireMatch(!lstatSync(dest, { throwIfNoEntry: false }));
      renameSync(fresh, dest);
    } finally {
      rmSync(temp, { recursive: true, force: true });
    }
  }
  checkTree(dest, tree);
}
