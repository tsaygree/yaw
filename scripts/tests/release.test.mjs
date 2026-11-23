import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { ROOT } from '../lib.mjs';

// A GitHub Actions expression, built without a template string.
const E = (expr) => `$\{{ ${expr} }}`;
const readWorkflow = (name) => readFileSync(join(ROOT, '.github', 'workflows', name), 'utf8');

// A small reader for the workflows' block-style YAML: enough to find keys, blocks and list items by
// indentation. Lines of block scalars (run: |) are deeper than their key, so they stay in its body.
const indentOf = (line) => line.length - line.trimStart().length;
/** The lines that are neither blank nor comments. */
const meaningful = (text) =>
  text.split(/\r?\n/).filter((line) => line.trim() !== '' && !line.trim().startsWith('#'));
/** The entries of a block mapping at its least indent: { key, value, body }. */
function entries(lines) {
  if (!lines.length) return [];
  const base = Math.min(...lines.map(indentOf));
  const out = [];
  for (const line of lines) {
    if (indentOf(line) === base) {
      const m = line.trim().match(/^([\w.-]+):(?:\s+(.*))?$/);
      out.push({ key: m ? m[1] : null, value: m ? (m[2] ?? '') : line.trim(), body: [] });
    } else out.at(-1)?.body.push(line);
  }
  return out;
}
const keys = (lines) => entries(lines).map((e) => e.key);
const entry = (lines, key) => {
  const found = entries(lines).filter((e) => e.key === key);
  assert.equal(found.length, 1, `exactly one "${key}:"`);
  return found[0];
};
/** The body of the block at `path`. */
const block = (lines, ...path) => path.reduce((at, key) => entry(at, key).body, lines);
/** The items of a block sequence, each as the lines of a mapping. */
function items(lines) {
  if (!lines.length) return [];
  const base = Math.min(...lines.map(indentOf));
  const out = [];
  for (const line of lines) {
    if (indentOf(line) === base && line.trim().startsWith('- ')) out.push([line.replace('- ', '  ')]);
    else out.at(-1)?.push(line);
  }
  return out;
}
/** A scalar without its trailing comment and quotes, with expressions written as E() writes them. */
const scalar = (value) =>
  value
    .replace(/\s+#.*$/, '')
    .trim()
    .replace(/^(["'])(.*)\1$/, '$2')
    .replace(/\$\{\{\s*(.*?)\s*\}\}/g, (_, expr) => E(expr));
/** A block mapping of scalars as an object. */
const map = (lines) => Object.fromEntries(entries(lines).map((e) => [e.key, scalar(e.value)]));
const value = (lines, key) => scalar(entry(lines, key).value);
const has = (lines, key) => entries(lines).some((e) => e.key === key);
/** The command of a run step, a block scalar's lines joined. */
function runOf(step) {
  const run = entries(step).find((e) => e.key === 'run');
  if (!run) return undefined;
  return /^[|>]/.test(run.value) ? run.body.map((line) => line.trim()).join('\n') : run.value;
}
/** The steps of check.mjs that a run command names, with matrix expressions as matrix.<key>. */
const checkSteps = (run) =>
  run
    .replace(/\$\{\{\s*matrix\.(\w+)\s*\}\}/g, 'matrix.$1')
    .split(/\s+/)
    .filter(Boolean)
    .slice(2);
const usesOf = (step) => (has(step, 'uses') ? value(step, 'uses') : '');

test('release version comes only from the yaw package', async () => {
  const { versionOf } = await import('../check-release.mjs');
  assert.equal(
    versionOf({
      packages: [
        { name: 'yaw-core', version: '9.9.9' },
        { name: 'yaw', version: '1.2.3' },
      ],
    }),
    '1.2.3',
  );
  const malformed = [
    undefined,
    null,
    {},
    { packages: 'yaw' },
    { packages: { name: 'yaw', version: '1.2.3' } },
    { packages: [{ name: 'yaw-core', version: '1.2.3' }] },
    { packages: [{ name: 'yaw' }] },
    { packages: [{ name: 'yaw', version: 123 }] },
    { packages: [{ name: 'yaw', version: '' }] },
  ];
  for (const metadata of malformed) assert.equal(versionOf(metadata), undefined, JSON.stringify(metadata));
});

test('release tags must be stable and match the app version', async () => {
  const { checkRelease } = await import('../check-release.mjs');
  const FORMAT = /format|stable|vMAJOR/i;
  const MISMATCH = /match/i;
  const MAIN = /main/i;
  const joined = (input) => checkRelease(input).join('\n');

  assert.deepEqual(checkRelease({ tag: 'v1.2.3', version: '1.2.3', onMain: true }), []);
  assert.deepEqual(checkRelease({ tag: 'v0.1.0', version: '0.1.0', onMain: true }), []);
  assert.deepEqual(checkRelease({ tag: 'v10.20.30', version: '10.20.30', onMain: true }), []);

  for (const tag of [
    '1.2.3',
    'v01.2.3',
    'v1.02.3',
    'v1.2.03',
    'v1.2',
    'v1.2.3-beta.1',
    'v1.2.3+build',
    'v1.2.3\n',
  ]) {
    assert.match(joined({ tag, version: '1.2.3', onMain: true }), FORMAT, JSON.stringify(tag));
  }
  const mismatch = joined({ tag: 'v9.9.9', version: '1.2.3', onMain: true });
  assert.match(mismatch, MISMATCH);
  assert.doesNotMatch(mismatch, FORMAT);
  assert.doesNotMatch(mismatch, MAIN);
  for (const version of [undefined, '']) {
    const missing = checkRelease({ tag: 'v1.2.3', version, onMain: true });
    assert.ok(missing.length > 0, `version ${JSON.stringify(version)} is flagged`);
    assert.match(missing.join('\n'), /version/i);
  }
  for (const onMain of [false, undefined]) {
    const off = joined({ tag: 'v1.2.3', version: '1.2.3', onMain });
    assert.match(off, MAIN, `onMain ${onMain}`);
    assert.doesNotMatch(off, FORMAT);
    assert.doesNotMatch(off, MISMATCH);
  }
  const both = joined({ tag: 'v9.9.9', version: '1.2.3', onMain: false });
  assert.match(both, MISMATCH);
  assert.match(both, MAIN);
  const badAndOff = joined({ tag: 'v1.2', version: '1.2.3', onMain: false });
  assert.match(badAndOff, FORMAT);
  assert.match(badAndOff, MAIN);
});

test('release CLI reports invalid usage without a stack trace', async () => {
  const { checkRelease } = await import('../check-release.mjs');
  assert.equal(typeof checkRelease, 'function');
  const script = join(ROOT, 'scripts', 'check-release.mjs');
  for (const args of [[], ['--tag']]) {
    const r = spawnSync(process.execPath, [script, ...args], { cwd: ROOT, encoding: 'utf8' });
    assert.equal(r.status, 1, `[${args}]: exit status\n${r.stderr}`);
    assert.match(r.stderr, /usage|--tag/i, `[${args}]`);
    assert.doesNotMatch(r.stderr, /^\s+at /m, `[${args}]: an uncaught stack trace`);
  }
});

test('release workflow builds both installers before a tag-only draft job', () => {
  const text = readWorkflow('release.yml');
  const root = meaningful(text);

  // Triggers: a stable version tag, or a manual run.
  const on = block(root, 'on');
  assert.deepEqual(keys(on).sort(), ['push', 'workflow_dispatch']);
  const push = block(on, 'push');
  assert.deepEqual(keys(push), ['tags']);
  const tags = [entry(push, 'tags').value, ...block(push, 'tags')].join(' ');
  assert.ok(tags.includes('v[0-9]+.[0-9]+.[0-9]+'), `tags filter: ${tags}`);
  assert.deepEqual(map(block(root, 'permissions')), { contents: 'read' });

  // The build job: both installers from one matrix.
  const jobs = block(root, 'jobs');
  const build = block(jobs, 'build');
  assert.equal(value(build, 'runs-on'), 'windows-2025');
  const rows = items(block(build, 'strategy', 'matrix', 'include')).map(map);
  assert.deepEqual(
    rows.find((r) => r.arch === 'x64'),
    { arch: 'x64', build: 'app-build', installer: 'installer', out: 'target/release/bundle/nsis' },
  );
  assert.deepEqual(
    rows.find((r) => r.arch === 'arm64'),
    {
      arch: 'arm64',
      build: 'app-build-arm64',
      installer: 'installer-arm64',
      out: 'target/aarch64-pc-windows-msvc/release/bundle/nsis',
    },
  );
  assert.equal(rows.length, 2);

  const steps = items(block(build, 'steps'));
  const runs = steps.map((s) => runOf(s) ?? '');
  assert.ok(
    runs.some((r) => r.includes('rustup target add aarch64-pc-windows-msvc')),
    'the ARM64 Rust target is installed',
  );
  const checkout = steps.find((s) => /^actions\/checkout@[0-9a-f]{40}$/.test(usesOf(s).split(' ')[0]));
  assert.ok(checkout, 'a pinned checkout');
  const checkoutWith = map(block(checkout, 'with'));
  assert.equal(checkoutWith['fetch-depth'], '0');
  assert.equal(checkoutWith['persist-credentials'], 'false');
  const node = steps.find((s) => /^actions\/setup-node@[0-9a-f]{40}$/.test(usesOf(s).split(' ')[0]));
  assert.ok(node, 'a pinned setup-node');
  assert.equal(value(block(node, 'with'), 'node-version'), '24');
  assert.ok(!has(block(node, 'with'), 'cache'), 'setup-node without a cache');
  for (const line of root) {
    assert.doesNotMatch(line, /actions\/cache|rust-cache|^\s*cache(-dependency-path)?:/i, 'no cache');
  }

  // The tag is checked before anything is installed or built, through the environment.
  const verify = runs.findIndex((r) => /check-release\.mjs/.test(r));
  const install = runs.indexOf('node scripts/check.mjs ui-install');
  const make = runs.findIndex((r) => r.startsWith('node scripts/check.mjs') && r.includes('matrix.build'));
  const upload = steps.findIndex((s) =>
    /^actions\/upload-artifact@[0-9a-f]{40}$/.test(usesOf(s).split(' ')[0]),
  );
  assert.ok(verify >= 0 && install >= 0 && make >= 0 && upload >= 0, `steps: ${runs.join(' | ')}`);
  assert.ok(verify < install && install < make && make < upload, 'check-release, ui-install, build, upload');
  const tagStep = steps[verify];
  assert.match(value(tagStep, 'if'), /^github\.event_name == 'push'$/);
  assert.deepEqual(map(block(tagStep, 'env')), { TAG: E('github.ref_name') });
  assert.equal(runs[verify], 'node scripts/check-release.mjs --tag "$env:TAG"');

  assert.deepEqual(checkSteps(runs[make]), [
    'guardrails',
    'ui-build',
    'matrix.build',
    'matrix.installer',
    'clean-tree',
  ]);
  const uploadWith = map(block(steps[upload], 'with'));
  assert.equal(uploadWith.name, `installer-${E('matrix.arch')}`);
  assert.equal(uploadWith.path, `${E('matrix.out')}/*-setup.exe`);
  assert.equal(uploadWith['if-no-files-found'], 'error');

  // The draft job: tags only, contents write, no repository code.
  const release = block(jobs, 'release');
  assert.equal(value(release, 'needs'), 'build');
  assert.equal(
    value(release, 'if').replace(/^\$\{\{\s*(.*?)\s*\}\}$/, '$1'),
    "github.event_name == 'push' && startsWith(github.ref, 'refs/tags/v')",
  );
  assert.match(value(release, 'runs-on'), /^ubuntu-/);
  assert.deepEqual(map(block(release, 'permissions')), { contents: 'write' });
  const releaseSteps = items(block(release, 'steps'));
  for (const step of releaseSteps) {
    assert.doesNotMatch(usesOf(step), /checkout/i, 'the writing job checks out no code');
  }
  const downloads = releaseSteps.filter((s) => usesOf(s) !== '');
  assert.equal(downloads.length, 1, 'one action in the writing job');
  assert.match(usesOf(downloads[0]), /^actions\/download-artifact@[0-9a-f]{40}\b/);
  const download = map(block(downloads[0], 'with'));
  assert.equal(download.pattern, 'installer-*');
  assert.equal(download['merge-multiple'], 'true');
  assert.equal(download.path, 'dist');
  assert.equal(download['digest-mismatch'], 'error');
  for (const input of ['repository', 'run-id', 'github-token']) {
    assert.ok(!(input in download), `the download stays in this run: no ${input}`);
  }

  const draft = releaseSteps.find((s) => (runOf(s) ?? '').includes('gh release create'));
  assert.ok(draft, 'a gh release create step');
  const draftEnv = map(block(draft, 'env'));
  assert.equal(draftEnv.GH_TOKEN, E('github.token'));
  assert.equal(draftEnv.GH_REPO, E('github.repository'));
  assert.equal(draftEnv.TAG, E('github.ref_name'));
  const script = runOf(draft);
  assert.ok(script.includes('dist/YAW_*_x64-setup.exe'), 'the x64 installer pattern');
  assert.ok(script.includes('dist/YAW_*_arm64-setup.exe'), 'the arm64 installer pattern');
  assert.match(script, /\$\{#x64\[@\]\}"?\s+-eq\s+1/);
  assert.match(script, /\$\{#arm64\[@\]\}"?\s+-eq\s+1/);
  assert.match(script, /--draft\b/);
  assert.match(script, /--verify-tag\b/);
  assert.equal(text.match(/gh release create/g)?.length, 1, 'one gh release create');
  assert.doesNotMatch(text, /gh release (edit|upload|delete)\b|--draft[= ]false|gh api\b/);
});

test('release workflow passes the workflow policy', async () => {
  const text = readWorkflow('release.yml');
  const { checkWorkflow } = await import('../check-workflows.mjs');
  assert.deepEqual(checkWorkflow('release.yml', text), []);
});

test('CI builds and checks the Windows installer', () => {
  const windows = block(meaningful(readWorkflow('ci.yml')), 'jobs', 'windows');
  const runs = items(block(windows, 'steps'))
    .map((s) => runOf(s) ?? '')
    .filter((r) => r.startsWith('node scripts/check.mjs') && !r.endsWith('ui-install'));
  assert.equal(runs.length, 1, `check.mjs runs: ${runs.join(' | ')}`);
  const steps = checkSteps(runs[0]);
  const build = steps.indexOf('app-build');
  assert.ok(build >= 0, `app-build in: ${steps.join(' ')}`);
  assert.equal(steps[build + 1], 'installer', `installer right after app-build: ${steps.join(' ')}`);
  assert.ok(steps.indexOf('installer') < steps.indexOf('clean-tree'), 'clean-tree after the installer');
});
