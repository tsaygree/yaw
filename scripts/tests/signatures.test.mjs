// Tests for standalone Windows Authenticode signature verification and check runner wiring.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import {
  mkdirSync,
  mkdtempSync,
  readFileSync,
  renameSync,
  rmSync,
  symlinkSync,
  unlinkSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { ROOT } from '../lib.mjs';

const ARM64_TARGET = 'aarch64-pc-windows-msvc';
const VERSION = '1.2.3';
const OLD_SDK = '11.0.9.0';
const NEW_SDK = '11.0.10.0';
const PIN_LOWER = 'a1b2c3d4e5'.repeat(4);
const PIN_MIXED = 'a1B2c3D4e5'.repeat(4);
const PIN_UPPER = PIN_LOWER.toUpperCase();
const METADATA_JSON = JSON.stringify({
  packages: [
    { name: 'yaw-core', version: '9.9.9' },
    { name: 'yaw', version: VERSION },
  ],
});
const BYTE = Buffer.from([0x5a]);

function cleanEnvWithoutPin() {
  const env = {};
  for (const [key, value] of Object.entries(process.env)) {
    const lower = key.toLowerCase();
    if (lower === 'yaw_signer_thumbprint' || lower === 'ci') continue;
    env[key] = value;
  }
  return env;
}

function createFixture(t, { sdkVersions = [OLD_SDK, NEW_SDK], skipSetup = null } = {}) {
  const base = mkdtempSync(join(tmpdir(), 'yaw-sig-'));
  const links = [];
  t.after(() => {
    for (const link of links) {
      try {
        unlinkSync(link);
      } catch {
        // Already removed or never created.
      }
    }
    rmSync(base, { recursive: true, force: true });
  });

  const root = join(base, 'yaw repo & test');
  const programFiles = join(base, 'Program Files (x86)');
  const kitsBin = join(programFiles, 'Windows Kits', '10', 'bin');
  mkdirSync(root, { recursive: true });
  mkdirSync(kitsBin, { recursive: true });

  const sdkPaths = {};
  for (const ver of sdkVersions) {
    const dir = join(kitsBin, ver, 'x64');
    mkdirSync(dir, { recursive: true });
    const tool = join(dir, 'signtool.exe');
    writeFileSync(tool, BYTE);
    sdkPaths[ver] = tool;
  }

  const x64Dir = join(root, 'target', 'release');
  const x64Bundle = join(x64Dir, 'bundle');
  const x64Nsis = join(x64Bundle, 'nsis');
  const arm64Dir = join(root, 'target', ARM64_TARGET, 'release');
  const arm64Bundle = join(arm64Dir, 'bundle');
  const arm64Nsis = join(arm64Bundle, 'nsis');
  mkdirSync(x64Nsis, { recursive: true });
  mkdirSync(arm64Nsis, { recursive: true });

  const x64App = join(x64Dir, 'yaw.exe');
  const x64Setup = join(x64Nsis, `YAW_${VERSION}_x64-setup.exe`);
  const arm64App = join(arm64Dir, 'yaw.exe');
  const arm64Setup = join(arm64Nsis, `YAW_${VERSION}_arm64-setup.exe`);

  writeFileSync(x64App, BYTE);
  if (skipSetup !== 'x64') writeFileSync(x64Setup, BYTE);
  writeFileSync(arm64App, BYTE);
  if (skipSetup !== 'arm64') writeFileSync(arm64Setup, BYTE);

  const env = {
    'ProgramFiles(x86)': programFiles,
    YAW_SIGNER_THUMBPRINT: PIN_LOWER,
    PATH: '',
  };

  return {
    base,
    root,
    programFiles,
    kitsBin,
    sdkOld: sdkPaths[OLD_SDK],
    sdkNew: sdkPaths[NEW_SDK],
    x64Dir,
    x64Bundle,
    x64Nsis,
    x64App,
    x64Setup,
    arm64Dir,
    arm64Bundle,
    arm64Nsis,
    arm64App,
    arm64Setup,
    env,
    trackLink(linkPath) {
      links.push(linkPath);
    },
  };
}

function createRunner({ cargo, sign } = {}) {
  const calls = [];
  let signIndex = 0;
  const run = (command, args, options) => {
    calls.push({
      command,
      args: Array.isArray(args) ? [...args] : args,
      options: options ? { ...options } : options,
    });
    if (command === 'cargo') {
      if (cargo) return cargo(command, args, options);
      return { status: 0, signal: null, stdout: METADATA_JSON, stderr: '' };
    }
    const idx = signIndex++;
    if (sign) return sign(idx, command, args, options);
    return { status: 0, signal: null, stdout: 'Verified\n', stderr: '' };
  };
  return { run, calls };
}

