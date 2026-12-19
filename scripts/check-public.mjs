// Explicit cutover check. It stays outside the development and release groups until the
// public documentation, licensing and application identity are ready together.
import { readFileSync } from 'node:fs';
import { workingFile } from './check-privacy.mjs';
import { capture, isMain, report } from './lib.mjs';

const DOCUMENTS = ['README.md', 'AGENTS.md', 'docs/ROADMAP.md', 'docs/DESIGN.md', 'LICENSE'];
const MEMBERS = ['yaw', 'yaw-core', 'yaw-windows'];
const CLAIMS = [
  ['early development status', /\bearly development\b/],
  [
    'skeleton status',
    /\b(?:the app skeleton is in place|no features yet|implementation has started with the skeleton)\b/,
  ],
  ['pending license', /\b(?:not chosen yet|choose a licen[sc]e)\b/],
  [
    'private repository status',
    /\b(?:private now and will be public later|private first|first version is private)\b/,
  ],
  [
    'obsolete branch protection rule',
    /\bbranch protection (?:is not|isn't) available for (?:this|the) private repo(?:sitory)?\b/,
  ],
  [
    'pending identifier',
    /\b(?:choose the final app identifier|app\.yaw\.desktop\b.{0,60}\bis a placeholder)\b/,
  ],
];

function documentProblems(docs) {
  const out = [];
  for (const path of DOCUMENTS) {
    const text = docs?.[path];
    if (typeof text !== 'string' || !text.trim()) {
      out.push(`${path}: missing or empty`);
      continue;
    }
    if (path === 'LICENSE') continue;
    // Dated decisions and phase tables are a historical record, not current status.
    const prose = text
      .replace(/^\s*\|\s*\d{4}-\d\d-\d\d\s*\|.*$/gm, '')
      .replace(/^\s*\|\s*\*{0,2}\d+\s[^|]*\|.*$/gm, '')
      .replace(/^[ \t]*>[ \t]?/gm, '')
      .replace(/[*_\x60]/g, '')
      .replace(/’/g, "'")
      .replace(/\s+/g, ' ')
      .toLowerCase();
    for (const [label, pattern] of CLAIMS) if (pattern.test(prose)) out.push(`${path}: ${label}`);
  }
  return out;
}

// The root manifest uses simple quoted scalars. Cargo checks the effective values separately.
function workspaceFields(text) {
  const fields = {};
  let inPackage = false;
  if (typeof text !== 'string') return fields;
  for (const line of text.split(/\r?\n/)) {
    if (/^\s*\[/.test(line)) inPackage = /^\s*\[workspace\.package\]\s*(?:#.*)?$/.test(line);
    if (!inPackage) continue;
    const match = /^\s*(license|repository|homepage)\s*=\s*(["'])(.*?)\2\s*(?:#.*)?$/.exec(line);
    if (match) fields[match[1]] = match[3];
  }
  return fields;
}

function meaningful(value) {
  return (
    typeof value === 'string' &&
    /[\p{L}\p{N}]/u.test(value) &&
    !/(?:\b(?:placeholder|changeme|tbd|your[-_ ]?(?:user[-_ ]?name|name|org|company|app|repo|domain)|example|unknown|template)\b|[<>])/i.test(
      value,
    )
  );
}

function publicUrl(value, npm = false) {
  if (typeof value !== 'string') return false;
  const url = npm ? value.replace(/^git\+/i, '') : value;
  if (!/^https:\/\/[^/]/i.test(url) || /[\s\\]/.test(url)) return false;
  try {
    const { hostname, username, password } = new URL(url);
    const host = hostname.replace(/\.$/, '');
    if (username || password || !meaningful(decodeURIComponent(url))) return false;
    if (!/^(?:[a-z0-9](?:[a-z0-9-]*[a-z0-9])?\.)+[a-z]{2,}$/i.test(host)) return false;
    return !/(?:^|\.)(?:localhost|local|lan|internal|corp|test|invalid|example\.(?:com|org|net))$/i.test(
      host,
    );
  } catch {
    return false;
  }
}

function metadataProblems(label, pkg, npm = false) {
  const out = [];
  if (label !== 'Cargo.toml') {
    for (const field of ['name', 'description']) {
      if (!meaningful(pkg?.[field])) out.push(`${label}: missing or invalid ${field}`);
    }
  }
  if (pkg?.license !== 'MIT') out.push(`${label}: expected MIT license`);
  const repo = pkg?.repository;
  const url = npm && typeof repo === 'object' ? repo?.url : repo;
  if (!publicUrl(url, npm)) out.push(`${label}: missing or invalid repository`);
  if (!publicUrl(pkg?.homepage)) out.push(`${label}: missing or invalid homepage`);
  return out;
}

function validIdentifier(value) {
  return (
    meaningful(value) &&
    /^[a-z](?:[a-z0-9-]*[a-z0-9])?(?:\.[a-z0-9](?:[a-z0-9-]*[a-z0-9])?){2,}$/i.test(value) &&
    !/^(?:app\.yaw\.desktop$|(?:com|org)\.tauri\.)/i.test(value)
  );
}

export function publicFindings(input) {
  const { docs, workspace, packages, ui, tauri } = input ?? {};
  const out = documentProblems(docs);
  out.push(...metadataProblems('Cargo.toml', workspaceFields(workspace)));
  for (const name of MEMBERS) {
    const pkg = Array.isArray(packages) && packages.find((entry) => entry?.name === name);
    if (!pkg) out.push(`${name}: missing workspace package name`);
    else out.push(...metadataProblems(name, pkg));
  }
  out.push(...metadataProblems('ui/package.json', ui, true));
  if (!meaningful(tauri?.productName)) out.push('tauri.conf.json: missing or invalid productName');
  if (!validIdentifier(tauri?.identifier)) out.push('tauri.conf.json: missing or invalid identifier');
  if (!meaningful(tauri?.bundle?.publisher)) out.push('tauri.conf.json: missing or invalid bundle.publisher');
  return out;
}

function read(path, parse = (text) => text) {
  try {
    const file = workingFile(path);
    if (file) return parse(readFileSync(file, 'utf8'));
  } catch {
    // A missing or unreadable input is reported by its fixed field names below.
  }
  return null;
}

function main() {
  const out = [];
  let packages;
  try {
    // Check the workspace inputs for replaced files and parent links before handing them to Cargo.
    for (const path of [
      'Cargo.toml',
      'Cargo.lock',
      'crates/yaw-core/Cargo.toml',
      'crates/yaw-windows/Cargo.toml',
      'src-tauri/Cargo.toml',
    ]) {
      if (!workingFile(path)) throw new Error('Missing Cargo input');
    }
    const metadata = capture('cargo', ['metadata', '--locked', '--no-deps', '--format-version', '1']);
    packages = JSON.parse(metadata).packages;
  } catch {
    out.push('cannot read Cargo metadata');
  }
  out.push(
    ...publicFindings({
      docs: Object.fromEntries(DOCUMENTS.map((path) => [path, read(path)])),
      workspace: read('Cargo.toml'),
      packages,
      ui: read('ui/package.json', JSON.parse),
      tauri: read('src-tauri/tauri.conf.json', JSON.parse),
    }),
  );
  report('public-check', out);
}

if (isMain(import.meta.url)) main();
