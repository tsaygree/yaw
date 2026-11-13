// Webview lockdown (DESIGN.md §4.6): the exact CSP, no global Tauri object, a frozen prototype, no
// windows declared in configuration (Rust creates the settings window with its own locked-down
// options), capabilities limited to YAW's one command and its events, and no DevTools in release.
// Usage: node scripts/check-webview.mjs
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { isMain, ROOT, readJson, report } from './lib.mjs';

// Only YAW's own files and the Tauri bridge; images from the app or Rust-made thumbnails (data:);
// nothing remote. Changing it is a design decision: update DESIGN.md §4.6 in the same PR.
export const CSP = [
  "default-src 'self'",
  "script-src 'self'",
  "style-src 'self'",
  "img-src 'self' data:",
  "font-src 'self'",
  'connect-src ipc: http://ipc.localhost',
  "object-src 'none'",
  "base-uri 'none'",
  "form-action 'none'",
  "frame-src 'none'",
  "worker-src 'none'",
  "media-src 'none'",
  "manifest-src 'none'",
].join('; ');

// The same for debug builds, plus the Vite dev server (ui/vite.config.ts) and the inline styles it injects.
export const DEV_CSP = [
  "default-src 'self' http://localhost:1420",
  "script-src 'self' http://localhost:1420",
  "style-src 'self' 'unsafe-inline' http://localhost:1420",
  "img-src 'self' data: http://localhost:1420",
  "font-src 'self' http://localhost:1420",
  'connect-src ipc: http://ipc.localhost http://localhost:1420 ws://localhost:1420',
  "object-src 'none'",
  "base-uri 'none'",
  "form-action 'none'",
  "frame-src 'none'",
  "worker-src 'none'",
  "media-src 'none'",
  "manifest-src 'none'",
].join('; ');

// The one command and listening to the snapshot and thumbnails events (DESIGN.md §4.3). The command's
// permission exists from ROADMAP.md phase 4, when the app manifest in build.rs lists it.
export const ALLOWED_PERMISSIONS = ['allow-send', 'core:event:allow-listen', 'core:event:allow-unlisten'];

/** Findings for tauri.conf.json. */
export function checkConfig(conf) {
  const findings = [];
  const app = conf.app ?? {};
  const security = app.security ?? {};
  if (security.csp !== CSP) findings.push('tauri.conf.json: app.security.csp differs from the fixed CSP');
  if (security.devCsp !== DEV_CSP)
    findings.push('tauri.conf.json: app.security.devCsp differs from the fixed dev CSP');
  if (security.freezePrototype !== true)
    findings.push('tauri.conf.json: app.security.freezePrototype must be true');
  if (security.dangerousDisableAssetCspModification !== undefined) {
    findings.push('tauri.conf.json: dangerousDisableAssetCspModification must not be set');
  }
  if (security.assetProtocol?.enable) findings.push('tauri.conf.json: the asset protocol must stay off');
  if (security.capabilities !== undefined) {
    findings.push('tauri.conf.json: capabilities belong in src-tauri/capabilities/, not inline');
  }
  if (app.withGlobalTauri === true) findings.push('tauri.conf.json: app.withGlobalTauri must stay false');
  if ((app.windows ?? []).length) {
    findings.push('tauri.conf.json: app.windows must be empty; Rust creates the settings window');
  }
  if (conf.plugins && Object.keys(conf.plugins).length) {
    findings.push('tauri.conf.json: plugins are configured and called from Rust only');
  }
  return findings;
}

/** Findings for one capability file. */
export function checkCapability(name, capability) {
  const findings = [];
  if (capability.remote) findings.push(`capabilities/${name}: remote URLs must not get capabilities`);
  for (const p of capability.permissions ?? []) {
    const id = typeof p === 'string' ? p : p?.identifier;
    if (!ALLOWED_PERMISSIONS.includes(id)) {
      findings.push(
        `capabilities/${name}: permission "${id}" is not allowed (only ${ALLOWED_PERMISSIONS.join(', ')})`,
      );
    }
  }
  return findings;
}

/** Findings for src-tauri/Cargo.toml: DevTools only in debug builds. */
export function checkCargoFeatures(text) {
  const tauri = text.match(/^tauri\s*=\s*\{[^}]*\}/m)?.[0] ?? '';
  return /["']devtools["']/.test(tauri)
    ? ['src-tauri/Cargo.toml: the tauri "devtools" feature is not allowed']
    : [];
}

function main() {
  const dir = join(ROOT, 'src-tauri');
  const findings = [
    ...checkConfig(readJson(join(dir, 'tauri.conf.json'))),
    ...checkCargoFeatures(readFileSync(join(dir, 'Cargo.toml'), 'utf8')),
  ];
  for (const extra of ['tauri.windows.conf.json', 'tauri.conf.json5', 'Tauri.toml']) {
    if (existsSync(join(dir, extra))) findings.push(`src-tauri/${extra}: keep one configuration file`);
  }
  const capabilities = join(dir, 'capabilities');
  if (existsSync(capabilities)) {
    for (const file of readdirSync(capabilities)) {
      if (!file.endsWith('.json')) {
        findings.push(`capabilities/${file}: only JSON capability files are checked; use JSON`);
        continue;
      }
      findings.push(...checkCapability(file, readJson(join(capabilities, file))));
    }
  }
  report('webview', findings);
}

if (isMain(import.meta.url)) main();