function assertSafeSpawnOptions(options, root, label) {
  assert.ok(options && typeof options === 'object', `${label}: options passed`);
  assert.equal(options.cwd, root, `${label}: cwd is checkout root`);
  assert.equal(options.shell, false, `${label}: shell is explicitly false`);
  assert.equal(options.windowsHide, true, `${label}: windowsHide is true`);
  assert.equal(options.encoding, 'utf8', `${label}: encoding is utf8`);
  assert.ok(
    options.stdio === undefined ||
      options.stdio === 'pipe' ||
      (Array.isArray(options.stdio) && options.stdio.every((s) => s !== 'inherit')),
    `${label}: stdio is not inherited`,
  );
  assert.ok(
    typeof options.timeout === 'number' && Number.isFinite(options.timeout) && options.timeout > 0,
    `${label}: finite positive timeout`,
  );
}

function assertNoLeaks(findings, secrets, label) {
  const joined = findings.join('\n');
  assert.doesNotMatch(joined, /^\s+at /m, `${label}: no stack trace`);
  for (const secret of secrets) {
    if (!secret) continue;
    assert.ok(!joined.toLowerCase().includes(secret.toLowerCase()), `${label}: leaked sensitive text`);
  }
}

function expectTargetKindFinding(findings, target, kind, label) {
  const targetRe = new RegExp(`\\b${target}\\b`, 'i');
  const kindRe = new RegExp(`\\b${kind}\\b`, 'i');
  assert.ok(
    findings.some((f) => targetRe.test(f) && kindRe.test(f)),
    `${label}: expected finding naming ${target} and ${kind}, got:\n${findings.join('\n')}`,
  );
}

test('signature verification is listed and explicit only', async () => {
  const { STEPS, GROUPS, executeStep } = await import('../check.mjs');
  assert.ok(STEPS['verify-signatures'], 'missing verify-signatures');
  const step = STEPS['verify-signatures'];
  assert.equal(typeof step.what, 'string');
  assert.ok(step.what.trim().length > 0, 'verify-signatures has a description');
  assert.deepEqual(step.run(), [
    { command: process.execPath, args: [join('scripts', 'check-signatures.mjs')] },
  ]);
  assert.equal(step.windowsOnly, undefined, 'no windowsOnly skip path');
  assert.equal(step.needs, undefined, 'no needs skip path');
  assert.equal(step.output, undefined, 'no output hook');

  const listed = spawnSync(process.execPath, [join(ROOT, 'scripts', 'check.mjs'), 'list'], {
    cwd: ROOT,
    encoding: 'utf8',
    windowsHide: true,
  });
  assert.equal(listed.status, 0, listed.stderr);
  const matches = listed.stdout.match(/^verify-signatures\b/gm) ?? [];
  assert.equal(matches.length, 1, 'list displays verify-signatures exactly once');

  assert.ok(!GROUPS.dev.includes('verify-signatures'), 'excluded from dev');
  assert.ok(!GROUPS.gate.includes('verify-signatures'), 'excluded from gate');
  assert.ok(
    !STEPS.guardrails.run().some((c) => c.args?.includes(join('scripts', 'check-signatures.mjs'))),
    'excluded from guardrails',
  );

  for (const wf of ['ci.yml', 'release.yml']) {
    const text = readFileSync(join(ROOT, '.github', 'workflows', wf), 'utf8');
    assert.ok(!text.includes('verify-signatures'), `${wf} does not invoke verify-signatures`);
    assert.ok(!text.includes('check-signatures.mjs'), `${wf} does not invoke check-signatures.mjs`);
  }

  const failed = executeStep('verify-signatures', () => ({ ok: false, note: '' }));
  assert.equal(failed.status, 'failed', 'executeStep reports failure when child fails');
});

