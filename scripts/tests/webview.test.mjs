import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { CSP, checkCapability, checkCargoFeatures, checkConfig, DEV_CSP } from '../check-webview.mjs';
import { ROOT } from '../lib.mjs';

const good = () => ({
  app: {
    windows: [],
    withGlobalTauri: false,
    security: { csp: CSP, devCsp: DEV_CSP, freezePrototype: true },
  },
});

test("the repository's tauri.conf.json passes", () => {
  const conf = JSON.parse(readFileSync(join(ROOT, 'src-tauri', 'tauri.conf.json'), 'utf8'));
  assert.deepEqual(checkConfig(conf), []);
});

test('any change to the CSP or the lockdown is flagged', () => {
  const loose = good();
  loose.app.security.csp = `${CSP}; connect-src *`;
  assert.match(checkConfig(loose)[0], /csp differs/);
  const global = good();
  global.app.withGlobalTauri = true;
  assert.match(checkConfig(global)[0], /withGlobalTauri/);
  const window = good();
  window.app.windows = [{ label: 'main' }];
  assert.match(checkConfig(window)[0], /app.windows/);
  const asset = good();
  asset.app.security.assetProtocol = { enable: true };
  assert.match(checkConfig(asset)[0], /asset protocol/);
});

test('capabilities grant only the one command and its events', () => {
  assert.deepEqual(
    checkCapability('main.json', { permissions: ['allow-send', 'core:event:allow-listen'] }),
    [],
  );
  assert.match(checkCapability('main.json', { permissions: ['core:default'] })[0], /core:default/);
  assert.match(
    checkCapability('main.json', { permissions: [{ identifier: 'fs:allow-read' }] })[0],
    /fs:allow-read/,
  );
  assert.match(
    checkCapability('main.json', { remote: { urls: ['https://*'] }, permissions: [] })[0],
    /remote/,
  );
});

test('DevTools stay out of release builds', () => {
  assert.deepEqual(checkCargoFeatures('tauri = { version = "2", features = ["tray-icon"] }'), []);
  assert.equal(
    checkCargoFeatures('tauri = { version = "2", features = ["tray-icon", "devtools"] }').length,
    1,
  );
});
