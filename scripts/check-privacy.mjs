// Nothing private or machine-specific in the repository (DESIGN.md §8 "Repository"). Scans tracked files
// and new files git does not ignore for:
// - home folders of real users (C:\Users\<name>, /Users/<name>, /home/<name>); use C:\Users\<you>\...;
// - email addresses other than example and no-reply ones;
// - private keys and common token formats;
// - outside CI: this machine's user name and computer name;
// - files that must never be committed: real settings, signing material, development-pipeline files.
// It complements gitleaks in CI. Findings name the file and line only, never the matched text.
// Usage: node scripts/check-privacy.mjs
import { readFileSync } from 'node:fs';
import { hostname, userInfo } from 'node:os';
import { basename, join } from 'node:path';
import { isMain, ROOT, repoFiles, report } from './lib.mjs';

const PLACEHOLDER_USERS = new Set(['public', 'default', 'runner', 'runneradmin', 'you', 'user', 'username']);
const WINDOWS_HOME = /[A-Za-z]:[\\/]+Users[\\/]+([^\\/\s"'`<>*?|]+)/gi;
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
const BINARY = /\.(png|ico|jpe?g|jxr|gif|webp|bmp|woff2?|ttf|exe|dll|pdb|zip)$/i;

/** Why a path must never be committed, or null. */
export function forbiddenPath(path) {
  const name = basename(path);
  const segments = path.split('/');
  if (['config.json', 'state.json', 'config.broken.json'].includes(name)) return 'real YAW settings or state';
  if (/\.(pfx|p12|snk|cer|key|pem)$/i.test(name)) return 'signing or key material';
  if (/^\.env(\.|$)/.test(name)) return 'a local environment file';
  if (segments.some((s) => ['.claude', '.agents', '.beads'].includes(s) || s.endsWith('-orchestration'))) {
    return 'a development-pipeline or agent-tool file';
  }
  if (['PROTOCOL.md', 'ORCHESTRATOR.md', 'STATE.md', 'run.json', 'final-report.md'].includes(name)) {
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

/** Line findings for one text file. */
export function findings(path, text, identities = []) {
  const out = [];
  const identity = identities.length
    ? new RegExp(`(?<![A-Za-z0-9])(${identities.map(escapeRegExp).join('|')})(?![A-Za-z0-9])`, 'i')
    : null;
  text.split(/\r?\n/).forEach((line, i) => {
    const at = `${path}:${i + 1}`;
    for (const m of line.matchAll(WINDOWS_HOME)) {
      if (!PLACEHOLDER_USERS.has(m[1].toLowerCase()) && !m[1].startsWith('%')) {
        out.push(`${at}: a real user's home folder (use C:\\Users\\<you>\\...)`);
      }
    }
    for (const m of line.matchAll(UNIX_HOME)) {
      if (!PLACEHOLDER_USERS.has(m[1].toLowerCase())) out.push(`${at}: a real user's home folder`);
    }
    for (const m of line.matchAll(EMAIL)) {
      if (!ALLOWED_EMAILS.has(m[0].toLowerCase()) && !ALLOWED_EMAIL_DOMAIN.test(m[1])) {
        out.push(`${at}: an email address`);
      }
    }
    for (const [pattern, what] of SECRETS) if (pattern.test(line)) out.push(`${at}: ${what}`);
    if (identity?.test(line)) out.push(`${at}: this machine's user or computer name`);
  });
  return out;
}

function main() {
  const identities = localIdentities();
  const all = [];
  for (const path of repoFiles()) {
    const why = forbiddenPath(path);
    if (why) all.push(`${path}: must not be committed (${why})`);
    if (BINARY.test(path)) continue;
    let text;
    try {
      text = readFileSync(join(ROOT, path), 'utf8');
    } catch {
      continue; // listed by git but deleted in the working tree
    }
    if (text.includes('\0')) continue;
    all.push(...findings(path, text, identities));
  }
  report('privacy', all);
}

if (isMain(import.meta.url)) main();
