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
const condOf = (step) => value(step, 'if').replace(/^\$\{\{\s*(.*?)\s*\}\}$/, '$1');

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

test('release blocks tag pushes and uploads unsigned previews only on private dispatch', () => {
  const text = readWorkflow('release.yml');
  const root = meaningful(text);
  const jobs = block(root, 'jobs');
  assert.deepEqual(keys(jobs), ['build'], 'only the read-only build job');

  // Triggers: stable version tags and an empty manual dispatch only.
  const on = block(root, 'on');
  assert.deepEqual(keys(on).sort(), ['push', 'workflow_dispatch']);
  const dispatch = entry(on, 'workflow_dispatch');
  assert.equal(scalar(dispatch.value), '', 'empty workflow_dispatch value');
  assert.deepEqual(dispatch.body, [], 'empty workflow_dispatch has no inputs');
  const push = block(on, 'push');
  assert.deepEqual(keys(push), ['tags']);
  const tagsEntry = entry(push, 'tags');
  const tagPatterns = tagsEntry.body.length
    ? items(tagsEntry.body).map((it) => scalar(it[0]))
    : scalar(tagsEntry.value)
        .replace(/^\[(.*)\]$/, '$1')
        .split(',')
        .map((s) => scalar(s))
        .filter(Boolean);
  assert.deepEqual(tagPatterns, ['v[0-9]+.[0-9]+.[0-9]+'], 'exact stable tag pattern');

  // Read-only root permissions and preserved concurrency.
  assert.deepEqual(map(block(root, 'permissions')), { contents: 'read' });
  assert.deepEqual(map(block(root, 'concurrency')), {
    group: `release-${E('github.ref')}`,
    'cancel-in-progress': 'false',
  });
  const rootEnv = map(block(root, 'env'));
  assert.deepEqual(rootEnv, { CARGO_TERM_COLOR: 'always', CARGO_INCREMENTAL: '0' });

  // Single Windows build job with no job-level bypass, permissions override, or approval environment.
  const build = block(jobs, 'build');
  assert.equal(value(build, 'runs-on'), 'windows-2025');
  assert.equal(value(build, 'timeout-minutes'), '60');
  for (const forbidden of ['if', 'permissions', 'environment', 'continue-on-error', 'uses', 'secrets']) {
    assert.ok(!has(build, forbidden), `build job must not define ${forbidden}`);
  }
  const strategy = block(build, 'strategy');
  assert.equal(value(strategy, 'fail-fast'), 'false');
  const rows = items(block(strategy, 'matrix', 'include')).map(map);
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

  // Exactly the nine ordered steps.
  const steps = items(block(build, 'steps'));
  assert.equal(steps.length, 9, 'build job has exactly nine steps');
  for (const [i, step] of steps.entries()) {
    for (const forbidden of ['continue-on-error', 'permissions', 'secrets']) {
      assert.ok(!has(step, forbidden), `step ${i + 1} must not define ${forbidden}`);
    }
    assert.ok(!(has(step, 'uses') && has(step, 'run')), `step ${i + 1} cannot mix uses and run`);
    if (has(step, 'if')) {
      assert.doesNotMatch(
        condOf(step),
        /\b(?:always|failure|cancelled|success)\s*\(/i,
        `step ${i + 1} has no status check override`,
      );
    }
  }

  // 1. Pinned checkout with full history and credentials disabled.
  assert.match(usesOf(steps[0]), /^actions\/checkout@[0-9a-f]{40}$/, 'step 1 is pinned checkout');
  assert.ok(!has(steps[0], 'if') && !has(steps[0], 'env'), 'step 1 has no guard or env');
  assert.deepEqual(map(block(steps[0], 'with')), {
    'fetch-depth': '0',
    'persist-credentials': 'false',
  });

  // 2. Pinned setup-node 24 without cache.
  assert.match(usesOf(steps[1]), /^actions\/setup-node@[0-9a-f]{40}$/, 'step 2 is pinned setup-node');
  assert.ok(!has(steps[1], 'if') && !has(steps[1], 'env'), 'step 2 has no guard or env');
  assert.deepEqual(map(block(steps[1], 'with')), { 'node-version': '24' });

  // 3. Rust toolchain install.
  assert.ok(!has(steps[2], 'uses') && !has(steps[2], 'if') && !has(steps[2], 'env'), 'step 3 is plain run');
  assert.equal(runOf(steps[2]), 'rustup toolchain install');

  // 4. ARM64 target install only for arm64.
  assert.ok(!has(steps[3], 'uses') && !has(steps[3], 'env'), 'step 4 is conditional run');
  assert.equal(condOf(steps[3]), "matrix.arch == 'arm64'");
  assert.equal(runOf(steps[3]), 'rustup target add aarch64-pc-windows-msvc');

  // 5. Push-only tag and main ancestry validation.
  assert.ok(!has(steps[4], 'uses') && !has(steps[4], 'with'), 'step 5 is validation run');
  assert.equal(condOf(steps[4]), "github.event_name == 'push'");
  assert.deepEqual(map(block(steps[4], 'env')), { TAG: E('github.ref_name') });
  assert.equal(runOf(steps[4]), 'node scripts/check-release.mjs --tag "$env:TAG"');

  // 6. Named literal blocker immediately after validation on tag push.
  assert.ok(has(steps[5], 'name') && value(steps[5], 'name').length > 0, 'step 6 is named');
  assert.ok(!has(steps[5], 'uses') && !has(steps[5], 'env') && !has(steps[5], 'with'), 'step 6 is fixed run');
  assert.equal(condOf(steps[5]), "github.event_name == 'push'");
  assert.equal(value(steps[5], 'shell'), 'pwsh');
  assert.equal(runOf(steps[5]), "throw 'Public releases are blocked until code signing is configured.'");

  // 7. Unconditional UI dependency install.
  assert.ok(!has(steps[6], 'uses') && !has(steps[6], 'if') && !has(steps[6], 'env'), 'step 7 is plain run');
  assert.equal(runOf(steps[6]), 'node scripts/check.mjs ui-install');

  // 8. Unconditional guardrails, UI build, target build, target installer, clean-tree.
  assert.ok(!has(steps[7], 'uses') && !has(steps[7], 'if') && !has(steps[7], 'env'), 'step 8 is plain run');
  assert.equal(
    scalar(runOf(steps[7])),
    `node scripts/check.mjs guardrails ui-build ${E('matrix.build')} ${E('matrix.installer')} clean-tree`,
  );
  assert.deepEqual(checkSteps(runOf(steps[7])), [
    'guardrails',
    'ui-build',
    'matrix.build',
    'matrix.installer',
    'clean-tree',
  ]);

  // 9. Sole upload: private workflow_dispatch only, unsigned-preview name, 7-day retention.
  assert.match(
    usesOf(steps[8]),
    /^actions\/upload-artifact@[0-9a-f]{40}$/,
    'step 9 is pinned upload-artifact',
  );
  assert.ok(!has(steps[8], 'env'), 'step 9 has no env');
  assert.equal(
    condOf(steps[8]),
    "github.event_name == 'workflow_dispatch' && github.event.repository.private == true",
  );
  assert.deepEqual(map(block(steps[8], 'with')), {
    name: `unsigned-preview-${E('matrix.arch')}`,
    path: `${E('matrix.out')}/*-setup.exe`,
    'if-no-files-found': 'error',
    'retention-days': '7',
  });

  // Non-comment workflow body must contain no caches, tokens, gh commands, downloads, or signing tools.
  for (const line of root) {
    assert.doesNotMatch(line, /actions\/cache|rust-cache|^\s*cache(-dependency-path)?:/i, 'no cache');
    assert.doesNotMatch(line, /actions\/download-artifact/i, 'no download-artifact');
    assert.doesNotMatch(line, /\bgh\s+(?:release|api)\b/i, 'no gh release or api command');
    assert.doesNotMatch(line, /\b(?:GH_TOKEN|GITHUB_TOKEN|github\.token)\b/i, 'no token mapping');
    assert.doesNotMatch(
      line,
      /\b(?:signtool|signpath|azure-artifact-signing|codesign)\b/i,
      'no signing invocation',
    );
  }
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
