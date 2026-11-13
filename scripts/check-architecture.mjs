// Architecture boundaries (DESIGN.md §4.1, §4.5, §4.6):
// - yaw-core uses only its allowlisted crates;
// - only the app shell (crate yaw) depends on Tauri, directly or through other crates;
// - every crate opts in to the workspace lints;
// - no profile sets panic = "abort" (the engine recovers from panics);
// - the UI uses only its allowlisted npm packages, pinned to exact versions.
// A new dependency is added to an allowlist in the same PR, with the reason in the PR description.
// Usage: node scripts/check-architecture.mjs
import { existsSync, readFileSync } from 'node:fs';
import { join, relative } from 'node:path';
import { capture, isMain, ROOT, readJson, report } from './lib.mjs';

export const CORE_ALLOWED = {
  normal: ['serde', 'serde_json', 'jiff', 'thiserror', 'ts-rs'],
  build: [],
  dev: ['proptest'],
};
export const NPM_ALLOWED = [
  'solid-js',
  '@tauri-apps/api',
  'vite',
  'vite-plugin-solid',
  'typescript',
  'vitest',
  '@biomejs/biome',
];
const SHELL_CRATE = 'yaw';
const TAURI = /^(tauri|tauri-.+|wry|tao)$/;

/** Findings from `cargo metadata --format-version 1` output. */
export function checkMetadata(metadata) {
  const findings = [];
  const byId = new Map(metadata.packages.map((p) => [p.id, p]));
  const members = metadata.workspace_members.map((id) => byId.get(id)).filter(Boolean);

  const core = members.find((p) => p.name === 'yaw-core');
  if (!core) findings.push('workspace: crate yaw-core is missing');
  for (const dep of core?.dependencies ?? []) {
    const kind = dep.kind ?? 'normal';
    if (!CORE_ALLOWED[kind]?.includes(dep.name)) {
      findings.push(
        `yaw-core: ${kind} dependency "${dep.name}" is not in the core's allowlist (DESIGN.md §4.1)`,
      );
    }
  }

  const nodes = new Map((metadata.resolve?.nodes ?? []).map((n) => [n.id, n]));
  for (const member of members) {
    if (member.name === SHELL_CRATE) continue;
    const seen = new Set();
    const queue = [member.id];
    while (queue.length) {
      const id = queue.shift();
      for (const dep of nodes.get(id)?.deps ?? []) {
        const runtime = dep.dep_kinds.some((k) => k.kind === null || k.kind === 'build');
        if (!runtime || seen.has(dep.pkg)) continue;
        seen.add(dep.pkg);
        queue.push(dep.pkg);
        const name = byId.get(dep.pkg)?.name ?? dep.name;
        if (TAURI.test(name)) {
          findings.push(
            `${member.name}: depends on ${name}; only the app shell (${SHELL_CRATE}) may use Tauri`,
          );
        }
      }
    }
  }
  return findings;
}

/** Findings from Cargo manifests and Cargo configuration: { path: text }. */
export function checkManifests(files, memberManifests) {
  const findings = [];
  for (const path of memberManifests) {
    if (!/^\[lints\][ \t]*\r?\nworkspace[ \t]*=[ \t]*true[ \t]*$/m.test(files[path] ?? '')) {
      findings.push(`${path}: missing "[lints] workspace = true"`);
    }
  }
  for (const [path, text] of Object.entries(files)) {
    if (/^[ \t]*panic[ \t]*=[ \t]*["']abort["']/m.test(text)) {
      findings.push(`${path}: sets panic = "abort"; YAW needs unwinding panics to recover (DESIGN.md §4.5)`);
    }
  }
  return findings;
}

/** Findings from ui/package.json. */
export function checkPackageJson(pkg) {
  const findings = [];
  for (const field of ['dependencies', 'devDependencies', 'optionalDependencies', 'peerDependencies']) {
    for (const [name, version] of Object.entries(pkg[field] ?? {})) {
      if (!NPM_ALLOWED.includes(name)) {
        findings.push(`ui/package.json: ${name} is not in the npm allowlist (DESIGN.md §4.6)`);
      }
      if (!/^\d+\.\d+\.\d+$/.test(version)) {
        findings.push(`ui/package.json: ${name} must be pinned to an exact version, not "${version}"`);
      }
    }
  }
  return findings;
}

function main() {
  const metadata = JSON.parse(capture('cargo', ['metadata', '--format-version', '1', '--locked']));
  const memberManifests = metadata.workspace_members
    .map((id) => metadata.packages.find((p) => p.id === id)?.manifest_path)
    .filter(Boolean)
    .map((p) => relative(ROOT, p).replaceAll('\\', '/'));
  const files = {};
  for (const path of ['Cargo.toml', '.cargo/config.toml', ...memberManifests]) {
    if (existsSync(join(ROOT, path))) files[path] = readFileSync(join(ROOT, path), 'utf8');
  }
  report('architecture', [
    ...checkMetadata(metadata),
    ...checkManifests(files, memberManifests),
    ...checkPackageJson(readJson(join(ROOT, 'ui', 'package.json'))),
  ]);
}

if (isMain(import.meta.url)) main();
