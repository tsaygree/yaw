// Repository hygiene. Resolve local links against Git's spelling even on case-insensitive systems.
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { workingFiles } from './check-privacy.mjs';
import { isMain, ROOT, report } from './lib.mjs';

function destination(source) {
  const angle = source.startsWith('<');
  const start = angle ? 1 : 0;
  let depth = 0;
  let i = start;
  for (; i < source.length; i++) {
    const char = source[i];
    if (char === '\\') i++;
    else if (angle) {
      if (char === '>') break;
    } else if (/\s/.test(char)) break;
    else if (char === '(') depth++;
    else if (char === ')') {
      if (!depth) break;
      depth--;
    }
  }
  return source.slice(start, i).replace(/\\([\\()<>#])/g, '$1');
}

function resolves(path, target, files) {
  if (/^(?:[a-z][\w+.-]*:|\/\/)/i.test(target)) return true;
  let local;
  try {
    local = decodeURIComponent(target.split(/[?#]/, 1)[0]);
  } catch {
    return false;
  }
  if (!local) return true;
  const parts = local.startsWith('/') ? [] : path.split('/').slice(0, -1);
  for (const part of local.split('/')) {
    if (part === '..') {
      if (!parts.length) return false;
      parts.pop();
    } else if (part && part !== '.') parts.push(part);
  }
  const name = parts.join('/');
  return !name || files.some((file) => file === name || file.startsWith(`${name}/`));
}

export function linkFindings(path, text, files) {
  const out = [];
  let fence;
  text.split(/\r?\n/).forEach((line, i) => {
    const marker = /^ {0,3}(\x60{3,}|~{3,})(.*)$/.exec(line);
    if (fence) {
      if (marker?.[1].startsWith(fence) && !marker[2].trim()) fence = null;
      return;
    }
    if (marker) {
      fence = marker[1];
      return;
    }
    // Keep the brackets around a code label, but hide links inside code spans.
    const prose = line.replace(/(?<!\x60)(\x60+)(?!\x60).*?(?<!\x60)\1(?!\x60)/g, ' ');
    const links = /\[(?:\\.|[^\]\\])*\]\(\s*|^ {0,3}\[[^\]]+\]:\s*/g;
    for (const m of prose.matchAll(links)) {
      const target = destination(prose.slice(m.index + m[0].length));
      if (!resolves(path, target, files)) out.push(`Markdown:${i + 1}: invalid local target`);
    }
  });
  return out;
}

export function noteFindings(path, text) {
  if (path === 'Cargo.lock' || path === 'ui/package-lock.json' || text.includes('\0')) return [];
  const out = [];
  text.split(/\r?\n/).forEach((line, i) => {
    // Remove just the intentional lint syntax, retaining any comment beside it.
    if (path === 'Cargo.toml') line = line.replace(/^\s*to[d]o\s*=\s*"deny"/, '');
    if (path === 'scripts/check-architecture.mjs') line = line.replace(/\|to[d]o\|unimplemented\|/, '');
    if (path === 'AGENTS.md' || path === 'docs/DESIGN.md') line = line.replace(/\x60to[d]o!\x60/g, '');
    if (/\b(?:to[d]o|fix[m]e|w[i]p)\b/i.test(line)) out.push(`text:${i + 1}: unfinished work note`);
  });
  return out;
}

const PRIVATE = [
  'target/out',
  'ui/node_modules/pkg/index.js',
  'ui/dist/index.html',
  'ui/dist-browser/index.html',
  'src-tauri/gen/file',
  'config.json',
  'state.json',
  'config.broken.json',
  '.env',
  '.env.local',
  ...['pfx', 'p12', 'snk', 'cer', 'key', 'pem'].map((ext) => `signing/key.${ext}`),
  '.claude/settings.json',
  '.agents/state.txt',
  '.beads/issues.jsonl',
  'sample-orchestration/data.txt',
  'runs/sample/state.txt',
  'PROTOCOL.md',
  'ORCHESTRATOR.md',
  'STATE.md',
  'run.json',
  'final-report.md',
  'c1-plan-v1.md',
  'c1-review-v1.md',
  'c1-spec.md',
  'c1-red-report.md',
  'c1-coding-report.md',
  'c1-test-report.md',
  'c2-plan-v3.md',
  'c3-review-v2.md',
  'c2-test-report.md',
];
const TRACKABLE = [
  'AGENTS.md',
  'src-tauri/tauri.conf.json',
  'crates/yaw-core/src/lib.rs',
  'crates/yaw-core/tests/samples/config-v1.json',
  'docs/images/sample.png',
];

function probeIgnore(cwd, text) {
  const empty = join(cwd, 'empty');
  writeFileSync(empty, '');
  writeFileSync(join(cwd, '.gitignore'), text);
  const env = Object.fromEntries(Object.entries(process.env).filter(([key]) => !/^GIT_/i.test(key)));
  env.GIT_CONFIG_GLOBAL = empty;
  env.GIT_CONFIG_NOSYSTEM = '1';
  const git = (args, input) =>
    spawnSync('git', args, { cwd, env, input, encoding: 'utf8', windowsHide: true });
  const failure = ['cannot check Git ignore rules'];
  if (git(['init', '-q', '--template=']).status !== 0) return failure;
  const result = git(
    ['-c', `core.excludesFile=${empty}`, 'check-ignore', '--no-index', '-z', '--stdin'],
    `${[...PRIVATE, ...TRACKABLE].join('\0')}\0`,
  );
  // Git exits with 1 if none of the paths are ignored.
  if (result.error || ![0, 1].includes(result.status)) return failure;
  const ignored = new Set(result.stdout.split('\0'));
  const out = [];
  for (const path of PRIVATE) if (!ignored.has(path)) out.push(`.gitignore: exposed ${path}`);
  for (const path of TRACKABLE) if (ignored.has(path)) out.push(`.gitignore: hidden ${path}`);
  return out;
}

export function ignoreFindings(text) {
  let dir;
  try {
    dir = mkdtempSync(join(tmpdir(), 'yaw-ignore-'));
    return probeIgnore(dir, text);
  } catch {
    return ['cannot check Git ignore rules'];
  } finally {
    if (dir) rmSync(dir, { recursive: true, force: true });
  }
}

function main() {
  const out = [];
  try {
    const files = workingFiles();
    if (!files.includes('.gitignore')) out.push('missing .gitignore');
    files.forEach((path, i) => {
      const text = readFileSync(join(ROOT, path), 'utf8');
      if (path === '.gitignore') out.push(...ignoreFindings(text));
      if (text.includes('\0')) return;
      const problems = noteFindings(path, text);
      if (/\.md$/i.test(path)) problems.push(...linkFindings(path, text, files));
      for (const problem of problems) out.push(`file ${i + 1} ${problem}`);
    });
  } catch {
    out.push('cannot inspect repository files');
  }
  report('hygiene', out);
}

if (isMain(import.meta.url)) main();
