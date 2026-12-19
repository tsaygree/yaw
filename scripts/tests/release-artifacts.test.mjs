// Tests for release binary scanning, output discovery, cargo remap overlays, and release step wiring.
// All path-like strings are assembled at runtime so this file stays public-safe.
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { ROOT } from '../lib.mjs';

const ARM64_TARGET = 'aarch64-pc-windows-msvc';
const winPath = (drive, ...parts) => `${drive}:${'\\'}${parts.join('\\')}`;
const uncPath = (host, share, ...parts) => `${'\\\\'}${host}${'\\'}${share}${'\\'}${parts.join('\\')}`;

test('release strings cover byte and both wide alignments', async () => {
  const { binaryFindings } = await import('../check-artifacts.mjs');

  const candidates = [
    [`concatprefix${winPath('D', 'BuildTree', 'src', 'main.rs')}`, 'BuildTree', 'concatenated drive path'],
    [uncPath('filesrv', 'share', 'build', 'app.rs'), 'filesrv', 'UNC path'],
    [winPath('C', 'Users', 'alice', 'source', 'app.rs'), 'alice', 'Windows user home'],
    [`${'/home'}/alice/work/yaw`, 'alice', 'Unix user home'],
    [
      winPath('C', 'Users', 'builder', '.cargo', 'registry', 'src', 'index.crates.io-abc', 'jiff-1.1.0'),
      'index.crates.io-abc',
      '.cargo cache path',
    ],
    [
      ['registry', 'src', 'index.crates.io-xyz', 'serde-1.0', 'src', 'lib.rs'].join('/'),
      'index.crates.io-xyz',
      'registry/src remnant',
    ],
    [
      winPath('C', 'work', 'yaw', 'target', 'release', 'build', 'yaw-123', 'out'),
      'yaw-123',
      'absolute build root',
    ],
    [['target', 'release', 'deps', 'yaw.pdb'].join('\\'), 'deps', 'relative qualified PDB'],
  ];

  const pad = Buffer.from([0x00, 0xff, 0x01, 0x7f]);
  for (const [candidate, marker, label] of candidates) {
    const buffers = [
      ['utf8', Buffer.concat([pad, Buffer.from(candidate, 'utf8'), pad])],
      ['utf16le-even', Buffer.concat([Buffer.from([0x00, 0x00]), Buffer.from(candidate, 'utf16le'), pad])],
      [
        'utf16le-odd',
        Buffer.concat([Buffer.from([0x00, 0x00, 0xfe]), Buffer.from(candidate, 'utf16le'), pad]),
      ],
    ];
    for (const [encoding, buf] of buffers) {
      for (const kind of ['app', 'installer']) {
        const out = binaryFindings(kind, buf);
        assert.ok(out.length > 0, `expected ${kind} finding for ${label} (${encoding})`);
        assert.ok(!out.join('\n').includes(marker), `${kind} diagnostic must not echo ${marker}`);
      }
    }
  }

  const cleanText = [
    'https://github.com/yaw-project/yaw-desktop',
    'http://tauri.localhost',
    'http://ipc.localhost',
    '/yaw-src/crates/yaw-core/src/lib.rs',
    '/yaw-deps/jiff-1.1.0/src/lib.rs',
    '/yaw-home/cache',
    'yaw.pdb',
    'x:y',
    '//note',
  ].join('\0');
  const cleanBuf = Buffer.concat([
    Buffer.alloc(64),
    Buffer.from(cleanText, 'utf8'),
    Buffer.alloc(32),
    Buffer.from(cleanText, 'utf16le'),
    Buffer.alloc(64),
  ]);
  for (const kind of ['app', 'installer']) {
    assert.deepEqual(binaryFindings(kind, cleanBuf), [], `clean ${kind} buffer passes`);
  }
});

