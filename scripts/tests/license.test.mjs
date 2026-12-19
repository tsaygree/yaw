import assert from 'node:assert/strict';
import { join } from 'node:path';
import { test } from 'node:test';
import { capture, ROOT, readJson } from '../lib.mjs';

test('Every Rust workspace member declares MIT', () => {
  const raw = capture('cargo', ['metadata', '--locked', '--no-deps', '--format-version', '1']);
  const metadata = JSON.parse(raw);
  assert.ok(metadata.workspace_members.length > 0, 'Workspace must have at least one member');
  const packagesById = new Map(metadata.packages.map((pkg) => [pkg.id, pkg]));
  const licenses = metadata.workspace_members.map((id) => {
    const pkg = packagesById.get(id);
    assert.ok(pkg, 'Every workspace member must resolve to a package in cargo metadata');
    return pkg.license;
  });
  const expected = licenses.map(() => 'MIT');
  assert.deepEqual(licenses, expected, 'Every Rust workspace member must declare MIT');
});

test('The UI manifest and lockfile root declare MIT', () => {
  const manifest = readJson(join(ROOT, 'ui', 'package.json'));
  const lock = readJson(join(ROOT, 'ui', 'package-lock.json'));
  const actual = [manifest.license, lock.packages[''].license];
  assert.deepEqual(actual, ['MIT', 'MIT'], 'The UI manifest and lockfile root must both declare MIT');
});