test('explicit signature CLI fails without configuration or with arguments', () => {
  const env = cleanEnvWithoutPin();
  const r = spawnSync(process.execPath, [join(ROOT, 'scripts', 'check.mjs'), 'verify-signatures'], {
    cwd: ROOT,
    env,
    encoding: 'utf8',
    windowsHide: true,
  });
  const combined = `${r.stdout ?? ''}\n${r.stderr ?? ''}`;
  assert.equal(r.status, 1, `verification fails, never skips (got ${r.status})\n${combined}`);
  assert.match(combined, /^failed\s+verify-signatures\b/m, 'summary reports failed verify-signatures');
  assert.doesNotMatch(combined, /^skipped\s+verify-signatures\b/m, 'never reports skipped');
  assert.doesNotMatch(combined, /unknown step/i, 'step is registered');
  assert.doesNotMatch(combined, /^\s+at /m, 'no stack trace');
  assert.ok(!combined.includes(ROOT), 'no checkout root path in output');
  if (process.platform === 'win32') {
    assert.match(combined, /thumbprint|YAW_SIGNER_THUMBPRINT/i, 'reports thumbprint issue on Windows');
  } else {
    assert.match(combined, /windows/i, 'reports Windows requirement on non-Windows');
  }

  const canaryArg = '--unexpected-canary-arg-9173';
  const direct = spawnSync(process.execPath, [join(ROOT, 'scripts', 'check-signatures.mjs'), canaryArg], {
    cwd: ROOT,
    env,
    encoding: 'utf8',
    windowsHide: true,
  });
  const directOut = `${direct.stdout ?? ''}\n${direct.stderr ?? ''}`;
  assert.equal(direct.status, 1, `direct CLI rejects arguments (got ${direct.status})\n${directOut}`);
  assert.match(directOut, /usage|argument/i, 'reports usage finding');
  assert.ok(!directOut.includes(canaryArg), 'does not echo unexpected argument');
  assert.doesNotMatch(directOut, /^\s+at /m, 'no stack trace from direct CLI');
});

test('verification checks all four exact outputs with the approved signer', async (t) => {
  const { checkSignatures } = await import('../check-signatures.mjs');
  const fx = createFixture(t);
  writeFileSync(join(fx.x64Nsis, 'unrelated.exe'), BYTE);
  writeFileSync(join(fx.arm64Nsis, 'unrelated.exe'), BYTE);

  const expectedOrder = [fx.x64App, fx.x64Setup, fx.arm64App, fx.arm64Setup];
  for (const [label, pin] of [
    ['lowercase pin', PIN_LOWER],
    ['mixed-case pin', PIN_MIXED],
    ['uppercase pin', PIN_UPPER],
  ]) {
    const { run, calls } = createRunner();
    const findings = checkSignatures({
      root: fx.root,
      platform: 'win32',
      env: { ...fx.env, YAW_SIGNER_THUMBPRINT: pin },
      run,
    });
    assert.deepEqual(findings, [], `${label}: expected no findings`);
    assert.equal(calls.length, 5, `${label}: 1 metadata call + 4 signtool calls`);

    const [meta, ...signCalls] = calls;
    assert.equal(meta.command, 'cargo', `${label}: metadata uses cargo`);
    assert.deepEqual(
      meta.args,
      ['metadata', '--no-deps', '--format-version', '1', '--locked'],
      `${label}: locked metadata args`,
    );
    assertSafeSpawnOptions(meta.options, fx.root, `${label} metadata`);

    for (const [i, expectedFile] of expectedOrder.entries()) {
      const call = signCalls[i];
      assert.equal(call.command, fx.sdkNew, `${label} call ${i + 1}: uses newest x64 SDK signtool`);
      assert.equal(call.args.length, 8, `${label} call ${i + 1}: exact arg count`);
      assert.deepEqual(
        call.args.slice(0, 6),
        ['verify', '/pa', '/all', '/v', '/tw', '/sha1'],
        `${label} call ${i + 1}: exact signtool flags`,
      );
      assert.equal(
        call.args[6].toLowerCase(),
        pin.toLowerCase(),
        `${label} call ${i + 1}: exact approved thumbprint`,
      );
      assert.equal(call.args[7], expectedFile, `${label} call ${i + 1}: exact absolute file argument`);
      assertSafeSpawnOptions(call.options, fx.root, `${label} signtool ${i + 1}`);
    }

    for (const call of calls) {
      assert.doesNotMatch(
        call.command,
        /(?:^|[\\/])(?:cmd|powershell|pwsh|sh|bash|yaw|.*-setup)(?:\.exe)?$/i,
        `${label}: never invokes a shell or candidate binary`,
      );
    }
  }
});

