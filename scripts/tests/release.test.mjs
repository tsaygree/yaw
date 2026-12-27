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

const P_COND =
  "github.event_name == 'push' && github.repository == 'tsaygree/yaw' && github.event.repository.visibility == 'public' && github.ref_type == 'tag' && github.event.created == true && github.event.deleted == false && github.event.forced == false";
const M_COND = "github.event_name == 'workflow_dispatch'";
const D_COND = "github.event_name == 'workflow_dispatch' && github.event.repository.private == true";

const PINS = {
  checkout: ['actions/checkout', '3d3c42e5aac5ba805825da76410c181273ba90b1', 'v7.0.1'],
  setupNode: ['actions/setup-node', '949feb2413d6458794dcd2491c4babbbce0c15c1', 'v7.1.0'],
  upload: ['actions/upload-artifact', 'cf430e030ddbb5b0abf93d22962f4752f3646cd9', 'v7.0.2'],
  attest: ['actions/attest-build-provenance', '4d101475d8b20a2381f78447822ac1eab6504dd8', 'v4.2.2'],
  download: ['actions/download-artifact', '9000827ccba6bdab643e8b6fd33ac0654aef8333', 'v8.0.2'],
};

function bareCond(node, label) {
  const cond = entry(node, 'if');
  assert.equal(cond.body.length, 0, `${label}: single-line if`);
  const raw = cond.value.replace(/\s+#.*$/, '').trim();
  assert.ok(
    raw.length > 0 && !raw.includes('${{') && !/^["']/.test(raw),
    `${label}: bare single-line if expression`,
  );
  assert.doesNotMatch(
    raw,
    /\b(?:always|failure|cancelled|success)\s*\(/i,
    `${label}: no status check override`,
  );
  return raw;
}

function listOf(lines, key) {
  const e = entry(lines, key);
  if (e.body.length) return items(e.body).map((it) => scalar(it[0]));
  const raw = scalar(e.value);
  assert.ok(raw.startsWith('[') && raw.endsWith(']'), `${key} is a list`);
  return raw
    .slice(1, -1)
    .split(',')
    .map((s) => scalar(s))
    .filter(Boolean);
}

function checkKeys(lines, required, optional, label) {
  const actual = keys(lines);
  const allowed = new Set([...required, ...optional]);
  for (const k of actual) assert.ok(allowed.has(k), `${label}: unexpected key "${k}"`);
  for (const k of required) assert.ok(actual.includes(k), `${label}: missing key "${k}"`);
  assert.equal(new Set(actual).size, actual.length, `${label}: duplicate keys`);
}

function checkPin(step, [action, sha, version], label) {
  const raw = entry(step, 'uses').value.trim();
  assert.equal(usesOf(step), `${action}@${sha}`, `${label}: pinned ${action}`);
  assert.match(
    raw,
    new RegExp(`\\s+#\\s*${version.replaceAll('.', '\\.')}(?:\\s|$)`),
    `${label}: version comment ${version}`,
  );
}

/** Extract the raw literal `run: |` block body for a job step, keeping comments and blank lines. */
function rawLiteralRun(text, jobId, stepIndex) {
  const lines = text.split(/\r?\n/);
  const jobsIdx = lines.findIndex((l) => /^jobs:\s*(?:#.*)?$/.test(l));
  assert.ok(jobsIdx >= 0, 'jobs block present');
  const jobRe = new RegExp(`^ {2}${jobId}:\\s*(?:#.*)?$`);
  const jobStart = lines.findIndex((l, i) => i > jobsIdx && jobRe.test(l));
  assert.ok(jobStart >= 0, `job ${jobId} present`);
  let jobEnd = lines.length;
  for (let i = jobStart + 1; i < lines.length; i++) {
    if (/^ {0,2}[^\s#]/.test(lines[i])) {
      jobEnd = i;
      break;
    }
  }
  const jobLines = lines.slice(jobStart + 1, jobEnd);
  const stepsIdx = jobLines.findIndex((l) => /^ {4}steps:\s*(?:#.*)?$/.test(l));
  assert.ok(stepsIdx >= 0, `${jobId} steps present`);
  let stepsEnd = jobLines.length;
  for (let i = stepsIdx + 1; i < jobLines.length; i++) {
    if (/^ {0,4}[^\s#]/.test(jobLines[i])) {
      stepsEnd = i;
      break;
    }
  }
  const stepChunks = [];
  for (let i = stepsIdx + 1; i < stepsEnd; i++) {
    const l = jobLines[i];
    if (l.startsWith('      - ')) stepChunks.push([l.replace(/^ {6}- /, '        ')]);
    else if (stepChunks.length) stepChunks.at(-1).push(l);
  }
  const chunk = stepChunks[stepIndex];
  assert.ok(chunk, `${jobId} step ${stepIndex + 1} present`);
  const runIdx = chunk.findIndex((l) => /^ {8}run:\s*\|(?:\s+#.*)?$/.test(l));
  assert.ok(runIdx >= 0, `${jobId} step ${stepIndex + 1} uses literal run: |`);
  let contentIndent;
  const body = [];
  for (let i = runIdx + 1; i < chunk.length; i++) {
    const l = chunk[i];
    if (!l.trim()) {
      body.push('');
      continue;
    }
    const ind = indentOf(l);
    if (contentIndent === undefined) {
      assert.ok(ind > 8, `${jobId} step ${stepIndex + 1} indented literal run body`);
      contentIndent = ind;
    }
    if (ind < contentIndent) break;
    body.push(l.slice(contentIndent));
  }
  while (body.length && body.at(-1) === '') body.pop();
  assert.ok(body.length > 0, `${jobId} step ${stepIndex + 1} nonempty literal run body`);
  return body.join('\n');
}

test('release isolates both installer builds, provenance and draft creation', () => {
  const text = readWorkflow('release.yml');
  const root = meaningful(text);
  const jobs = block(root, 'jobs');
  assert.deepEqual(keys(jobs), ['build_x64', 'build_arm64', 'attest', 'draft'], 'exact release job graph');

  // Root structure, triggers, read-only permissions, concurrency and Rust env.
  checkKeys(root, ['name', 'on', 'permissions', 'concurrency', 'env', 'jobs'], [], 'root');
  assert.equal(value(root, 'name'), 'Release');

  const on = block(root, 'on');
  assert.deepEqual(keys(on).sort(), ['push', 'workflow_dispatch']);
  const dispatch = entry(on, 'workflow_dispatch');
  assert.equal(scalar(dispatch.value), '', 'empty workflow_dispatch value');
  assert.deepEqual(dispatch.body, [], 'empty workflow_dispatch has no inputs');
  const push = block(on, 'push');
  assert.deepEqual(keys(push), ['tags']);
  assert.deepEqual(listOf(push, 'tags'), ['v[0-9]+.[0-9]+.[0-9]+'], 'exact stable tag pattern');

  assert.equal(entry(root, 'permissions').value, '', 'root permissions is block mapping');
  assert.deepEqual(map(block(root, 'permissions')), { contents: 'read' });
  assert.deepEqual(map(block(root, 'concurrency')), {
    group: `release-${E('github.ref')}`,
    'cancel-in-progress': 'false',
  });
  assert.deepEqual(map(block(root, 'env')), { CARGO_TERM_COLOR: 'always', CARGO_INCREMENTAL: '0' });

  // Both read-only Windows build jobs.
  const selectBodies = {};
  const builds = [
    {
      id: 'build_x64',
      arch: 'x64',
      nsis: 'target/release/bundle/nsis',
      buildCmd: 'node scripts/check.mjs guardrails ui-build app-build installer clean-tree',
      armTargetStep: false,
    },
    {
      id: 'build_arm64',
      arch: 'arm64',
      nsis: 'target/aarch64-pc-windows-msvc/release/bundle/nsis',
      buildCmd: 'node scripts/check.mjs guardrails ui-build app-build-arm64 installer-arm64 clean-tree',
      armTargetStep: true,
    },
  ];
  const expectedBuildOutputs = {
    file: E('steps.select.outputs.file'),
    sha256: E('steps.select.outputs.sha256'),
    run_id: E('steps.select.outputs.run_id'),
    attempt: E('steps.select.outputs.attempt'),
    commit: E('steps.select.outputs.commit'),
    artifact_id: E('steps.upload.outputs.artifact-id'),
    artifact_digest: E('steps.upload.outputs.artifact-digest'),
  };

  for (const cfg of builds) {
    const job = block(jobs, cfg.id);
    checkKeys(job, ['if', 'runs-on', 'timeout-minutes', 'outputs', 'steps'], ['name'], cfg.id);
    assert.equal(bareCond(job, cfg.id), `${M_COND} || (${P_COND})`, `${cfg.id} if condition`);
    assert.equal(value(job, 'runs-on'), 'windows-2025');
    assert.equal(value(job, 'timeout-minutes'), '60');
    assert.deepEqual(map(block(job, 'outputs')), expectedBuildOutputs, `${cfg.id} outputs`);

    const steps = items(block(job, 'steps'));
    const expectedCount = cfg.armTargetStep ? 10 : 9;
    assert.equal(steps.length, expectedCount, `${cfg.id} step count`);
    let idx = 0;

    // 1. Pinned checkout.
    checkKeys(steps[idx], ['uses', 'with'], ['name'], `${cfg.id} checkout`);
    checkPin(steps[idx], PINS.checkout, `${cfg.id} checkout`);
    assert.deepEqual(map(block(steps[idx], 'with')), {
      'fetch-depth': '0',
      'persist-credentials': 'false',
    });
    idx++;

    // 2. Pinned setup-node without package-manager cache.
    checkKeys(steps[idx], ['uses', 'with'], ['name'], `${cfg.id} setup-node`);
    checkPin(steps[idx], PINS.setupNode, `${cfg.id} setup-node`);
    assert.deepEqual(map(block(steps[idx], 'with')), {
      'node-version': '24',
      'package-manager-cache': 'false',
    });
    idx++;

    // 3. Rust toolchain install.
    checkKeys(steps[idx], ['run'], ['name'], `${cfg.id} toolchain`);
    assert.equal(runOf(steps[idx]), 'rustup toolchain install');
    idx++;

    // 3b. ARM64 target only on build_arm64.
    if (cfg.armTargetStep) {
      checkKeys(steps[idx], ['run'], ['name'], `${cfg.id} arm64 target`);
      assert.equal(runOf(steps[idx]), 'rustup target add aarch64-pc-windows-msvc');
      idx++;
    }

    // 4. Tag and commit ancestry validation on P only.
    checkKeys(steps[idx], ['if', 'shell', 'env', 'run'], ['name'], `${cfg.id} validate`);
    assert.equal(bareCond(steps[idx], `${cfg.id} validate`), P_COND);
    assert.equal(value(steps[idx], 'shell'), 'pwsh');
    assert.deepEqual(map(block(steps[idx], 'env')), { TAG: E('github.ref_name') });
    assert.equal(entry(steps[idx], 'run').value, '|', `${cfg.id} validate literal run`);
    const validateRaw = rawLiteralRun(text, cfg.id, idx);
    assert.ok(!validateRaw.includes('${{'), `${cfg.id} validate has no Actions expressions`);
    assert.deepEqual(runOf(steps[idx]).split('\n'), [
      '$head = git rev-parse HEAD',
      "if ($LASTEXITCODE -ne 0 -or $head -cne $env:GITHUB_SHA) { throw 'Unexpected release commit' }",
      'node scripts/check-release.mjs --tag "$env:TAG"',
    ]);
    idx++;

    // 5. Plain ui-install.
    checkKeys(steps[idx], ['run'], ['name'], `${cfg.id} ui-install`);
    assert.equal(runOf(steps[idx]), 'node scripts/check.mjs ui-install');
    idx++;

    // 6. Plain build & installer verification.
    checkKeys(steps[idx], ['run'], ['name'], `${cfg.id} build`);
    assert.equal(runOf(steps[idx]), cfg.buildCmd);
    idx++;

    // 7. P-only select step.
    checkKeys(steps[idx], ['id', 'if', 'shell', 'env', 'run'], ['name'], `${cfg.id} select`);
    assert.equal(value(steps[idx], 'id'), 'select');
    assert.equal(bareCond(steps[idx], `${cfg.id} select`), P_COND);
    assert.equal(value(steps[idx], 'shell'), 'node {0}');
    assert.deepEqual(map(block(steps[idx], 'env')), { ARCH: cfg.arch, NSIS: cfg.nsis });
    assert.equal(entry(steps[idx], 'run').value, '|', `${cfg.id} select literal run`);
    const selectRaw = rawLiteralRun(text, cfg.id, idx);
    assert.ok(!selectRaw.includes('${{'), `${cfg.id} select has no Actions expressions`);
    selectBodies[cfg.arch] = selectRaw;
    idx++;

    // 8. P-only raw single-file upload.
    checkKeys(steps[idx], ['id', 'if', 'uses', 'with'], ['name'], `${cfg.id} upload`);
    assert.equal(value(steps[idx], 'id'), 'upload');
    assert.equal(bareCond(steps[idx], `${cfg.id} upload`), P_COND);
    checkPin(steps[idx], PINS.upload, `${cfg.id} upload`);
    assert.deepEqual(map(block(steps[idx], 'with')), {
      path: E('steps.select.outputs.path'),
      archive: 'false',
      'if-no-files-found': 'error',
      overwrite: 'false',
      'retention-days': '1',
    });
    idx++;

    // 9. D-only private preview upload.
    checkKeys(steps[idx], ['if', 'uses', 'with'], ['name'], `${cfg.id} preview`);
    assert.equal(bareCond(steps[idx], `${cfg.id} preview`), D_COND);
    checkPin(steps[idx], PINS.upload, `${cfg.id} preview`);
    assert.deepEqual(map(block(steps[idx], 'with')), {
      name: `unsigned-preview-${cfg.arch}`,
      path: `${cfg.nsis}/*-setup.exe`,
      'if-no-files-found': 'error',
      'retention-days': '7',
    });
    idx++;
    assert.equal(idx, steps.length);
  }
  assert.equal(selectBodies.x64, selectBodies.arm64, 'select step uses identical JS body for both targets');

  // Attest job.
  const attest = block(jobs, 'attest');
  checkKeys(
    attest,
    ['needs', 'if', 'runs-on', 'timeout-minutes', 'permissions', 'env', 'outputs', 'steps'],
    ['name'],
    'attest',
  );
  assert.deepEqual(listOf(attest, 'needs'), ['build_x64', 'build_arm64']);
  assert.equal(
    bareCond(attest, 'attest'),
    `${P_COND} && needs.build_x64.result == 'success' && needs.build_arm64.result == 'success'`,
  );
  assert.equal(value(attest, 'runs-on'), 'ubuntu-24.04');
  assert.equal(value(attest, 'timeout-minutes'), '15');
  assert.equal(entry(attest, 'permissions').value, '', 'attest permissions is block mapping');
  assert.deepEqual(map(block(attest, 'permissions')), {
    contents: 'read',
    'id-token': 'write',
    attestations: 'write',
  });
  assert.deepEqual(map(block(attest, 'env')), {
    BUILD_X64: E('toJSON(needs.build_x64.outputs)'),
    BUILD_ARM64: E('toJSON(needs.build_arm64.outputs)'),
  });
  assert.deepEqual(map(block(attest, 'outputs')), {
    manifest_sha256: E('steps.bind.outputs.manifest_sha256'),
    run_id: E('steps.bind.outputs.run_id'),
    attempt: E('steps.bind.outputs.attempt'),
    commit: E('steps.bind.outputs.commit'),
  });
  const attestSteps = items(block(attest, 'steps'));
  assert.equal(attestSteps.length, 2, 'attest has exactly two steps');
  checkKeys(attestSteps[0], ['id', 'shell', 'run'], ['name'], 'attest bind');
  assert.equal(value(attestSteps[0], 'id'), 'bind');
  assert.equal(value(attestSteps[0], 'shell'), 'node {0}');
  assert.equal(entry(attestSteps[0], 'run').value, '|', 'attest bind literal run');
  assert.ok(!rawLiteralRun(text, 'attest', 0).includes('${{'), 'attest bind has no Actions expressions');

  checkKeys(attestSteps[1], ['uses', 'with'], ['name'], 'attest provenance');
  checkPin(attestSteps[1], PINS.attest, 'attest provenance');
  assert.deepEqual(map(block(attestSteps[1], 'with')), {
    'subject-checksums': 'SHA256SUMS.txt',
    'push-to-registry': 'false',
    'create-storage-record': 'false',
  });

  // Draft job.
  const draft = block(jobs, 'draft');
  checkKeys(
    draft,
    ['needs', 'if', 'runs-on', 'timeout-minutes', 'permissions', 'env', 'steps'],
    ['name'],
    'draft',
  );
  assert.deepEqual(listOf(draft, 'needs'), ['build_x64', 'build_arm64', 'attest']);
  assert.equal(
    bareCond(draft, 'draft'),
    `${P_COND} && needs.build_x64.result == 'success' && needs.build_arm64.result == 'success' && needs.attest.result == 'success'`,
  );
  assert.equal(value(draft, 'runs-on'), 'ubuntu-24.04');
  assert.equal(value(draft, 'timeout-minutes'), '15');
  assert.equal(entry(draft, 'permissions').value, '', 'draft permissions is block mapping');
  assert.deepEqual(map(block(draft, 'permissions')), { contents: 'write' });
  assert.deepEqual(map(block(draft, 'env')), {
    BUILD_X64: E('toJSON(needs.build_x64.outputs)'),
    BUILD_ARM64: E('toJSON(needs.build_arm64.outputs)'),
    ATTEST: E('toJSON(needs.attest.outputs)'),
  });
  const draftSteps = items(block(draft, 'steps'));
  assert.equal(draftSteps.length, 4, 'draft has exactly four steps');

  checkKeys(draftSteps[0], ['id', 'shell', 'run'], ['name'], 'draft bind');
  assert.equal(value(draftSteps[0], 'id'), 'bind');
  assert.equal(value(draftSteps[0], 'shell'), 'node {0}');
  assert.equal(entry(draftSteps[0], 'run').value, '|', 'draft bind literal run');
  assert.ok(!rawLiteralRun(text, 'draft', 0).includes('${{'), 'draft bind has no Actions expressions');

  for (const [i, arch] of [
    [1, 'x64'],
    [2, 'arm64'],
  ]) {
    checkKeys(draftSteps[i], ['uses', 'with'], ['name'], `draft download ${arch}`);
    checkPin(draftSteps[i], PINS.download, `draft download ${arch}`);
    assert.deepEqual(map(block(draftSteps[i], 'with')), {
      'artifact-ids': E(`steps.bind.outputs.${arch}_id`),
      path: arch,
      'skip-decompress': 'true',
      'digest-mismatch': 'error',
    });
  }

  checkKeys(draftSteps[3], ['id', 'shell', 'env', 'run'], ['name'], 'draft create_draft');
  assert.equal(value(draftSteps[3], 'id'), 'create_draft');
  assert.equal(value(draftSteps[3], 'shell'), 'node {0}');
  assert.deepEqual(map(block(draftSteps[3], 'env')), { GH_TOKEN: E('github.token') });
  assert.equal(entry(draftSteps[3], 'run').value, '|', 'draft create_draft literal run');
  assert.ok(
    !rawLiteralRun(text, 'draft', 3).includes('${{'),
    'draft create_draft has no Actions expressions',
  );

  // Global forbidden tokens on YAML lines (outside block scalar bodies): no caches, secrets,
  // signing tools, or tokens outside create_draft env.
  const yamlLines = [];
  let scalarIndent;
  for (const line of text.split(/\r?\n/)) {
    if (scalarIndent !== undefined) {
      if (!line.trim()) continue;
      const ind = indentOf(line);
      if (ind >= scalarIndent) continue;
      scalarIndent = undefined;
    }
    if (!line.trim() || line.trimStart().startsWith('#')) continue;
    yamlLines.push(line);
    if (/:\s*[|>](?:[+-][1-9]?|[1-9][+-]?)?(?:\s+#.*)?$/.test(line)) {
      scalarIndent = indentOf(line) + 1;
    }
  }
  const tokenLines = yamlLines.filter((line) => /\b(?:GH_TOKEN|GITHUB_TOKEN|github\.token)\b/i.test(line));
  assert.ok(
    tokenLines.every((line) => /^\s*GH_TOKEN:\s*\$\{\{\s*github\.token\s*\}\}\s*(?:#.*)?$/.test(line)),
    `token mapping limited to create_draft env, saw: ${tokenLines.join(' | ')}`,
  );
  assert.equal(tokenLines.length, 1, 'exactly one GH_TOKEN mapping in release.yml');
  for (const line of yamlLines) {
    assert.doesNotMatch(line, /actions\/cache|rust-cache|^\s*cache(-dependency-path)?:/i, 'no cache');
    assert.doesNotMatch(line, /\bsecrets\b/i, 'no secrets context');
    assert.doesNotMatch(
      line,
      /\b(?:signtool|signpath|azure-artifact-signing|codesign)\b/i,
      'no signing invocation',
    );
  }
});

/** Slice a job section from release.yml text, apply `mutate(jobText)`, and assert it changed. */
function mutateJob(text, jobId, mutate, label) {
  const lines = text.split('\n');
  const jobRe = new RegExp(`^ {2}${jobId}:\\s*(?:#.*)?$`);
  const start = lines.findIndex((l) => jobRe.test(l));
  assert.ok(start >= 0, `${label}: job ${jobId} exists`);
  let end = lines.length;
  for (let i = start + 1; i < lines.length; i++) {
    if (/^ {0,2}[^\s#]/.test(lines[i])) {
      end = i;
      break;
    }
  }
  const before = lines.slice(start, end).join('\n');
  const after = mutate(before);
  assert.notEqual(after, before, `${label}: mutation changed job ${jobId}`);
  return [...lines.slice(0, start), ...after.split('\n'), ...lines.slice(end)].join('\n');
}

/** Append a step line block at the end of a job's `steps:` sequence. */
function appendStep(jobText, stepBlock, label) {
  const lines = jobText.split('\n');
  const stepsStart = lines.findIndex((l) => /^ {4}steps:\s*(?:#.*)?$/.test(l));
  assert.ok(stepsStart >= 0, `${label}: steps section exists`);
  let stepsEnd = lines.length;
  for (let i = stepsStart + 1; i < lines.length; i++) {
    if (/^ {0,4}[^\s#]/.test(lines[i])) {
      stepsEnd = i;
      break;
    }
  }
  while (stepsEnd > stepsStart + 1 && !lines[stepsEnd - 1].trim()) stepsEnd--;
  return [...lines.slice(0, stepsEnd), ...stepBlock.split('\n'), ...lines.slice(stepsEnd)].join('\n');
}

/** Mutate a specific step inside a job, identified by a predicate over step text. */
function mutateStep(jobText, predicate, mutate, label) {
  const lines = jobText.split('\n');
  const stepsStart = lines.findIndex((l) => /^ {4}steps:\s*(?:#.*)?$/.test(l));
  assert.ok(stepsStart >= 0, `${label}: steps section exists`);
  let stepsEnd = lines.length;
  for (let i = stepsStart + 1; i < lines.length; i++) {
    if (/^ {0,4}[^\s#]/.test(lines[i])) {
      stepsEnd = i;
      break;
    }
  }
  const stepStarts = [];
  for (let i = stepsStart + 1; i < stepsEnd; i++) {
    if (lines[i].startsWith('      - ')) stepStarts.push(i);
  }
  const ranges = stepStarts.map((s, idx) => [
    s,
    idx + 1 < stepStarts.length ? stepStarts[idx + 1] : stepsEnd,
  ]);
  const matches = ranges.filter(([s, e]) => predicate(lines.slice(s, e).join('\n')));
  assert.equal(matches.length, 1, `${label}: matched exactly one step`);
  const [s, e] = matches[0];
  const before = lines.slice(s, e).join('\n');
  const after = mutate(before);
  assert.notEqual(after, before, `${label}: mutation changed step`);
  return [...lines.slice(0, s), ...after.split('\n'), ...lines.slice(e)].join('\n');
}

/** Replace one match inside `text` and assert the text changed. */
function swapOnce(text, pattern, replacement, label) {
  const next = text.replace(pattern, replacement);
  assert.notEqual(next, text, `${label}: replacement changed text`);
  return next;
}

test('only the reviewed release workflow may request its three write grants', async () => {
  const { checkWorkflow, checkWorkflows } = await import('../check-workflows.mjs');
  assert.equal(typeof checkWorkflows, 'function', 'repository workflow policy');

  const ci = readWorkflow('ci.yml');
  const rel = readWorkflow('release.yml');
  assert.deepEqual(
    checkWorkflows(
      new Map([
        ['ci.yml', ci],
        ['release.yml', rel],
      ]),
    ),
    [],
    'real ci.yml and release.yml pass',
  );

  const REVIEWED = /reviewed release\.yml/i;
  const expectReviewed = (files, label, extraRe) => {
    const out = checkWorkflows(files);
    assert.ok(
      out.some((f) => REVIEWED.test(f)),
      `${label}: expected reviewed release.yml diagnostic, got:\n${out.join('\n')}`,
    );
    if (extraRe) {
      assert.ok(
        out.some((f) => extraRe.test(f)),
        `${label}: expected ${extraRe}, got:\n${out.join('\n')}`,
      );
    }
    return out;
  };
  const withRel = (text) =>
    new Map([
      ['ci.yml', ci],
      ['release.yml', text],
    ]);

  // Deletion, wholly read-only replacement, comment-only, and trailing whitespace-only changes.
  expectReviewed(new Map([['ci.yml', ci]]), 'deleted release.yml');
  const readOnlyRel = [
    'name: Release',
    'on:',
    '  workflow_dispatch:',
    'permissions:',
    '  contents: read',
    'jobs:',
    '  build:',
    '    runs-on: ubuntu-24.04',
    '    steps:',
    '      - run: echo ok',
    '',
  ].join('\n');
  assert.deepEqual(
    checkWorkflow('release.yml', readOnlyRel),
    [],
    'read-only replacement passes generic check',
  );
  expectReviewed(withRel(readOnlyRel), 'wholly read-only replacement');

  const commentedRel = `# harmless review comment\n${rel}`;
  expectReviewed(withRel(commentedRel), 'comment-only change');
  const genericCommented = checkWorkflow('release.yml', commentedRel);
  assert.ok(
    genericCommented.some((f) => /write/i.test(f)),
    `comment-changed release.yml must fail generic write check, got:\n${genericCommented.join('\n')}`,
  );

  const trailingWsRel = swapOnce(rel, '\n', ' \n', 'trailing whitespace');
  expectReviewed(withRel(trailingWsRel), 'trailing whitespace-only change');

  // Swap validation step past ui-install in build_x64.
  const movedValidation = mutateJob(
    rel,
    'build_x64',
    (job) => {
      const lines = job.split('\n');
      const stepsStart = lines.findIndex((l) => /^ {4}steps:\s*(?:#.*)?$/.test(l));
      const starts = [];
      for (let i = stepsStart + 1; i < lines.length; i++) {
        if (lines[i].startsWith('      - ')) starts.push(i);
      }
      const chunks = starts.map((s, idx) =>
        lines.slice(s, idx + 1 < starts.length ? starts[idx + 1] : lines.length),
      );
      const valIdx = chunks.findIndex((c) => c.join('\n').includes('check-release.mjs'));
      const uiIdx = chunks.findIndex((c) => c.join('\n').includes('ui-install'));
      assert.ok(valIdx >= 0 && uiIdx > valIdx, 'validation precedes ui-install');
      const swapped = [...chunks];
      const [valChunk] = swapped.splice(valIdx, 1);
      swapped.splice(uiIdx, 0, valChunk);
      return [...lines.slice(0, stepsStart + 1), ...swapped.flat()].join('\n');
    },
    'move validation past ui-install',
  );

  // Broaden GH_TOKEN from draft.create_draft step env to draft job env.
  const broadenedToken = mutateJob(
    rel,
    'draft',
    (job) => {
      const withoutStepToken = mutateStep(
        job,
        (s) => s.includes('id: create_draft'),
        (s) => s.replace(/\n {8}env:\s*(?:#[^\n]*)?\n {10}GH_TOKEN:[^\n]*/, ''),
        'remove step GH_TOKEN',
      );
      return swapOnce(
        withoutStepToken,
        /( {4}env:\n(?: {6}[^\n]+\n)+)/,
        `$1      GH_TOKEN: ${E('github.token')}\n`,
        'add job GH_TOKEN',
      );
    },
    'broaden token placement',
  );

  const mutations = [
    ['widen tags', swapOnce(rel, 'v[0-9]+.[0-9]+.[0-9]+', 'v*', 'widen tags')],
    ['add PR trigger', swapOnce(rel, /^on:\n/m, 'on:\n  pull_request:\n', 'add PR trigger')],
    [
      'add dispatch input',
      swapOnce(
        rel,
        /^ {2}workflow_dispatch:\s*$/m,
        '  workflow_dispatch:\n    inputs:\n      mode:\n        type: string',
        'add dispatch input',
      ),
    ],
    [
      'remove push check on draft',
      mutateJob(
        rel,
        'draft',
        (j) => swapOnce(j, "github.event_name == 'push' && ", '', 'draft push check'),
        'remove push check on draft',
      ),
    ],
    [
      'remove push check on upload',
      mutateJob(
        rel,
        'build_x64',
        (j) =>
          mutateStep(
            j,
            (s) => s.includes('id: upload'),
            (s) => swapOnce(s, "github.event_name == 'push' && ", '', 'upload push check'),
            'upload step push check',
          ),
        'remove push check on upload',
      ),
    ],
    [
      'enable public preview',
      mutateJob(
        rel,
        'build_x64',
        (j) =>
          mutateStep(
            j,
            (s) => s.includes('unsigned-preview-x64'),
            (s) => swapOnce(s, ' && github.event.repository.private == true', '', 'preview private check'),
            'enable public preview step',
          ),
        'enable public preview',
      ),
    ],
    [
      'allow forced tags',
      mutateJob(
        rel,
        'attest',
        (j) => swapOnce(j, ' && github.event.forced == false', '', 'attest forced check'),
        'allow forced tags',
      ),
    ],
    [
      'alter needs',
      mutateJob(
        rel,
        'draft',
        (j) =>
          j.includes('[build_x64, build_arm64, attest]')
            ? swapOnce(j, '[build_x64, build_arm64, attest]', '[build_x64, build_arm64]', 'draft needs flow')
            : swapOnce(j, /\n {6}- attest\b/, '', 'draft needs block'),
        'alter needs',
      ),
    ],
    [
      'add always()',
      mutateJob(
        rel,
        'draft',
        (j) => swapOnce(j, /^( {4}if:\s*)/m, '$1always() && ', 'draft always()'),
        'add always()',
      ),
    ],
    [
      'add continue-on-error',
      mutateJob(
        rel,
        'build_x64',
        (j) =>
          swapOnce(j, /^( {4}runs-on:[^\n]*\n)/m, '$1    continue-on-error: true\n', 'continue-on-error'),
        'add continue-on-error',
      ),
    ],
    ['move validation past ui-install', movedValidation],
    [
      'drop installer check',
      mutateJob(
        rel,
        'build_x64',
        (j) => swapOnce(j, 'app-build installer clean-tree', 'app-build clean-tree', 'drop installer'),
        'drop installer check',
      ),
    ],
    [
      'add root write',
      swapOnce(rel, /^permissions:\n {2}contents: read$/m, 'permissions:\n  contents: write', 'root write'),
      /write/i,
    ],
    [
      'add build write',
      mutateJob(
        rel,
        'build_x64',
        (j) =>
          swapOnce(
            j,
            /^( {4}runs-on:[^\n]*\n)/m,
            '$1    permissions:\n      contents: write\n',
            'build write',
          ),
        'add build write',
      ),
      /write/i,
    ],
    [
      'extra attestation contents write',
      mutateJob(
        rel,
        'attest',
        (j) => swapOnce(j, /^( {6}contents:\s*)read\b/m, '$1write', 'attest contents write'),
        'extra attestation contents write',
      ),
      /write/i,
    ],
    [
      'draft id-token write',
      mutateJob(
        rel,
        'draft',
        (j) =>
          swapOnce(j, /^( {6}contents:\s*write[^\n]*\n)/m, '$1      id-token: write\n', 'draft id-token'),
        'draft id-token write',
      ),
      /write/i,
    ],
    [
      'remove required grant',
      mutateJob(
        rel,
        'attest',
        (j) => swapOnce(j, /\n {6}attestations:\s*write[^\n]*/, '', 'remove attestations grant'),
        'remove required grant',
      ),
    ],
    [
      'use flow-map grant',
      mutateJob(
        rel,
        'draft',
        (j) =>
          swapOnce(
            j,
            /^ {4}permissions:\n {6}contents:\s*write[^\n]*$/m,
            '    permissions: { contents: write }',
            'flow-map grant',
          ),
        'use flow-map grant',
      ),
      /write/i,
    ],
    [
      'add encoded secret',
      mutateJob(
        rel,
        'build_x64',
        (j) => appendStep(j, `      - run: "echo '${E('toJSON(\\u0073ecrets)')}'"`, 'add encoded secret'),
        'add encoded secret',
      ),
      /secret/i,
    ],
    [
      'enable cache',
      mutateJob(
        rel,
        'build_x64',
        (j) =>
          mutateStep(
            j,
            (s) => s.includes('actions/setup-node@'),
            (s) =>
              swapOnce(
                s,
                /^(\s*package-manager-cache:\s*)(['"]?)false\2/m,
                '          cache: npm',
                'enable setup-node cache',
              ),
            'setup-node cache step',
          ),
        'enable cache',
      ),
      /cache/i,
    ],
    [
      'change pinned SHA to another full SHA',
      mutateJob(
        rel,
        'build_x64',
        (j) => swapOnce(j, PINS.checkout[1], 'b'.repeat(40), 'different full SHA'),
        'change pinned SHA',
      ),
    ],
    [
      'add privileged checkout',
      mutateJob(
        rel,
        'draft',
        (j) => appendStep(j, `      - uses: ${PINS.checkout[0]}@${PINS.checkout[1]}`, 'privileged checkout'),
        'privileged checkout',
      ),
    ],
    [
      'add privileged local action',
      mutateJob(
        rel,
        'attest',
        (j) => appendStep(j, '      - uses: ./.github/actions/local', 'privileged local action'),
        'privileged local action',
      ),
    ],
    [
      'add privileged extra run',
      mutateJob(
        rel,
        'attest',
        (j) => appendStep(j, '      - run: echo extra', 'privileged extra run'),
        'privileged extra run',
      ),
    ],
    [
      'change build output mapping',
      mutateJob(
        rel,
        'build_x64',
        (j) => swapOnce(j, 'steps.select.outputs.sha256', 'steps.select.outputs.file', 'output mapping'),
        'change build output mapping',
      ),
    ],
    [
      'change subject-checksums',
      mutateJob(
        rel,
        'attest',
        (j) =>
          swapOnce(
            j,
            /^(\s*subject-checksums:\s*)(['"]?)SHA256SUMS\.txt\2/m,
            '$1other.txt',
            'subject-checksums',
          ),
        'change subject-checksums',
      ),
    ],
    [
      'change raw upload mode',
      mutateJob(
        rel,
        'build_x64',
        (j) =>
          mutateStep(
            j,
            (s) => s.includes('id: upload'),
            (s) => swapOnce(s, /^(\s*archive:\s*)(['"]?)false\2/m, '$1true', 'upload archive'),
            'raw upload archive',
          ),
        'change raw upload mode',
      ),
    ],
    [
      'change raw upload path',
      mutateJob(
        rel,
        'build_x64',
        (j) =>
          mutateStep(
            j,
            (s) => s.includes('id: upload'),
            (s) => swapOnce(s, 'steps.select.outputs.path', 'steps.select.outputs.file', 'raw upload path'),
            'raw upload path step',
          ),
        'change raw upload path',
      ),
    ],
    [
      'swap one download ID',
      mutateJob(
        rel,
        'draft',
        (j) => swapOnce(j, 'steps.bind.outputs.arm64_id', 'steps.bind.outputs.x64_id', 'swap download id'),
        'swap one download ID',
      ),
    ],
    [
      'change digest-mismatch',
      mutateJob(
        rel,
        'draft',
        (j) => swapOnce(j, /^(\s*digest-mismatch:\s*)(['"]?)error\2/m, '$1warn', 'digest-mismatch'),
        'change digest-mismatch',
      ),
    ],
    [
      'add run-id override',
      mutateJob(
        rel,
        'draft',
        (j) =>
          mutateStep(
            j,
            (s) => s.includes('steps.bind.outputs.x64_id'),
            (s) => `${s}\n          run-id: "1"`,
            'download run-id override',
          ),
        'add run-id override',
      ),
    ],
    [
      'alter inline JS line',
      mutateJob(
        rel,
        'draft',
        (j) =>
          mutateStep(
            j,
            (s) => s.includes('id: create_draft'),
            (s) => swapOnce(s, /( {8}run:\s*\|[^\n]*\n)( +)/, '$1$2// altered\n$2', 'alter inline JS'),
            'alter create_draft JS',
          ),
        'alter inline JS line',
      ),
    ],
    ['broaden token placement', broadenedToken],
    [
      'remove --draft',
      mutateJob(
        rel,
        'draft',
        (j) =>
          mutateStep(
            j,
            (s) => s.includes('id: create_draft'),
            (s) => swapOnce(s, /(['"])--draft\1,?\s*/, '', 'remove --draft'),
            'remove --draft flag',
          ),
        'remove --draft',
      ),
    ],
  ];

  for (const [label, mutated, extraRe] of mutations) {
    expectReviewed(withRel(mutated), label, extraRe);
  }

  // Combined secret and write case: separate secret and write findings without leaking marker.
  const secretAndWrite = mutateJob(
    rel,
    'build_x64',
    (j) =>
      appendStep(
        swapOnce(
          j,
          /^( {4}runs-on:[^\n]*\n)/m,
          '$1    permissions:\n      packages: write\n',
          'combined write',
        ),
        `      - run: echo "${E('secrets.CANARY_RELEASE_TOKEN')}"`,
        'combined secret',
      ),
    'combined secret and write',
  );
  const combinedOut = expectReviewed(withRel(secretAndWrite), 'combined secret and write');
  assert.ok(
    combinedOut.some((f) => /secret/i.test(f) && !/write/i.test(f)),
    `separate secret finding:\n${combinedOut.join('\n')}`,
  );
  assert.ok(
    combinedOut.some((f) => /write/i.test(f) && !/secret/i.test(f)),
    `separate write finding:\n${combinedOut.join('\n')}`,
  );
  for (const f of combinedOut) {
    assert.ok(!f.includes('CANARY_RELEASE_TOKEN') && !f.includes('CANARY'), `no secret marker leak: ${f}`);
  }

  // Copies of release.yml under other filenames (including release.yaml) are rejected for write grants.
  for (const altName of ['release.yaml', 'copy.yml']) {
    const altFindings = checkWorkflows(
      new Map([
        ['ci.yml', ci],
        ['release.yml', rel],
        [altName, rel],
      ]),
    );
    assert.ok(
      altFindings.some((f) => f.includes(altName) && /write/i.test(f)),
      `${altName} must be rejected for write grants, got:\n${altFindings.join('\n')}`,
    );
  }

  // Extra writing CI job needs only the write diagnostic.
  const ciWithWriter = [
    ci.trimEnd(),
    '  extra:',
    '    runs-on: ubuntu-24.04',
    '    permissions:',
    '      contents: write',
    '    steps:',
    '      - run: echo x',
    '',
  ].join('\n');
  const ciWriteOut = checkWorkflows(
    new Map([
      ['ci.yml', ciWithWriter],
      ['release.yml', rel],
    ]),
  );
  assert.ok(
    ciWriteOut.some((f) => f.includes('ci.yml') && /write/i.test(f)),
    `extra writing CI job must fail write check, got:\n${ciWriteOut.join('\n')}`,
  );
  assert.ok(
    !ciWriteOut.some((f) => REVIEWED.test(f)),
    `extra writing CI job should not report reviewed release.yml mismatch:\n${ciWriteOut.join('\n')}`,
  );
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
