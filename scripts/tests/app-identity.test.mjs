import assert from 'node:assert/strict';
import { join } from 'node:path';
import { test } from 'node:test';
import { capture, ROOT, readJson } from '../lib.mjs';

const PROJECT_URL = 'https://github.com/tsaygree/yaw';
const SHELL_DESCRIPTION = 'YAW: scheduled light/dark theme and wallpapers for Windows 11';

function assertNonEmptyDescription(value, label) {
  assert.equal(typeof value, 'string', `${label}: description must be a string`);
  assert.ok(value.trim().length > 0, `${label}: description must be nonempty`);
}

test('YAW uses the approved Windows app identity', () => {
  const conf = readJson(join(ROOT, 'src-tauri', 'tauri.conf.json'));
  assert.equal(conf.identifier, 'io.github.tsaygree.yaw-desktop');
  assert.equal(conf.productName, 'YAW');
  assert.equal(conf.bundle?.publisher, 'YAW');
});

test('The Tauri bundle advertises the project homepage and app description', () => {
  const conf = readJson(join(ROOT, 'src-tauri', 'tauri.conf.json'));
  assert.equal(conf.bundle?.homepage, PROJECT_URL);
  assert.equal(conf.bundle?.shortDescription, SHELL_DESCRIPTION);
});

test('All three Cargo packages describe the project and disable publication', () => {
  const metadata = JSON.parse(
    capture('cargo', ['metadata', '--format-version', '1', '--locked', '--offline', '--no-deps']),
  );
  for (const name of ['yaw', 'yaw-core', 'yaw-windows']) {
    const pkg = metadata.packages.find((entry) => entry.name === name);
    assert.ok(pkg, `missing Cargo package ${name}`);
    assert.equal(pkg.repository, PROJECT_URL);
    assert.equal(pkg.homepage, PROJECT_URL);
    assertNonEmptyDescription(pkg.description, name);
    assert.deepEqual(pkg.publish, []);
    if (name === 'yaw') {
      assert.equal(pkg.description, SHELL_DESCRIPTION);
    }
  }
});

test('The private settings UI points to its project and source directory', () => {
  const pkg = readJson(join(ROOT, 'ui', 'package.json'));
  assert.equal(pkg.homepage, PROJECT_URL);
  assert.deepEqual(pkg.repository, {
    type: 'git',
    url: 'git+https://github.com/tsaygree/yaw.git',
    directory: 'ui',
  });
  assertNonEmptyDescription(pkg.description, 'ui/package.json');
  assert.equal(pkg.private, true);
});
