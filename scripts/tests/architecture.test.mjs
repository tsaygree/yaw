import assert from 'node:assert/strict';
import { test } from 'node:test';
import { checkManifests, checkMetadata, checkPackageJson, checkRustSources } from '../check-architecture.mjs';

test('Rust tests live in tests/ folders, not inline', () => {
  const inline = '#[cfg(test)]\nmod tests {}\n';
  assert.match(checkRustSources({ 'crates/yaw-core/src/rules.rs': inline })[0], /rules\.rs:1: tests belong/);
  assert.equal(
    checkRustSources({ 'src-tauri/src/main.rs': '#[cfg(any(test, debug_assertions))]\n' }).length,
    1,
  );
  assert.deepEqual(checkRustSources({ 'crates/yaw-core/tests/schedule.rs': inline }), []);
  assert.deepEqual(checkRustSources({ 'crates/yaw-core/src/lib.rs': '#[cfg(feature = "testing")]\n' }), []);
});

test('only tests and examples may allow the denied panic and print lints', () => {
  const allow = '#![allow(clippy::unwrap_used, clippy::indexing_slicing)]\n';
  assert.match(checkRustSources({ 'crates/yaw-core/src/lib.rs': allow })[0], /denied panic or print lint/);
  assert.equal(checkRustSources({ 'src-tauri/src/main.rs': '#[expect(clippy::print_stderr)]\n' }).length, 1);
  assert.deepEqual(checkRustSources({ 'crates/yaw-core/tests/engine.rs': allow }), []);
  assert.deepEqual(checkRustSources({ 'crates/yaw-windows/examples/theme.rs': allow }), []);
  assert.deepEqual(
    checkRustSources({ 'crates/yaw-core/src/lib.rs': '#[allow(clippy::too_many_lines)]\n' }),
    [],
  );
});

const pkg = (name, dependencies = []) => ({ id: `${name}-id`, name, dependencies });
const dep = (name, kind = null) => ({ name, kind });
const edge = (pkgName, kind = null) => ({
  name: pkgName,
  pkg: `${pkgName}-id`,
  dep_kinds: [{ kind, target: null }],
});

function metadata({ core = [], windowsDeps = [], extraPackages = [] } = {}) {
  const packages = [
    pkg('yaw-core', core),
    pkg('yaw-windows'),
    pkg('yaw', [dep('tauri')]),
    pkg('tauri'),
    pkg('wry'),
    pkg('serde'),
    ...extraPackages.map((n) => pkg(n)),
  ];
  return {
    packages,
    workspace_members: ['yaw-core-id', 'yaw-windows-id', 'yaw-id'],
    resolve: {
      nodes: [
        { id: 'yaw-core-id', deps: core.map((d) => edge(d.name, d.kind)) },
        { id: 'yaw-windows-id', deps: windowsDeps },
        { id: 'yaw-id', deps: [edge('tauri')] },
        { id: 'tauri-id', deps: [edge('wry')] },
        ...extraPackages.map((n) => ({ id: `${n}-id`, deps: n === 'helper' ? [edge('tauri')] : [] })),
      ],
    },
  };
}

test('the current layout passes', () => {
  assert.deepEqual(checkMetadata(metadata({ core: [dep('serde')] })), []);
});

test('yaw-core may use only allowlisted crates', () => {
  const findings = checkMetadata(metadata({ core: [dep('serde'), dep('tokio'), dep('rand', 'dev')] }));
  assert.equal(findings.length, 2);
  assert.match(findings[0], /tokio/);
  assert.match(findings[1], /dev dependency "rand"/);
});

test('yaw-core may depend on itself for testing but no other new dev crate', () => {
  assert.deepEqual(checkMetadata(metadata({ core: [dep('yaw-core', 'dev')] })), []);
  const findings = checkMetadata(metadata({ core: [dep('yaw-core', 'dev'), dep('rand', 'dev')] }));
  assert.equal(findings.length, 1);
  assert.match(findings[0], /dev dependency "rand"/);
});

test('only the app shell may depend on Tauri, also through another crate', () => {
  assert.match(checkMetadata(metadata({ windowsDeps: [edge('tauri')] }))[0], /yaw-windows: depends on tauri/);
  const indirect = checkMetadata(metadata({ windowsDeps: [edge('helper')], extraPackages: ['helper'] }));
  assert.ok(indirect.some((f) => /yaw-windows: depends on tauri/.test(f)));
});

test('a dev-only Tauri dependency does not count', () => {
  assert.deepEqual(checkMetadata(metadata({ windowsDeps: [edge('tauri', 'dev')] })), []);
});

test('every crate opts in to the workspace lints; no panic = "abort"', () => {
  const good = '[package]\nname = "x"\n\n[lints]\nworkspace = true\n';
  assert.deepEqual(checkManifests({ 'a/Cargo.toml': good }, ['a/Cargo.toml']), []);
  assert.match(checkManifests({ 'a/Cargo.toml': '[package]\n' }, ['a/Cargo.toml'])[0], /lints/);
  const abort = { 'Cargo.toml': '[profile.release]\npanic = "abort"\n' };
  assert.match(checkManifests(abort, [])[0], /panic = "abort"/);
});

test('npm packages: allowlisted and pinned', () => {
  assert.deepEqual(
    checkPackageJson({ dependencies: { 'solid-js': '1.9.19' }, devDependencies: { vite: '8.3.8' } }),
    [],
  );
  const findings = checkPackageJson({ dependencies: { 'solid-js': '^1.9.19', lodash: '4.17.21' } });
  assert.equal(findings.length, 2);
  assert.match(findings.join('\n'), /exact version/);
  assert.match(findings.join('\n'), /lodash is not in the npm allowlist/);
});