test('verification requires Windows and one independent thumbprint', async (t) => {
  const { checkSignatures } = await import('../check-signatures.mjs');
  const fx = createFixture(t);

  for (const platform of ['linux', 'darwin']) {
    const { run, calls } = createRunner();
    const findings = checkSignatures({ root: fx.root, platform, env: fx.env, run });
    assert.ok(findings.length > 0, `${platform}: fails outside Windows`);
    assert.match(findings.join('\n'), /windows/i, `${platform}: reports Windows requirement`);
    assert.equal(calls.length, 0, `${platform}: zero tool calls`);
    assertNoLeaks(findings, [fx.base, fx.root, PIN_LOWER], platform);
  }

  const canaryPin = 'CANARY_THUMBPRINT_SECRET_VALUE_991234567';
  const badPins = [
    ['missing', undefined],
    ['empty', ''],
    ['nonstring', 1234567890],
    ['39 chars', 'a'.repeat(39)],
    ['41 chars', 'a'.repeat(41)],
    ['nonhex', `${'a'.repeat(39)}g`],
    ['leading space', ` ${PIN_LOWER}`],
    ['newline suffix', `${PIN_LOWER}\n`],
    ['embedded hyphen', `${'a'.repeat(20)}-${'b'.repeat(19)}`],
    ['embedded space', `${'a'.repeat(20)} ${'b'.repeat(20)}`],
    ['two concatenated pins', `${PIN_LOWER}${PIN_LOWER}`],
    ['canary pin', canaryPin],
  ];

  for (const [label, value] of badPins) {
    const { run, calls } = createRunner();
    const env = { 'ProgramFiles(x86)': fx.programFiles, PATH: '' };
    if (value !== undefined) env.YAW_SIGNER_THUMBPRINT = value;
    const findings = checkSignatures({ root: fx.root, platform: 'win32', env, run });
    assert.ok(findings.length > 0, `${label}: rejected`);
    assert.match(findings.join('\n'), /thumbprint/i, `${label}: reports thumbprint finding`);
    assert.equal(calls.length, 0, `${label}: zero tool calls`);
    assertNoLeaks(
      findings,
      [fx.base, fx.root, PIN_LOWER, canaryPin, typeof value === 'string' && value.length >= 8 ? value : ''],
      label,
    );
  }
});

test('verification requires an installed x64 SDK tool outside the checkout', async (t) => {
  const { checkSignatures } = await import('../check-signatures.mjs');

  const expectSdkFail = (label, fx, env, extraSecrets = []) => {
    const { run, calls } = createRunner();
    const findings = checkSignatures({ root: fx.root, platform: 'win32', env, run });
    assert.ok(findings.length > 0, `${label}: expected finding`);
    assert.match(findings.join('\n'), /signtool/i, `${label}: reports SignTool finding`);
    assert.ok(
      calls.every((c) => c.command === 'cargo'),
      `${label}: no invocation except possible metadata`,
    );
    assertNoLeaks(findings, [fx.base, fx.root, fx.programFiles, PIN_LOWER, ...extraSecrets], label);
  };

  // Missing ProgramFiles(x86).
  {
    const fx = createFixture(t);
    expectSdkFail('missing ProgramFiles(x86)', fx, { YAW_SIGNER_THUMBPRINT: PIN_LOWER, PATH: '' });
  }

  // Relative ProgramFiles(x86).
  {
    const fx = createFixture(t);
    expectSdkFail(
      'relative ProgramFiles(x86)',
      fx,
      { 'ProgramFiles(x86)': 'relative-sdk-canary', YAW_SIGNER_THUMBPRINT: PIN_LOWER, PATH: '' },
      ['relative-sdk-canary'],
    );
  }

  // No SDK under ProgramFiles(x86), with checkout and PATH decoys.
  {
    const fx = createFixture(t, { sdkVersions: [] });
    writeFileSync(join(fx.root, 'signtool.exe'), BYTE);
    const decoyBin = join(fx.base, 'decoy-path-bin');
    mkdirSync(decoyBin, { recursive: true });
    writeFileSync(join(decoyBin, 'signtool.exe'), BYTE);
    expectSdkFail('checkout and PATH decoys ignored', fx, { ...fx.env, PATH: decoyBin }, ['decoy-path-bin']);
  }

  // Malformed version folder only.
  {
    const fx = createFixture(t, { sdkVersions: [] });
    const badVerDir = join(fx.kitsBin, '11.0.9', 'x64');
    mkdirSync(badVerDir, { recursive: true });
    writeFileSync(join(badVerDir, 'signtool.exe'), BYTE);
    expectSdkFail('malformed version folder only', fx, fx.env);
  }

  // x86-only SDK.
  {
    const fx = createFixture(t, { sdkVersions: [] });
    const x86Dir = join(fx.kitsBin, NEW_SDK, 'x86');
    mkdirSync(x86Dir, { recursive: true });
    writeFileSync(join(x86Dir, 'signtool.exe'), BYTE);
    expectSdkFail('x86-only SDK', fx, fx.env);
  }

  // Empty signtool.exe.
  {
    const fx = createFixture(t, { sdkVersions: [NEW_SDK] });
    writeFileSync(fx.sdkNew, Buffer.alloc(0));
    expectSdkFail('empty signtool executable', fx, fx.env);
  }

  // Directory instead of signtool.exe.
  {
    const fx = createFixture(t, { sdkVersions: [NEW_SDK] });
    rmSync(fx.sdkNew);
    mkdirSync(fx.sdkNew);
    expectSdkFail('directory instead of signtool executable', fx, fx.env);
  }

  // Complete fake SDK inside the checkout.
  {
    const fx = createFixture(t, { sdkVersions: [] });
    const inCheckoutPf = join(fx.root, 'fake-pf');
    const inCheckoutTool = join(inCheckoutPf, 'Windows Kits', '10', 'bin', NEW_SDK, 'x64', 'signtool.exe');
    mkdirSync(join(inCheckoutPf, 'Windows Kits', '10', 'bin', NEW_SDK, 'x64'), { recursive: true });
    writeFileSync(inCheckoutTool, BYTE);
    expectSdkFail(
      'SDK under checkout rejected',
      fx,
      { 'ProgramFiles(x86)': inCheckoutPf, YAW_SIGNER_THUMBPRINT: PIN_LOWER, PATH: '' },
      ['fake-pf'],
    );
  }

  // Deliberately newer nonnumeric folder cannot displace a valid numeric version in the good case.
  {
    const fx = createFixture(t);
    for (const nonNumeric of ['99.0.0.0-beta', '99.0.0.x']) {
      const dir = join(fx.kitsBin, nonNumeric, 'x64');
      mkdirSync(dir, { recursive: true });
      writeFileSync(join(dir, 'signtool.exe'), BYTE);
    }
    const { run, calls } = createRunner();
    const findings = checkSignatures({ root: fx.root, platform: 'win32', env: fx.env, run });
    assert.deepEqual(findings, [], 'valid SDK succeeds despite newer nonnumeric folders');
    const signCalls = calls.filter((c) => c.command !== 'cargo');
    assert.equal(signCalls.length, 4, 'all four files verified');
    for (const call of signCalls) {
      assert.equal(call.command, fx.sdkNew, 'selects valid numeric SDK version over nonnumeric folder');
    }
  }
});

