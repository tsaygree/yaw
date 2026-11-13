// Helpers shared by the check scripts. No dependencies beyond Node itself.
import { spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

export const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..');

/** True when the module at `url` is the script node was started with. */
export function isMain(url) {
  return Boolean(process.argv[1]) && fileURLToPath(url) === process.argv[1];
}

/** Runs a command without a shell and returns its stdout; throws with stderr on failure. */
export function capture(command, args, options = {}) {
  const r = spawnSync(command, args, {
    cwd: ROOT,
    encoding: 'utf8',
    maxBuffer: 256 * 1024 * 1024,
    windowsHide: true,
    ...options,
  });
  if (r.error) throw r.error;
  if (r.status !== 0) throw new Error(`${command} ${args.join(' ')} failed:\n${r.stderr || r.stdout}`);
  return r.stdout;
}

/** Tracked files plus new files git does not ignore, relative to the repository root, with / separators. */
export function repoFiles() {
  const list = (args) =>
    capture('git', ['ls-files', '-z', ...args])
      .split('\0')
      .filter(Boolean);
  return [...new Set([...list(['--cached']), ...list(['--others', '--exclude-standard'])])].sort();
}

export function readJson(path) {
  return JSON.parse(readFileSync(path, 'utf8'));
}

/**
 * Prints findings ("<where>: <what>") and sets the exit code. A finding never contains the matched
 * text itself, so a leaked secret is not repeated in CI logs.
 */
export function report(name, findings) {
  if (findings.length === 0) {
    console.log(`${name}: ok`);
    return;
  }
  console.error(`${name}: ${findings.length} problem(s)`);
  for (const f of findings) console.error(`  ${f}`);
  process.exitCode = 1;
}