test('output discovery checks every setup and the selected target', async () => {
  const { checkOutputs } = await import('../check-artifacts.mjs');
  const root = mkdtempSync(join(tmpdir(), 'yaw-outputs-'));
  try {
    // Missing target directories fail.
    assert.ok(checkOutputs(root, 'app').length > 0, 'missing native release folder fails');
    assert.ok(checkOutputs(root, 'installer').length > 0, 'missing native nsis folder fails');
    assert.ok(checkOutputs(root, 'app', ARM64_TARGET).length > 0, 'missing arm64 release folder fails');

    // Unsupported target fails without probing paths.
    assert.ok(checkOutputs(root, 'app', 'i686-pc-windows-msvc').length > 0, 'unsupported target app');
    assert.ok(checkOutputs(root, 'installer', '../../outside').length > 0, 'traversal target installer');

    const nativeRel = join(root, 'target', 'release');
    const nativeNsis = join(nativeRel, 'bundle', 'nsis');
    const armRel = join(root, 'target', ARM64_TARGET, 'release');
    const armNsis = join(armRel, 'bundle', 'nsis');
    mkdirSync(nativeNsis, { recursive: true });
    mkdirSync(armNsis, { recursive: true });

    // Missing expected files.
    assert.ok(checkOutputs(root, 'app').length > 0, 'missing yaw.exe fails');
    assert.ok(checkOutputs(root, 'installer').length > 0, 'missing setup exe fails');

    const clean = Buffer.from('clean binary /yaw-src/main.rs\0yaw.pdb\0', 'utf8');
    const leaky = Buffer.from(`leak ${winPath('D', 'SecretRoot', 'src', 'main.rs')}\0`, 'utf8');

    // Zero-length app and setup fail.
    const nativeApp = join(nativeRel, 'yaw.exe');
    const nativeSetup = join(nativeNsis, 'YAW_0.1.0_x64-setup.exe');
    writeFileSync(nativeApp, Buffer.alloc(0));
    writeFileSync(nativeSetup, Buffer.alloc(0));
    assert.ok(checkOutputs(root, 'app').length > 0, 'empty yaw.exe fails');
    assert.ok(checkOutputs(root, 'installer').length > 0, 'empty setup fails');

    // Directory in place of expected file fails safely.
    rmSync(nativeApp);
    rmSync(nativeSetup);
    mkdirSync(nativeApp);
    mkdirSync(nativeSetup);
    assert.ok(checkOutputs(root, 'app').length > 0, 'directory yaw.exe fails');
    assert.ok(checkOutputs(root, 'installer').length > 0, 'directory setup fails');
    rmSync(nativeApp, { recursive: true });
    rmSync(nativeSetup, { recursive: true });

    // Only unrelated exe in nsis folder fails.
    writeFileSync(join(nativeNsis, 'unrelated.exe'), leaky);
    assert.ok(checkOutputs(root, 'installer').length > 0, 'only unrelated exe fails');

    // Clean outputs for both targets pass; unrelated exe is ignored.
    const armApp = join(armRel, 'yaw.exe');
    const armSetup = join(armNsis, 'YAW_0.1.0_arm64-setup.exe');
    writeFileSync(nativeApp, clean);
    writeFileSync(nativeSetup, clean);
    writeFileSync(armApp, clean);
    writeFileSync(armSetup, clean);
    assert.deepEqual(checkOutputs(root, 'app'), [], 'clean native app');
    assert.deepEqual(checkOutputs(root, 'installer'), [], 'clean native setup ignores unrelated.exe');
    assert.deepEqual(checkOutputs(root, 'app', ARM64_TARGET), [], 'clean arm64 app');
    assert.deepEqual(checkOutputs(root, 'installer', ARM64_TARGET), [], 'clean arm64 setup');

    // Second contaminated matching setup is caught regardless of filename ordering.
    for (const extraName of ['YAW_0.1.0_z-x64-setup.exe', 'YAW_0.1.0_a-x64-setup.exe']) {
      const extraPath = join(nativeNsis, extraName);
      writeFileSync(extraPath, leaky);
      const out = checkOutputs(root, 'installer');
      assert.ok(out.length > 0, `detects contaminated ${extraName}`);
      const joined = out.join('\n');
      assert.ok(!joined.includes(root), 'no absolute root in findings');
      assert.ok(!joined.includes(extraName), 'no setup filename in findings');
      assert.ok(!joined.includes('SecretRoot'), 'no matched leak in findings');
      rmSync(extraPath);
    }

    // Target and kind selection remain independent.
    writeFileSync(armApp, leaky);
    assert.deepEqual(checkOutputs(root, 'app'), [], 'native app stays clean when arm64 app leaks');
    assert.ok(checkOutputs(root, 'app', ARM64_TARGET).length > 0, 'arm64 app catches leak');
    assert.deepEqual(checkOutputs(root, 'installer', ARM64_TARGET), [], 'arm64 installer stays clean');

    writeFileSync(armApp, clean);
    writeFileSync(nativeApp, leaky);
    assert.ok(checkOutputs(root, 'app').length > 0, 'native app catches leak');
    assert.deepEqual(checkOutputs(root, 'app', ARM64_TARGET), [], 'arm64 app stays clean');
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test('release remaps preserve inherited flags and spaces', async () => {
  const { releaseEnv } = await import('../check-artifacts.mjs');
  const win = process.platform === 'win32';
  const home1 = win ? winPath('C', 'Temp Users', 'Synthetic Person') : '/tmp/Synthetic Person';
  const root1 = join(home1, 'My Projects', 'yaw repo');
  const cargo1 = win ? winPath('D', 'Cargo Cache', 'custom home') : '/opt/Cargo Cache/custom home';
  const regSrc1 = join(cargo1, 'registry', 'src');

  const parseRemaps = (encoded) => {
    const parts = encoded.split('\x1f');
    const remaps = [];
    for (let i = 0; i < parts.length; i++) {
      if (parts[i].startsWith('--remap-path-prefix=')) {
        const body = parts[i].slice('--remap-path-prefix='.length);
        const eq = body.lastIndexOf('=');
        assert.ok(eq > 0, `valid remap pair: ${parts[i]}`);
        remaps.push({ index: i, from: body.slice(0, eq), to: body.slice(eq + 1) });
      }
    }
    return { parts, remaps };
  };

  // Earlier CARGO_ENCODED_RUSTFLAGS wins over RUSTFLAGS, without mutating input env.
  const input1 = Object.freeze({
    CARGO_ENCODED_RUSTFLAGS: ['-C', 'opt-level=3'].join('\x1f'),
    RUSTFLAGS: '-C debuginfo=2',
    CARGO_HOME: cargo1,
  });
  const overlay1 = releaseEnv(input1, root1, home1);
  assert.equal(typeof overlay1.CARGO_ENCODED_RUSTFLAGS, 'string');
  const { parts: parts1, remaps: remaps1 } = parseRemaps(overlay1.CARGO_ENCODED_RUSTFLAGS);
  assert.deepEqual(parts1.slice(0, 2), ['-C', 'opt-level=3']);
  assert.ok(!parts1.includes('debuginfo=2'), 'CARGO_ENCODED_RUSTFLAGS takes precedence over RUSTFLAGS');
  for (const r of remaps1) {
    assert.ok(!r.from.startsWith('"') && !r.from.endsWith('"'), 'no shell quoting on remap source');
  }

  const findRemap = (remaps, target) => remaps.find((r) => r.from === target);
  const homeMap1 = findRemap(remaps1, home1);
  const rootMap1 = findRemap(remaps1, root1);
  const regMap1 = findRemap(remaps1, regSrc1);
  assert.ok(homeMap1, 'maps home');
  assert.ok(rootMap1, 'maps root with spaces');
  assert.ok(regMap1, 'maps custom CARGO_HOME registry/src');
  assert.ok(rootMap1.index > homeMap1.index, 'nested root remap comes after parent home');
  const cargoMap1 = findRemap(remaps1, cargo1);
  if (cargoMap1) assert.ok(regMap1.index > cargoMap1.index, 'registry/src comes after CARGO_HOME');
  assert.ok(!regMap1.to.includes('registry/src'), 'registry/src destination drops marker');

  // Native and forward-slash forms are both mapped where they differ (Windows).
  if (root1.includes('\\')) {
    const slashRoot = root1.replaceAll('\\', '/');
    const slashReg = regSrc1.replaceAll('\\', '/');
    assert.ok(findRemap(remaps1, slashRoot), 'maps slash form of root');
    assert.ok(findRemap(remaps1, slashReg), 'maps slash form of registry/src');
  }

  // Raw RUSTFLAGS fallback + default home/.cargo when CARGO_HOME is unset.
  const overlayRaw = releaseEnv({ RUSTFLAGS: '  -C  target-feature=+crt-static  ' }, root1, home1);
  const { parts: rawParts, remaps: rawRemaps } = parseRemaps(overlayRaw.CARGO_ENCODED_RUSTFLAGS);
  assert.deepEqual(rawParts.slice(0, 2), ['-C', 'target-feature=+crt-static']);
  const defaultReg = findRemap(rawRemaps, join(home1, '.cargo', 'registry', 'src'));
  const defaultCargo = findRemap(rawRemaps, join(home1, '.cargo'));
  const defaultHome = findRemap(rawRemaps, home1);
  assert.ok(defaultReg, 'maps default home/.cargo/registry/src');
  assert.ok(defaultReg.index > defaultHome.index, 'default registry/src comes after home');
  if (defaultCargo)
    assert.ok(defaultReg.index > defaultCargo.index, 'default registry/src comes after .cargo');

  // Relative CARGO_HOME resolves relative to root.
  const overlayRel = releaseEnv({ CARGO_HOME: '.cargo-rel' }, root1, home1);
  const { remaps: relRemaps } = parseRemaps(overlayRel.CARGO_ENCODED_RUSTFLAGS);
  const relReg = findRemap(relRemaps, join(root1, '.cargo-rel', 'registry', 'src'));
  const relRoot = findRemap(relRemaps, root1);
  assert.ok(relReg, 'resolves relative CARGO_HOME');
  assert.ok(relReg.index > relRoot.index, 'relative CARGO_HOME registry/src comes after root');

  // Different base paths produce the same stable virtual destination roots.
  const home2 = win ? winPath('E', 'Other Home', 'User Two') : '/var/tmp/User Two';
  const root2 = join(home2, 'checkout');
  const cargo2 = win ? winPath('F', 'Another Cargo') : '/opt/another-cargo';
  const overlay2 = releaseEnv({ CARGO_HOME: cargo2 }, root2, home2);
  const { remaps: remaps2 } = parseRemaps(overlay2.CARGO_ENCODED_RUSTFLAGS);
  assert.equal(findRemap(remaps2, root2)?.to, rootMap1.to, 'stable virtual root for repo');
  assert.equal(
    findRemap(remaps2, join(cargo2, 'registry', 'src'))?.to,
    regMap1.to,
    'stable virtual root for deps',
  );
  assert.equal(findRemap(remaps2, home2)?.to, homeMap1.to, 'stable virtual root for home');
});

test('only release builds receive the overlay', async () => {
  const { ARM64, STEPS } = await import('../check.mjs');

  const appBuild = STEPS['app-build'].run();
  assert.ok(
    appBuild[0]?.env?.CARGO_ENCODED_RUSTFLAGS?.includes('--remap-path-prefix='),
    'missing release remaps',
  );
  assert.equal(appBuild.length, 1);
  assert.equal(appBuild[0].command, 'cargo');
  assert.deepEqual(appBuild[0].args, [
    'build',
    '-p',
    'yaw',
    '--release',
    '--locked',
    '--features',
    'custom-protocol',
  ]);
  assert.ok(
    !appBuild[0].args.some((a) => a.includes('--remap-path-prefix')),
    'no remap flag on logged cargo arguments',
  );

  const armBuild = STEPS['app-build-arm64'].run();
  assert.equal(armBuild.length, 1);
  assert.equal(armBuild[0].command, 'cargo');
  assert.deepEqual(armBuild[0].args, [
    'build',
    '-p',
    'yaw',
    '--release',
    '--locked',
    '--features',
    'custom-protocol',
    '--target',
    ARM64,
  ]);
  assert.ok(
    armBuild[0]?.env?.CARGO_ENCODED_RUSTFLAGS?.includes('--remap-path-prefix='),
    'ARM64 build receives release remaps',
  );
  assert.ok(
    !armBuild[0].args.some((a) => a.includes('--remap-path-prefix')),
    'no remap flag on logged ARM64 cargo arguments',
  );

  for (const stepName of ['rust-lint', 'rust-test', 'core-coverage']) {
    for (const cmd of STEPS[stepName].run()) {
      assert.equal(cmd.env, undefined, `${stepName} must not receive an env overlay`);
    }
  }
});

test('both release routes check inputs and propagate failures', async () => {
  const check = await import('../check.mjs');
  assert.equal(typeof check.executeStep, 'function', 'missing execution hook');

  const classify = (cmd) => {
    if (cmd.command === 'cargo') return 'cargo';
    if (cmd.args?.includes('--rendered')) return 'rendered';
    if (cmd.missing || cmd.args?.includes('bundle')) return 'bundle';
    return 'other';
  };

  const pairs = [
    { build: 'app-build', installer: 'installer', target: undefined },
    { build: 'app-build-arm64', installer: 'installer-arm64', target: check.ARM64 },
  ];

  for (const { build, installer, target } of pairs) {
    // Clean build route: cargo -> check app.
    const buildEvents = [];
    const buildOk = check.executeStep(
      build,
      (cmd) => {
        buildEvents.push(classify(cmd));
        return { ok: true, note: '' };
      },
      (root, kind, t) => {
        buildEvents.push(['check', root, kind, t]);
        return [];
      },
    );
    assert.equal(buildOk.status, 'passed', `${build} passes on clean output`);
    assert.deepEqual(buildEvents, ['cargo', ['check', ROOT, 'app', target]], `${build} sequence`);

    // Clean installer route: check app -> bundle -> rendered -> check installer.
    const instEvents = [];
    const instOk = check.executeStep(
      installer,
      (cmd) => {
        instEvents.push(classify(cmd));
        return { ok: true, note: '' };
      },
      (root, kind, t) => {
        instEvents.push(['check', root, kind, t]);
        return [];
      },
    );
    assert.equal(instOk.status, 'passed', `${installer} passes on clean output`);
    assert.deepEqual(
      instEvents,
      [['check', ROOT, 'app', target], 'bundle', 'rendered', ['check', ROOT, 'installer', target]],
      `${installer} sequence`,
    );

    // Cargo failure stops build before checking output.
    const cargoFailEvents = [];
    const cargoFail = check.executeStep(
      build,
      (cmd) => {
        cargoFailEvents.push(classify(cmd));
        return { ok: false, note: 'cargo failed' };
      },
      () => {
        cargoFailEvents.push('check');
        return [];
      },
    );
    assert.equal(cargoFail.status, 'failed', `${build} fails on cargo error`);
    assert.deepEqual(cargoFailEvents, ['cargo'], `${build} skips app check on cargo failure`);

    // App finding fails build.
    const appFailBuild = check.executeStep(
      build,
      () => ({ ok: true, note: '' }),
      () => ['app: local path'],
    );
    assert.equal(appFailBuild.status, 'failed', `${build} fails on app finding`);

    // Unsafe app input on installer must call neither bundle nor rendered.
    const unsafeInstEvents = [];
    const unsafeInst = check.executeStep(
      installer,
      (cmd) => {
        unsafeInstEvents.push(classify(cmd));
        return { ok: true, note: '' };
      },
      (_root, kind) => {
        unsafeInstEvents.push(`check:${kind}`);
        return kind === 'app' ? ['app: local path'] : [];
      },
    );
    assert.equal(unsafeInst.status, 'failed', `${installer} fails on unsafe app input`);
    assert.deepEqual(unsafeInstEvents, ['check:app'], `${installer} calls neither command on unsafe app`);

    // Bundle failure fails installer and skips setup scan.
    const bundleFailEvents = [];
    const bundleFail = check.executeStep(
      installer,
      (cmd) => {
        const tag = classify(cmd);
        bundleFailEvents.push(tag);
        return tag === 'bundle' ? { ok: false, note: 'bundle failed' } : { ok: true, note: '' };
      },
      (_root, kind) => {
        bundleFailEvents.push(`check:${kind}`);
        return [];
      },
    );
    assert.equal(bundleFail.status, 'failed', `${installer} fails on bundle error`);
    assert.ok(
      !bundleFailEvents.includes('check:installer'),
      `${installer} skips setup check after bundle fail`,
    );

    // Rendered failure fails installer and skips setup scan.
    const renderedFailEvents = [];
    const renderedFail = check.executeStep(
      installer,
      (cmd) => {
        const tag = classify(cmd);
        renderedFailEvents.push(tag);
        return tag === 'rendered' ? { ok: false, note: 'rendered failed' } : { ok: true, note: '' };
      },
      (_root, kind) => {
        renderedFailEvents.push(`check:${kind}`);
        return [];
      },
    );
    assert.equal(renderedFail.status, 'failed', `${installer} fails on rendered error`);
    assert.ok(
      !renderedFailEvents.includes('check:installer'),
      `${installer} skips setup check after rendered fail`,
    );

    // Setup finding fails installer.
    const setupFail = check.executeStep(
      installer,
      () => ({ ok: true, note: '' }),
      (_root, kind) => (kind === 'installer' ? ['installer: local path'] : []),
    );
    assert.equal(setupFail.status, 'failed', `${installer} fails on setup finding`);
  }
});