test('verification requires locked stable yaw metadata', async (t) => {
  const { checkSignatures } = await import('../check-signatures.mjs');
  const fx = createFixture(t);
  const canary = 'CANARY_META_ERR_8842';

  const metaWithVersion = (version) =>
    JSON.stringify({
      packages: [
        { name: 'yaw-core', version: '9.9.9' },
        { name: 'yaw', version },
      ],
    });

  const cases = [
    [
      'nonzero exit despite valid stdout',
      () => ({ status: 1, signal: null, stdout: METADATA_JSON, stderr: canary }),
    ],
    [
      'thrown error',
      () => {
        throw new Error(`cargo spawn failed ${canary}`);
      },
    ],
    ['invalid JSON', () => ({ status: 0, signal: null, stdout: '{not-json', stderr: canary })],
    [
      'missing yaw package',
      () => ({
        status: 0,
        signal: null,
        stdout: JSON.stringify({ packages: [{ name: 'yaw-core', version: VERSION }] }),
        stderr: canary,
      }),
    ],
    [
      'malformed version',
      () => ({ status: 0, signal: null, stdout: metaWithVersion('1.2'), stderr: canary }),
    ],
    ['empty version', () => ({ status: 0, signal: null, stdout: metaWithVersion(''), stderr: canary })],
    [
      'leading zero major',
      () => ({ status: 0, signal: null, stdout: metaWithVersion('01.2.3'), stderr: canary }),
    ],
    [
      'leading zero minor',
      () => ({ status: 0, signal: null, stdout: metaWithVersion('1.02.3'), stderr: canary }),
    ],
    [
      'leading zero patch',
      () => ({ status: 0, signal: null, stdout: metaWithVersion('1.2.03'), stderr: canary }),
    ],
    [
      'prerelease suffix',
      () => ({ status: 0, signal: null, stdout: metaWithVersion('1.2.3-rc.1'), stderr: canary }),
    ],
    [
      'build metadata',
      () => ({ status: 0, signal: null, stdout: metaWithVersion('1.2.3+build.1'), stderr: canary }),
    ],
    [
      'path traversal version',
      () => ({ status: 0, signal: null, stdout: metaWithVersion('../1.2.3'), stderr: canary }),
    ],
    [
      'newline version',
      () => ({ status: 0, signal: null, stdout: metaWithVersion('1.2.3\n'), stderr: canary }),
    ],
  ];

  for (const [label, cargo] of cases) {
    const { run, calls } = createRunner({ cargo });
    const findings = checkSignatures({ root: fx.root, platform: 'win32', env: fx.env, run });
    assert.ok(findings.length > 0, `${label}: expected finding`);
    assert.match(findings.join('\n'), /metadata|version/i, `${label}: reports metadata or version finding`);
    assert.ok(
      calls.every((c) => c.command === 'cargo'),
      `${label}: zero signature invocations`,
    );
    assertNoLeaks(findings, [canary, fx.base, fx.root, PIN_LOWER, '1.2.3-rc.1', '1.2.3+build.1'], label);
  }
});

