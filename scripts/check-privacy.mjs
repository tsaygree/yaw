// Nothing private or machine-specific in the repository (DESIGN.md §8 "Repository"). Scans tracked files
// and new files git does not ignore for:
// - local paths, private addresses and internal origins;
// - email addresses other than example and no-reply ones;
// - private keys and common token formats;
// - explicit private terms, plus this machine's user and computer names outside CI;
// - files that must never be committed: real settings, signing material, development-pipeline files.
// It complements gitleaks in CI. Findings name the file and line only, never the matched text.
// Usage: node scripts/check-privacy.mjs
import { lstatSync, readFileSync, realpathSync, statSync } from 'node:fs';
import { isIPv4, isIPv6 } from 'node:net';
import { hostname, userInfo } from 'node:os';
import { basename, isAbsolute, join, relative, sep } from 'node:path';
import { isMain, ROOT, repoFiles, report } from './lib.mjs';

const PLACEHOLDER_USERS = new Set(['public', 'default', 'runner', 'runneradmin', 'you', 'user', 'username']);
const DRIVE = /(?<![\p{L}\p{N}_])([a-z]):([\\/]+)/giu;
const UNIX_HOME = /(?<![\w.:/-])\/(?:Users|home)\/([^/\s"'`<>]+)/g;
const EMAIL = /(?<![\w.+-])[\w.+-]+@((?:[\w-]+\.)+[A-Za-z]{2,})(?![\w-])/g;
const ALLOWED_EMAIL_DOMAIN =
  /(^|\.)(example\.(com|org|net)|invalid|test|example|localhost|users\.noreply\.github\.com)$/i;
const ALLOWED_EMAILS = new Set(['git@github.com']);
const SECRETS = [
  [new RegExp(`-----BEGIN (?:[A-Z0-9]+ )*${'PRIVATE'} KEY-----`), 'a private key'],
  [/\bgh[pousr]_[A-Za-z0-9]{36,}\b/, 'a GitHub token'],
  [/\bgithub_pat_[A-Za-z0-9_]{40,}\b/, 'a GitHub token'],
  [/\bAKIA[0-9A-Z]{16}\b/, 'an AWS access key'],
];
const GENERIC_NAMES = new Set([
  'user',
  'admin',
  'administrator',
  'runner',
  'root',
  'owner',
  'test',
  'home',
  'desktop',
  'localhost',
]);
const BINARY =
  /\.(png|ico|jpe?g|jfif|jxr|gif|webp|bmp|tiff?|avif|heic|heif|apng|jxl|woff2?|ttf|exe|dll|pdb|zip)$/i;

/** Why a path must never be committed, or null. */
export function forbiddenPath(path) {
  const name = basename(path).toLowerCase();
  const segments = path.toLowerCase().split('/');
  if (
    segments.some((s) => s === 'target' || s === 'node_modules') ||
    /^(?:ui\/dist(?:-browser)?|src-tauri\/gen)\//i.test(path)
  )
    return 'build output or installed dependencies';
  if (['config.json', 'state.json', 'config.broken.json'].includes(name)) return 'real YAW settings or state';
  if (/\.(pfx|p12|snk|cer|key|pem)$/i.test(name)) return 'signing or key material';
  if (/^\.env(\.|$)/.test(name)) return 'a local environment file';
  if (
    segments.some((s) => ['.claude', '.agents', '.beads', 'runs'].includes(s) || s.endsWith('-orchestration'))
  ) {
    return 'a development-pipeline or agent-tool file';
  }
  if (['protocol.md', 'orchestrator.md', 'state.md', 'run.json', 'final-report.md'].includes(name)) {
    return 'a development-pipeline file';
  }
  if (/^c\d+-(plan-v\d+|review-v\d+|spec|red-report|coding-report|test-report)\.md$/.test(name)) {
    return 'a development-pipeline report';
  }
  return null;
}

/** The local identities to look for: this machine's user name and computer name (not in CI). */
export function localIdentities(env = process.env) {
  if (env.CI) return [];
  const names = [];
  try {
    names.push(userInfo().username);
  } catch {
    // No user information on this system: nothing to look for.
  }
  names.push(hostname());
  return names.filter((n) => n && n.length >= 4 && !GENERIC_NAMES.has(n.toLowerCase()));
}

const escapeRegExp = (s) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');

function outside(root, path) {
  const rel = relative(root, path);
  return rel === '..' || rel.startsWith(`..${sep}`) || isAbsolute(rel);
}

export function denylist(env = process.env, root = ROOT) {
  const file = env.YAW_PRIVACY_DENYLIST;
  if (file === undefined) return [];
  try {
    if (isAbsolute(file) && outside(root, file)) {
      const real = realpathSync.native(file);
      if (outside(realpathSync.native(root), real) && statSync(real).isFile()) {
        const text = new TextDecoder('utf-8', { fatal: true }).decode(readFileSync(real));
        if (!text.includes('\0')) {
          return text
            .split(/\r?\n/)
            .map((s) => s.trim())
            .filter((s) => s && !s.startsWith('#'));
        }
      }
    }
  } catch {
    // Do not repeat the path, operating system error or file contents.
  }
  throw new Error('Cannot use privacy denylist');
}

/** The index can still contain deleted files. Reject links, including a replaced parent folder,
 * before opening anything from the working tree in the repository checks. */
export function workingFile(path) {
  let file = ROOT;
  const parts = path.split('/');
  for (const [i, part] of parts.entries()) {
    if (!part || part === '..' || part === '.') throw new Error('Invalid repository path');
    file = join(file, part);
    const stat = lstatSync(file, { throwIfNoEntry: false });
    if (!stat) return null;
    if (i === parts.length - 1 ? !stat.isFile() : !stat.isDirectory()) {
      throw new Error('Unexpected repository entry');
    }
  }
  return file;
}

export function workingFiles() {
  return repoFiles().filter(workingFile);
}

function fixture(path, drive, tail) {
  const core = path.startsWith('crates/yaw-core/tests/');
  if (path === 'scripts/tests/screenshots.test.mjs') {
    if (/^[cxyz]$/.test(drive) && /^["']/.test(tail)) return true;
    return /^[xyz]$/.test(drive) && /^microsoft\/edge\/application\/msedge\.exe["']/.test(tail);
  }
  if (drive !== 'c') return false;
  if (path === 'crates/yaw-windows/tests/autostart.rs') {
    return /^(?:program files\/yaw|old)\/yaw\.exe"/.test(tail);
  }
  if (path === 'docs/DESIGN.md') {
    return /^windows\/systemapps\/\.\.\.\/desktopspotlight\/assets\/images\/?\x60/.test(tail);
  }
  const test = /^(?:crates\/yaw-(?:core|windows)|scripts|src-tauri|ui)\/tests\//.test(path);
  const synthetic = test || path.startsWith('ui/src/contract/fixtures/');
  return (
    (synthetic && /^synthetic(?:\/|["'\x60]|$)/.test(tail)) ||
    (core && /^(?:pictures|empty|elsewhere)(?:\/|["'\x60]|$)/.test(tail))
  );
}

function localPaths(path, line) {
  const issues = [];
  for (const match of line.matchAll(DRIVE)) {
    const start = match.index + match[0].length;
    const rest = line.slice(start, start + 512);
    // An escaped line break after a single-letter key in a source string.
    if (match[2] === '\\' && /^n\s/.test(rest) && /\.(?:mjs|tsx?|rs)$/.test(path)) continue;
    const tail = rest.replace(/[\\/]+/g, '/').toLowerCase();
    const home = /^users\/(<[^<>/]+>|%[^%/]+%|[^/\s"'\x60<>*?|]+)/.exec(tail);
    if (home) {
      if (!PLACEHOLDER_USERS.has(home[1]) && !/^[<%]/.test(home[1])) issues.push("a real user's home folder");
    } else if (!fixture(path, match[1].toLowerCase(), tail)) {
      issues.push('an absolute drive path');
    }
  }
  for (const m of line.matchAll(UNIX_HOME)) {
    if (!PLACEHOLDER_USERS.has(m[1].toLowerCase())) issues.push("a real user's home folder");
  }
  // A UNC prefix has twice as many backslashes as the separator after the host, even
  // when escaped in source. A pair between components of a placeholder is not a prefix.
  for (const m of line.matchAll(
    /(?<![\w.:\\/%>-])(\\{1,2})\1[\p{L}\p{N}_-][\p{L}\p{N}_.-]*\1[\p{L}\p{N}_$.-]+/gu,
  )) {
    if (
      path === 'scripts/tests/installer-includes.test.mjs' &&
      /!include\s+"$/i.test(line.slice(0, m.index)) &&
      /^\/server\/share\/x\.nsh"/i.test(line.slice(m.index, m.index + 40).replace(/\\+/g, '/'))
    )
      continue;
    issues.push('a network share');
  }
  if (/\bfile:\/+(?![a-z]:[\\/])[^/\s"'\x60]/i.test(line)) issues.push('a local file URL');
  return issues;
}

function privateNetwork(line) {
  for (const [ip] of line.matchAll(/(?<![\w.])(?:\d{1,3}\.){3}\d{1,3}(?!\w|\.\w)/g)) {
    if (isIPv4(ip) && /^(?:10|172\.(?:1[6-9]|2\d|3[01])|192\.168|169\.254)\./.test(ip)) return true;
  }
  for (const [ip] of line.matchAll(/(?<![\w:])(?:f[cd][\da-f]{2}|fe[89ab][\da-f]):[\da-f:]+(?!\w)/gi)) {
    if (isIPv6(ip)) return true;
  }
  for (const [, host] of line.matchAll(
    /\b(?:https?|wss?):\/\/(?:[^\s/?#@"'\x60]*@)?([\w.-]+)(?=:\d+|[/?#\s"'\x60),;>\]}]|$)/gi,
  )) {
    const name = host.toLowerCase().replace(/\.$/, '');
    if (/(^|\.)localhost$/.test(name)) continue;
    if (/^[\w-]+$/.test(name) || /\.(?:local|lan|internal|corp)$/.test(name)) return true;
  }
  return false;
}

function issues(path, line, identity) {
  const out = localPaths(path, line);
  if (privateNetwork(line)) out.push('a private address or internal origin');
  for (const m of line.matchAll(EMAIL)) {
    if (!ALLOWED_EMAILS.has(m[0].toLowerCase()) && !ALLOWED_EMAIL_DOMAIN.test(m[1])) {
      out.push('an email address');
    }
  }
  for (const [pattern, what] of SECRETS) if (pattern.test(line)) out.push(what);
  if (identity?.test(line)) out.push('a private name or term');
  return out;
}

/** Inspect names even for binary files. A sensitive path must stay hidden on every diagnostic. */
export function findings(path, text, identities = []) {
  const identity = identities.length
    ? new RegExp(`(?<![\\p{L}\\p{N}])(?:${identities.map(escapeRegExp).join('|')})(?![\\p{L}\\p{N}])`, 'iu')
    : null;
  const names = issues('', path, identity);
  const where = names.length || /[\r\n]/.test(path) ? '[redacted file]' : path;
  const out = names.map((what) => `${where}: filename contains ${what}`);
  text.split(/\r?\n/).forEach((line, i) => {
    for (const what of issues(path, line, identity)) out.push(`${where}:${i + 1}: ${what}`);
  });
  return out;
}

function main() {
  const all = [];
  let identities;
  try {
    identities = [...localIdentities(), ...denylist()];
  } catch {
    return report('privacy', ['cannot load privacy denylist']);
  }
  try {
    for (const path of workingFiles()) {
      const why = forbiddenPath(path);
      if (why) all.push(`must not be committed (${why})`);
      const text = BINARY.test(path) ? '' : readFileSync(join(ROOT, path), 'utf8');
      all.push(...findings(path, text.includes('\0') ? '' : text, identities));
    }
  } catch {
    all.push('cannot inspect repository files');
  }
  report('privacy', all);
}

if (isMain(import.meta.url)) main();