test('verification rejects incomplete or ambiguous release outputs', async (t) => {
  const { checkSignatures } = await import('../check-signatures.mjs');

  const checkRejected = (fx, target, kind, label, extraSecrets = []) => {
    const { run, calls } = createRunner();
    const findings = checkSignatures({ root: fx.root, platform: 'win32', env: fx.env, run });
    assert.ok(findings.length > 0, `${label}: expected finding`);
    expectTargetKindFinding(findings, target, kind, label);
    assert.ok(
      calls.every((c) => c.command === 'cargo'),
      `${label}: zero SignTool calls`,
    );
    assertNoLeaks(findings, [fx.base, fx.root, PIN_LOWER, ...extraSecrets], label);
  };

  // Independently remove, empty, and replace each of the four outputs by a directory.
  const fileSpecs = [
    ['x64', 'app', (fx) => fx.x64App],
    ['x64', 'installer', (fx) => fx.x64Setup],
    ['arm64', 'app', (fx) => fx.arm64App],
    ['arm64', 'installer', (fx) => fx.arm64Setup],
  ];
  for (const [target, kind, getPath] of fileSpecs) {
    {
      const fx = createFixture(t);
      rmSync(getPath(fx));
      checkRejected(fx, target, kind, `missing ${target} ${kind}`);
    }
    {
      const fx = createFixture(t);
      writeFileSync(getPath(fx), Buffer.alloc(0));
      checkRejected(fx, target, kind, `empty ${target} ${kind}`);
    }
    {
      const fx = createFixture(t);
      const p = getPath(fx);
      rmSync(p);
      mkdirSync(p);
      checkRejected(fx, target, kind, `directory as ${target} ${kind}`);
    }
  }

  // Setup filename and ambiguity cases for both targets.
  for (const target of ['x64', 'arm64']) {
    const other = target === 'x64' ? 'arm64' : 'x64';
    const nsisOf = (fx) => (target === 'x64' ? fx.x64Nsis : fx.arm64Nsis);
    const bundleOf = (fx) => (target === 'x64' ? fx.x64Bundle : fx.arm64Bundle);

    const soleBadSetups = [
      ['old version', `YAW_1.2.2_${target}-setup.exe`],
      ['wrong target', `YAW_${VERSION}_${other}-setup.exe`],
      ['wrong product', `OTHER_${VERSION}_${target}-setup.exe`],
      ['wrong product case', `yaw_${VERSION}_${target}-setup.exe`],
      ['wrong suffix case', `YAW_${VERSION}_${target}-SETUP.EXE`],
    ];
    for (const [label, badName] of soleBadSetups) {
      const fx = createFixture(t, { skipSetup: target });
      writeFileSync(join(nsisOf(fx), badName), BYTE);
      checkRejected(fx, target, 'installer', `${target} setup: ${label}`, [badName]);
    }

    // Correct setup plus stale extra.
    {
      const fx = createFixture(t);
      const stale = `YAW_1.2.2_${target}-setup.exe`;
      writeFileSync(join(nsisOf(fx), stale), BYTE);
      checkRejected(fx, target, 'installer', `${target} setup: stale extra`, [stale]);
    }

    // Correct setup plus differently named mixed-case extra ending in -SETUP.EXE.
    {
      const fx = createFixture(t);
      const extra = `Extra_${VERSION}_${target}-SETUP.EXE`;
      writeFileSync(join(nsisOf(fx), extra), BYTE);
      checkRejected(fx, target, 'installer', `${target} setup: mixed-case extra`, [extra]);
    }

    // Missing bundle directory.
    {
      const fx = createFixture(t);
      rmSync(bundleOf(fx), { recursive: true, force: true });
      checkRejected(fx, target, 'installer', `${target} missing bundle directory`);
    }
  }
});

test('verification rejects linked output directories and files', async (t) => {
  const { checkSignatures } = await import('../check-signatures.mjs');
  const dirLinkType = process.platform === 'win32' ? 'junction' : 'dir';

  // Linked bundle directory (junction on Windows, directory symlink elsewhere).
  {
    const fx = createFixture(t);
    const movedBundle = join(fx.base, 'moved-x64-bundle');
    renameSync(fx.x64Bundle, movedBundle);
    symlinkSync(movedBundle, fx.x64Bundle, dirLinkType);
    fx.trackLink(fx.x64Bundle);

    const { run, calls } = createRunner();
    const findings = checkSignatures({ root: fx.root, platform: 'win32', env: fx.env, run });
    assert.ok(findings.length > 0, 'linked bundle directory fails');
    expectTargetKindFinding(findings, 'x64', 'installer', 'linked bundle directory');
    assert.ok(
      calls.every((c) => c.command === 'cargo'),
      'linked bundle directory triggers zero SignTool calls',
    );
    assertNoLeaks(findings, [fx.base, fx.root, movedBundle, 'moved-x64-bundle', PIN_LOWER], 'linked bundle');
  }

  // Linked release directory (junction on Windows, directory symlink elsewhere).
  {
    const fx = createFixture(t);
    const movedRelease = join(fx.base, 'moved-arm64-release');
    renameSync(fx.arm64Dir, movedRelease);
    symlinkSync(movedRelease, fx.arm64Dir, dirLinkType);
    fx.trackLink(fx.arm64Dir);

    const { run, calls } = createRunner();
    const findings = checkSignatures({ root: fx.root, platform: 'win32', env: fx.env, run });
    assert.ok(findings.length > 0, 'linked release directory fails');
    assert.ok(
      findings.some((f) => /\barm64\b/i.test(f) && /\b(?:app|installer)\b/i.test(f)),
      `linked release directory names arm64 app/installer, got:\n${findings.join('\n')}`,
    );
    assert.ok(
      calls.every((c) => c.command === 'cargo'),
      'linked release directory triggers zero SignTool calls',
    );
    assertNoLeaks(
      findings,
      [fx.base, fx.root, movedRelease, 'moved-arm64-release', PIN_LOWER],
      'linked release',
    );
  }

  // On non-Windows, also test file symlinks for a valid app and setup with readable backing content.
  if (process.platform !== 'win32') {
    {
      const fx = createFixture(t);
      const backingApp = join(fx.base, 'backing-app-file');
      writeFileSync(backingApp, BYTE);
      rmSync(fx.x64App);
      symlinkSync(backingApp, fx.x64App, 'file');
      fx.trackLink(fx.x64App);

      const { run, calls } = createRunner();
      const findings = checkSignatures({ root: fx.root, platform: 'win32', env: fx.env, run });
      assert.ok(findings.length > 0, 'symlinked app fails');
      expectTargetKindFinding(findings, 'x64', 'app', 'symlinked app');
      assert.ok(
        calls.every((c) => c.command === 'cargo'),
        'symlinked app triggers zero SignTool calls',
      );
      assertNoLeaks(findings, [fx.base, fx.root, 'backing-app-file', PIN_LOWER], 'symlinked app');
    }

    {
      const fx = createFixture(t);
      const backingSetup = join(fx.base, 'backing-setup-file');
      writeFileSync(backingSetup, BYTE);
      rmSync(fx.arm64Setup);
      symlinkSync(backingSetup, fx.arm64Setup, 'file');
      fx.trackLink(fx.arm64Setup);

      const { run, calls } = createRunner();
      const findings = checkSignatures({ root: fx.root, platform: 'win32', env: fx.env, run });
      assert.ok(findings.length > 0, 'symlinked setup fails');
      expectTargetKindFinding(findings, 'arm64', 'installer', 'symlinked setup');
      assert.ok(
        calls.every((c) => c.command === 'cargo'),
        'symlinked setup triggers zero SignTool calls',
      );
      assertNoLeaks(findings, [fx.base, fx.root, 'backing-setup-file', PIN_LOWER], 'symlinked setup');
    }
  }
});

test('verification fails closed on warnings errors and launch failures without leaks', async (t) => {
  const { checkSignatures } = await import('../check-signatures.mjs');
  const fx = createFixture(t);

  const targets = [
    ['x64', 'app'],
    ['x64', 'installer'],
    ['arm64', 'app'],
    ['arm64', 'installer'],
  ];
  const stdoutCanary = `Successfully verified: CANARY_STDOUT_7711 ${PIN_LOWER} ${fx.x64App}`;
  const stderrCanary = `SignTool Warning: CANARY_STDERR_7722 ${fx.root}`;
  const errCanary = `CANARY_LAUNCH_ERR_7733 ${PIN_LOWER} ${fx.arm64Setup}`;
  const leakList = [
    'CANARY_STDOUT_7711',
    'CANARY_STDERR_7722',
    'CANARY_LAUNCH_ERR_7733',
    'Successfully verified',
    PIN_LOWER,
    fx.base,
    fx.root,
    fx.sdkNew,
  ];

  const singleCases = [
    [
      'status 1',
      0,
      'verify',
      () => ({ status: 1, signal: null, stdout: stdoutCanary, stderr: stderrCanary }),
    ],
    [
      'status 2 warning',
      1,
      'verify',
      () => ({ status: 2, signal: null, stdout: stdoutCanary, stderr: stderrCanary }),
    ],
    [
      'other nonzero status',
      2,
      'verify',
      () => ({ status: 42, signal: null, stdout: stdoutCanary, stderr: stderrCanary }),
    ],
    [
      'null status',
      3,
      'launch',
      () => ({ status: null, signal: null, stdout: stdoutCanary, stderr: stderrCanary }),
    ],
    [
      'string status 0',
      0,
      'launch',
      () => ({ status: '0', signal: null, stdout: stdoutCanary, stderr: stderrCanary }),
    ],
    [
      'terminated by signal',
      1,
      'launch',
      () => ({ status: null, signal: 'SIGTERM', stdout: stdoutCanary, stderr: stderrCanary }),
    ],
    [
      'error object with status 0',
      2,
      'launch',
      () => ({
        status: 0,
        signal: null,
        error: new Error(errCanary),
        stdout: stdoutCanary,
        stderr: stderrCanary,
      }),
    ],
    [
      'timeout error',
      3,
      'launch',
      () => ({
        status: null,
        signal: 'SIGTERM',
        error: Object.assign(new Error(`timeout ${errCanary}`), { code: 'ETIMEDOUT' }),
        stdout: stdoutCanary,
        stderr: stderrCanary,
      }),
    ],
    ['absent result', 0, 'launch', () => undefined],
    [
      'thrown exception',
      1,
      'launch',
      () => {
        throw new Error(`spawn boom ${errCanary}`);
      },
    ],
  ];

  const seenByCategory = {};
  for (const [label, failIdx, category, failBehavior] of singleCases) {
    const [target, kind] = targets[failIdx];
    const otherTarget = target === 'x64' ? 'arm64' : 'x64';
    const otherKind = kind === 'app' ? 'installer' : 'app';
    const { run, calls } = createRunner({
      sign: (idx) => {
        if (idx === failIdx) return failBehavior();
        return { status: 0, signal: null, stdout: 'Verified\n', stderr: '' };
      },
    });
    const findings = checkSignatures({ root: fx.root, platform: 'win32', env: fx.env, run });
    assert.equal(calls.length, 5, `${label}: all four SignTool calls still run`);
    assert.equal(findings.length, 1, `${label}: only the failing output produces a finding`);
    expectTargetKindFinding(findings, target, kind, label);
    assert.doesNotMatch(findings[0], new RegExp(`\\b${otherTarget}\\b`, 'i'), `${label}: no other target`);
    assert.doesNotMatch(findings[0], new RegExp(`\\b${otherKind}\\b`, 'i'), `${label}: no other kind`);
    if (category === 'verify') {
      assert.match(findings[0], /signature|verif/i, `${label}: verification failure category`);
    } else {
      assert.match(
        findings[0],
        /signtool|launch|timeout|run|start|invoke|verif|failed/i,
        `${label}: category`,
      );
    }
    seenByCategory[label] = findings[0];
    assertNoLeaks(findings, leakList, label);
  }

  // Launch failure and verification failure for the same position must be distinguished.
  assert.notEqual(
    seenByCategory['status 2 warning'],
    seenByCategory['thrown exception'],
    'verification failure and launch failure diagnostics are distinct',
  );

  // All four failing with status 1 yields four individual signature failures.
  {
    const { run, calls } = createRunner({
      sign: () => ({ status: 1, signal: null, stdout: stdoutCanary, stderr: stderrCanary }),
    });
    const findings = checkSignatures({ root: fx.root, platform: 'win32', env: fx.env, run });
    assert.equal(calls.length, 5, 'all four fail: all four SignTool calls run');
    assert.equal(findings.length, 4, 'all four fail: four individual findings');
    for (const [target, kind] of targets) {
      expectTargetKindFinding(findings, target, kind, `all four fail (${target} ${kind})`);
      assert.ok(
        findings.some(
          (f) =>
            new RegExp(`\\b${target}\\b`, 'i').test(f) &&
            new RegExp(`\\b${kind}\\b`, 'i').test(f) &&
            /signature|verif/i.test(f),
        ),
        `all four fail (${target} ${kind}): signature failure category`,
      );
    }
    assertNoLeaks(findings, leakList, 'all four fail');
  }

  // Successful controls with empty or localized output pass.
  for (const [label, stdout] of [
    ['empty output', ''],
    ['localized output', 'Überprüfung erfolgreich abgeschlossen.\n'],
  ]) {
    const { run, calls } = createRunner({
      sign: () => ({ status: 0, signal: null, stdout, stderr: '' }),
    });
    const findings = checkSignatures({ root: fx.root, platform: 'win32', env: fx.env, run });
    assert.deepEqual(findings, [], `${label}: passes`);
    assert.equal(calls.length, 5, `${label}: 1 metadata + 4 SignTool calls`);
  }
});
