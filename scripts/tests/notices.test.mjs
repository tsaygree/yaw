// biome-ignore-all lint/suspicious/noTemplateCurlyInString: NSIS statements use ${...} as plain text.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import {
  existsSync,
  lstatSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve, win32 } from 'node:path';
import { test } from 'node:test';
import { ROOT } from '../lib.mjs';

const ARM64_TARGET = 'aarch64-pc-windows-msvc';
const HEX64 = /^[0-9a-f]{64}$/;
const REQUIRED_FILES = [
  'THIRD-PARTY-NOTICES.txt',
  'ThirdParty/option-ext-0.2.0.crate',
  'ThirdParty/option-ext-LICENSE.txt',
  'ThirdParty/COPYRIGHT-library.html',
];
const EXPECTED_UI_NAMES = ['@tauri-apps/api', 'csstype', 'seroval', 'seroval-plugins', 'solid-js'];

const EVIDENCE = {
  optionArchive: '04744f49eae99ab78e0d5c0b603ab218f515ea8cfe5a456d7629ad883a3b6e7d',
  optionLicense: '66a3107d5ad6a058aab753eaac2047ccb2ed0e39465dd0fe5844da3e300d5172',
  rustCopyrightHtml: '626556344c12679d7cab2c1aa2ce80de01937b62c2c88c62f0650a469be18799',
  sdk: {
    version: '1.0.3800.47',
    sha256: '56c9f26bdd07916a2d1949fb58a5c7e434dfa1173577dca879206050c4e718db',
    license: '0af8f1b807512aae39c2ac1aa4d0cae65cabecb6fd554b8439a5162a0d6eca55',
    notice: '106423785c5b7eba0a8e61d1837f2132e9c828e20ad530f565d981c1df60dd90',
    loaders: {
      x64: '89c6b872783b8f6c3cedbff618adb42082d455c615453ae10cfc753f1e8f25d8',
      arm64: '4a1ca4b518337c508aa0d778b220c6e59558fce21f4fd0d79a6ea944dd9d5208',
    },
  },
  nsis: {
    version: '3.13',
    sha256: 'ba63dffc4410ee89193e1cb5a41989991bd77c61068da17e3156d136b7b0b3d8',
    tree: '585c50cb99816fbf8775053c71ce2f4ee9ee098cc1f1d0749a28379a6a8c8a10',
  },
  plugin: {
    version: '0.6.1',
    sha256: '83aede92017ac290a7f2bd606b01950cab2c0e88093d5f2dc9d2ae83bd94db96',
    tree: '2999aed85dda5b80b751312f3e8eb59c2457d32a6a78fc57cff9f8718919f33c',
  },
  pluginDll: 'fc918620b9b0cf5166bf2d341e961c60a10b27161f668225e6bff41e5371a8b9',
};

const sha256 = (data) => createHash('sha256').update(data).digest('hex');
const sri512 = (text) => `sha512-${createHash('sha512').update(text).digest('base64')}`;
const winDrive = (letter, ...parts) => win32.join(`${letter}:`, ...parts);

function treeDigest(entries) {
  const pairs = [...entries].sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0));
  return sha256(Buffer.from(JSON.stringify(pairs), 'utf8'));
}

function readRawInputs() {
  return {
    cargo: readFileSync(join(ROOT, 'Cargo.lock')),
    npm: readFileSync(join(ROOT, 'ui', 'package-lock.json')),
    toolchain: readFileSync(join(ROOT, 'rust-toolchain.toml')),
  };
}

function writeTree(dir, files) {
  for (const [rel, buf] of files) {
    const file = join(dir, ...rel.split('/'));
    mkdirSync(dirname(file), { recursive: true });
    writeFileSync(file, buf);
  }
}

function renderNoticesFixture({
  arch = 'x64',
  pluginDir,
  textSource,
  archiveSource,
  instSep = '\\',
  eol = '\n',
  bom = false,
  transform = (lines) => lines,
}) {
  const baseLines = [
    'Target x86-unicode',
    'Unicode true',
    'SetCompressor /SOLID "lzma"',
    `!addplugindir "${pluginDir}"`,
    '!include MUI2.nsh',
    `!define ARCH "${arch}"`,
    '!addplugindir "${ADDITIONALPLUGINSPATH}"',
    'Section Install',
    '  SetOutPath $INSTDIR',
    '  File "${MAINBINARYSRCPATH}"',
    `  CreateDirectory "$INSTDIR${instSep}ThirdParty"`,
    `  File /a "/oname=THIRD-PARTY-NOTICES.txt" "${textSource}"`,
    `  File /a "/oname=ThirdParty\\option-ext-0.2.0.crate" "${archiveSource}"`,
    'SectionEnd',
    'Section Uninstall',
    `  Delete "$INSTDIR${instSep}THIRD-PARTY-NOTICES.txt"`,
    `  Delete "$INSTDIR${instSep}ThirdParty\\option-ext-0.2.0.crate"`,
    `  RMDir /REBOOTOK "$INSTDIR${instSep}ThirdParty"`,
    'SectionEnd',
  ];
  const body = transform([...baseLines]).join(eol);
  return bom ? `\uFEFF${body}` : body;
}

function positionalArgs(args) {
  const out = [];
  let afterDashDash = false;
  for (let i = 1; i < args.length; i++) {
    const arg = args[i];
    if (!afterDashDash && arg === '--') {
      afterDashDash = true;
      continue;
    }
    if (!afterDashDash && arg.startsWith('-')) continue;
    out.push(arg);
  }
  return out;
}

function createSetupFixture(parent, { arch, target, version = '0.1.0' }) {
  const root = join(parent, 'checkout');
  const toolDir = join(parent, 'external 7zip');
  mkdirSync(toolDir, { recursive: true });
  const sevenZip = join(toolDir, '7z.exe');
  writeFileSync(sevenZip, Buffer.from('synthetic-7z-exe'));
  writeFileSync(join(toolDir, '7z.dll'), Buffer.from('synthetic-7z-dll'));

  const relBase = target ? join(root, 'target', target, 'release') : join(root, 'target', 'release');
  const nsisDir = join(relBase, 'bundle', 'nsis');
  mkdirSync(nsisDir, { recursive: true });

  const appBytes = Buffer.from(`synthetic-yaw-binary-${arch}-payload`);
  const appPath = join(relBase, 'yaw.exe');
  const setupPath = join(nsisDir, `YAW_${version}_${arch}-setup.exe`);
  writeFileSync(appPath, appBytes);
  writeFileSync(setupPath, Buffer.from(`synthetic-setup-${arch}`));

  const noticeBytes = Buffer.from('YAW Synthetic Third-Party Notices\r\noption-ext instructions\r\n');
  const crateBytes = Buffer.from('synthetic-option-ext-0.2.0.crate-payload');
  const licenseBytes = Buffer.from('Mozilla Public License 2.0 synthetic text\r\n');
  const rustPageBytes = Buffer.from('<!doctype html><title>Rust Library Copyright</title>');
  const tauriPluginBytes = Buffer.from('synthetic-nsis-tauri-utils-0.6.1-dll');
  const systemPluginBytes = Buffer.from('synthetic-nsis-system-dll');
  const uninstallBytes = Buffer.from('synthetic-uninstall-exe');

  const files = {
    'THIRD-PARTY-NOTICES.txt': sha256(noticeBytes),
    'ThirdParty/option-ext-0.2.0.crate': sha256(crateBytes),
    'ThirdParty/option-ext-LICENSE.txt': sha256(licenseBytes),
    'ThirdParty/COPYRIGHT-library.html': sha256(rustPageBytes),
  };
  const plugins = {
    'nsis_tauri_utils.dll': sha256(tauriPluginBytes),
    'System.dll': sha256(systemPluginBytes),
  };

  const makeMembers = () => [
    { path: 'yaw.exe', bytes: appBytes, size: String(appBytes.length) },
    { path: 'THIRD-PARTY-NOTICES.txt', bytes: noticeBytes, size: '' },
    { path: 'ThirdParty\\option-ext-0.2.0.crate', bytes: crateBytes, size: String(crateBytes.length) },
    { path: 'ThirdParty\\option-ext-LICENSE.txt', bytes: licenseBytes, size: '' },
    { path: 'ThirdParty\\COPYRIGHT-library.html', bytes: rustPageBytes, size: String(rustPageBytes.length) },
    { path: '$PLUGINSDIR\\nsis_tauri_utils.dll', bytes: tauriPluginBytes, size: '' },
    { path: '$PLUGINSDIR\\System.dll', bytes: systemPluginBytes, size: String(systemPluginBytes.length) },
    { path: 'uninstall.exe', bytes: uninstallBytes, size: String(uninstallBytes.length) },
  ];

  const makeRunner = (members, override = {}) => {
    const calls = [];
    const run = (exe, args, options) => {
      calls.push({ exe, args: [...args], options: { ...options } });
      if (override.run) return override.run(exe, args, options, members);
      if (args[0] === 'l') {
        if (override.listResult) return override.listResult;
        const text = `${members
          .map((m) => `Path = ${m.path}\r\nSize = ${m.size}\r\nMethod = LZMA:23`)
          .join('\r\n\r\n')}\r\n`;
        return { status: 0, stdout: Buffer.from(text, 'utf8'), stderr: Buffer.alloc(0) };
      }
      if (args[0] === 'x') {
        if (override.extractResult) return override.extractResult;
        const pos = positionalArgs(args);
        const memberName = pos[1];
        const found = members.find((m) => m.path === memberName);
        if (!found) {
          return { status: 2, stdout: Buffer.alloc(0), stderr: Buffer.from('member not found') };
        }
        return { status: 0, stdout: Buffer.from(found.bytes), stderr: Buffer.alloc(0) };
      }
      return { status: 2, stdout: Buffer.alloc(0), stderr: Buffer.from('unexpected command') };
    };
    return { run, calls };
  };

  return {
    root,
    toolDir,
    sevenZip,
    relBase,
    nsisDir,
    appPath,
    setupPath,
    version,
    files,
    plugins,
    makeMembers,
    makeRunner,
  };
}

test('offline review binds the locked Windows and UI inventories', async () => {
  const { readReview, checkReview } = await import('../check-notices.mjs');
  const inputs = readRawInputs();
  const review = readReview();
  checkReview(review, inputs);

  assert.equal(review.schema, 1);
  assert.ok(Array.isArray(review.rust));
  const rustKeys = new Set(review.rust.map((r) => `${r.name}@${r.version}`));
  assert.equal(review.rust.length, 139);
  assert.equal(rustKeys.size, 139);
  assert.equal(
    review.rust.filter((r) => r.selected.includes('Unicode-3.0')).length,
    15,
    'expected 15 Unicode-3.0 Rust entries',
  );

  assert.ok(Array.isArray(review.ui));
  assert.deepEqual(review.ui.map((u) => u.name).sort(), EXPECTED_UI_NAMES);

  const findRust = (name, version) =>
    review.rust.find((r) => r.name === name && (version === undefined || r.version === version));

  const tao = findRust('tao', '0.38.0');
  assert.ok(tao, 'tao 0.38.0 present');
  assert.ok(tao.parts.length >= 2, 'tao 0.38.0 includes multiple parts');

  const dpi = findRust('dpi');
  assert.ok(dpi, 'dpi present');
  assert.ok(dpi.selected.includes('Apache-2.0') && dpi.selected.includes('MIT'), 'dpi selects both grants');
  assert.ok(dpi.parts.length >= 2, 'dpi has multiple parts');

  const brotli = findRust('brotli');
  assert.ok(brotli, 'brotli present');
  assert.ok(
    brotli.selected.includes('BSD-3-Clause') && brotli.selected.includes('MIT'),
    'brotli selects both grants',
  );
  assert.ok(brotli.parts.length >= 2, 'brotli has multiple parts');

  const optionExt = findRust('option-ext', '0.2.0');
  assert.ok(optionExt, 'option-ext 0.2.0 present');
  assert.ok(optionExt.selected.includes('MPL-2.0'), 'option-ext selects MPL-2.0');

  assert.ok(findRust('webview2-com', '0.39.1'), 'webview2-com 0.39.1 present');
  assert.ok(findRust('webview2-com-sys', '0.39.1'), 'webview2-com-sys 0.39.1 present');

  for (const item of [...review.rust, ...review.ui]) {
    assert.equal(typeof item.selected, 'string');
    assert.ok(item.selected.trim().length > 0, `${item.name} has nonempty selection`);
    assert.ok(Array.isArray(item.parts) && item.parts.length > 0, `${item.name} has parts`);
    for (const partId of item.parts) {
      const block = review.blocks?.[partId];
      assert.ok(block, `block ${partId} exists`);
      assert.match(block.sha256, HEX64, `block ${partId} has lowercase hex SHA-256`);
    }
  }

  for (const key of REQUIRED_FILES) {
    assert.match(review.files?.[key] ?? '', HEX64, `required file ${key} has SHA-256`);
  }
  assert.equal(review.files['ThirdParty/option-ext-0.2.0.crate'], EVIDENCE.optionArchive);
  assert.equal(review.files['ThirdParty/option-ext-LICENSE.txt'], EVIDENCE.optionLicense);
  assert.equal(review.files['ThirdParty/COPYRIGHT-library.html'], EVIDENCE.rustCopyrightHtml);

  assert.equal(review.sdk.version, EVIDENCE.sdk.version);
  assert.equal(review.sdk.sha256, EVIDENCE.sdk.sha256);
  assert.equal(review.sdk.license, EVIDENCE.sdk.license);
  assert.equal(review.sdk.notice, EVIDENCE.sdk.notice);
  assert.equal(review.sdk.loaders.x64, EVIDENCE.sdk.loaders.x64);
  assert.equal(review.sdk.loaders.arm64, EVIDENCE.sdk.loaders.arm64);

  assert.equal(review.tools.nsis.version, EVIDENCE.nsis.version);
  assert.equal(review.tools.nsis.sha256, EVIDENCE.nsis.sha256);
  assert.equal(review.tools.nsis.tree, EVIDENCE.nsis.tree);
  assert.equal(review.tools.plugin.version, EVIDENCE.plugin.version);
  assert.equal(review.tools.plugin.sha256, EVIDENCE.plugin.sha256);
  assert.equal(review.tools.plugin.tree, EVIDENCE.plugin.tree);

  assert.equal(review.plugins['nsis_tauri_utils.dll'], EVIDENCE.pluginDll);
});

test('review drift needs explicit approval', async () => {
  const { readReview, checkReview } = await import('../check-notices.mjs');
  const inputs = readRawInputs();
  const review = readReview();
  checkReview(review, inputs);

  for (const key of ['cargo', 'npm', 'toolchain']) {
    assert.throws(
      () => checkReview(review, { ...inputs, [key]: Buffer.concat([inputs[key], Buffer.from('\n')]) }),
      `appending a byte to ${key} must fail`,
    );
  }

  const clone = () => structuredClone(review);
  const rejectMutation = (label, mutate) => {
    const mutated = clone();
    mutate(mutated);
    assert.throws(() => checkReview(mutated, inputs), label);
  };

  rejectMutation('missing Rust row', (r) => {
    r.rust.pop();
  });
  rejectMutation('duplicate Rust row', (r) => {
    r.rust.push(structuredClone(r.rust[0]));
  });
  rejectMutation('unknown license selection', (r) => {
    r.rust[0].selected = 'UNKNOWN-GRANT-9.9';
  });
  rejectMutation('omitted mandatory Tao parts', (r) => {
    const tao = r.rust.find((item) => item.name === 'tao' && item.version === '0.38.0');
    tao.parts = tao.parts.slice(0, 1);
  });
  rejectMutation('missing UI entry', (r) => {
    r.ui.pop();
  });
  rejectMutation('absent referenced block', (r) => {
    const partId = r.rust[0].parts[0];
    delete r.blocks[partId];
  });
  rejectMutation('invalid block digest', (r) => {
    const partId = r.rust[0].parts[0];
    r.blocks[partId].sha256 = 'not-a-valid-sha256';
  });
  rejectMutation('uppercase block digest', (r) => {
    const partId = r.rust[0].parts[0];
    r.blocks[partId].sha256 = r.blocks[partId].sha256.toUpperCase();
  });
  rejectMutation('option-ext archive digest inconsistent with Cargo.lock', (r) => {
    r.files['ThirdParty/option-ext-0.2.0.crate'] = '0'.repeat(64);
  });
  rejectMutation('absent plugin pin', (r) => {
    delete r.plugins['nsis_tauri_utils.dll'];
  });
  for (const key of REQUIRED_FILES) {
    rejectMutation(`absent required output ${key}`, (r) => {
      delete r.files[key];
    });
  }
});

test('actual runtime identities match each reviewed target exactly', async () => {
  const { checkInventory } = await import('../check-notices.mjs');

  const expected = [
    { name: 'alpha', version: '1.0.0', license: 'MIT', selected: 'MIT', parts: ['p-alpha-1'] },
    { name: 'alpha', version: '2.0.0', license: 'Apache-2.0 OR MIT', selected: 'MIT', parts: ['p-alpha-2'] },
    { name: 'beta', version: '0.5.0', license: 'BSD-3-Clause', selected: 'BSD-3-Clause', parts: ['p-beta'] },
  ];
  const actual = [
    { name: 'alpha', version: '1.0.0', license: 'MIT' },
    { name: 'alpha', version: '2.0.0', license: 'Apache-2.0 OR MIT' },
    { name: 'beta', version: '0.5.0', license: 'BSD-3-Clause' },
  ];

  checkInventory(expected, actual);
  checkInventory(expected, [...actual].reverse());

  assert.throws(() => checkInventory(expected, actual.slice(0, 2)), 'omission');
  assert.throws(
    () => checkInventory(expected, [...actual, { name: 'gamma', version: '1.0.0', license: 'MIT' }]),
    'extra',
  );
  assert.throws(() => checkInventory(expected, [...actual, actual[0]]), 'duplicate extra');
  assert.throws(() => checkInventory(expected, [actual[0], actual[0], actual[2]]), 'duplicate same count');
  assert.throws(
    () =>
      checkInventory(expected, [
        { name: 'alpha', version: '0.5.0', license: 'MIT' },
        actual[1],
        { name: 'beta', version: '1.0.0', license: 'BSD-3-Clause' },
      ]),
    'version swap across packages',
  );
  assert.throws(
    () =>
      checkInventory(expected, [
        { name: 'alpha', version: '1.0.0', license: 'Apache-2.0 OR MIT' },
        { name: 'alpha', version: '2.0.0', license: 'MIT' },
        actual[2],
      ]),
    'license swap across versions of same package',
  );
  assert.throws(
    () =>
      checkInventory(expected, [
        actual[0],
        actual[1],
        { name: 'gamma', version: '0.5.0', license: 'BSD-3-Clause' },
      ]),
    'same-count replacement',
  );
  assert.throws(
    () =>
      checkInventory(expected, [actual[0], actual[1], { name: 'beta', version: '0.5.0', license: 'MIT' }]),
    'changed license',
  );
});

test('installed UI packages match lock integrity and version', async () => {
  const { checkUi } = await import('../check-notices.mjs');

  const scopedSri = sri512('synthetic-scoped-pkg-1.2.3');
  const plainSri = sri512('synthetic-plain-pkg-2.0.0');
  const devSri = sri512('synthetic-dev-pkg-9.0.0');

  const makeLock = () => ({
    name: 'synthetic-ui',
    version: '0.1.0',
    lockfileVersion: 3,
    requires: true,
    packages: {
      '': {
        name: 'synthetic-ui',
        version: '0.1.0',
        license: 'MIT',
        dependencies: { '@scope/pkg': '1.2.3', plain: '2.0.0' },
        devDependencies: { 'dev-only': '9.0.0' },
      },
      'node_modules/@scope/pkg': {
        version: '1.2.3',
        integrity: scopedSri,
        license: 'Apache-2.0 OR MIT',
      },
      'node_modules/plain': {
        version: '2.0.0',
        integrity: plainSri,
        license: 'MIT',
      },
      'node_modules/dev-only': {
        version: '9.0.0',
        integrity: devSri,
        dev: true,
        license: 'ISC',
      },
    },
  });

  const expected = [
    {
      name: '@scope/pkg',
      version: '1.2.3',
      license: 'Apache-2.0 OR MIT',
      integrity: scopedSri,
      selected: 'MIT',
      parts: ['p-scoped'],
    },
    {
      name: 'plain',
      version: '2.0.0',
      license: 'MIT',
      integrity: plainSri,
      selected: 'MIT',
      parts: ['p-plain'],
    },
  ];

  const makeInstalled = () => ({
    '@scope/pkg': { name: '@scope/pkg', version: '1.2.3', license: 'Apache-2.0 OR MIT' },
    plain: { name: 'plain', version: '2.0.0', license: 'MIT' },
  });

  const readFrom = (map) => (name) => map[name];

  checkUi(makeLock(), expected, readFrom(makeInstalled()));

  assert.throws(() => {
    const lock = makeLock();
    lock.packages['node_modules/extra'] = {
      version: '1.0.0',
      integrity: sri512('extra'),
      license: 'MIT',
    };
    checkUi(lock, expected, readFrom(makeInstalled()));
  }, 'added runtime package');

  assert.throws(() => {
    const lock = makeLock();
    lock.packages['node_modules/plain'].integrity = sri512('changed-plain');
    checkUi(lock, expected, readFrom(makeInstalled()));
  }, 'integrity change');

  assert.throws(() => {
    const lock = makeLock();
    lock.packages['node_modules/plain'].version = '2.0.1';
    checkUi(lock, expected, readFrom(makeInstalled()));
  }, 'lock version drift');

  assert.throws(() => {
    const lock = makeLock();
    lock.packages['node_modules/plain'].license = 'ISC';
    checkUi(lock, expected, readFrom(makeInstalled()));
  }, 'lock license drift');

  assert.throws(() => {
    const inst = makeInstalled();
    delete inst.plain;
    checkUi(makeLock(), expected, readFrom(inst));
  }, 'missing installed package');

  assert.throws(() => {
    const inst = makeInstalled();
    inst.plain.name = 'different-plain';
    checkUi(makeLock(), expected, readFrom(inst));
  }, 'installed name drift');

  assert.throws(() => {
    const inst = makeInstalled();
    inst.plain.version = '2.0.9';
    checkUi(makeLock(), expected, readFrom(inst));
  }, 'installed version drift');

  assert.throws(() => {
    const inst = makeInstalled();
    inst.plain.license = 'Apache-2.0';
    checkUi(makeLock(), expected, readFrom(inst));
  }, 'installed license drift');
});

test('verbatim notice blocks retain attribution and delimiters', async () => {
  const { selectBlock, formatNotices } = await import('../check-notices.mjs');

  const whole = Buffer.from('\uFEFFSynthetic Copyright © 2026   \r\nSecond line with trailing  \r\n', 'utf8');
  const gotWhole = selectBlock(whole, { sha256: sha256(whole) });
  assert.ok(Buffer.isBuffer(gotWhole));
  assert.deepEqual(gotWhole, whole);

  const w3cStart = '// Synthetic Attribution — Modified from Example Spec\r\n';
  const w3cEnd = '// END OF SYNTHETIC W3C SHORT NOTICE\r\n';
  const w3cBody = `${w3cStart}// Copyright © 2026 Example Org   \r\n// Synthetic W3C short notice text\r\n${w3cEnd}`;
  const w3cFile = Buffer.from(`// outside prefix\r\n${w3cBody}// outside code\r\n`, 'utf8');
  const w3cExpected = Buffer.from(w3cBody, 'utf8');
  assert.deepEqual(
    selectBlock(w3cFile, { sha256: sha256(w3cExpected), start: w3cStart, end: w3cEnd }),
    w3cExpected,
  );

  const tslibStart = '/*! *****************************************************************************\r\n';
  const tslibEnd = '***************************************************************************** */\r\n';
  const tslibBody = `${tslibStart}Copyright (c) Synthetic Corp.\r\nPermission to use, copy, modify.\r\n${tslibEnd}`;
  const tslibFile = Buffer.from(`/* pre */\r\n${tslibBody}export function __extends() {}\r\n`, 'utf8');
  const tslibExpected = Buffer.from(tslibBody, 'utf8');
  assert.deepEqual(
    selectBlock(tslibFile, { sha256: sha256(tslibExpected), start: tslibStart, end: tslibEnd }),
    tslibExpected,
  );

  const viteStart = '# Synthetic Tool core license\n';
  const viteEnd = 'OTHER DEALINGS IN THE SOFTWARE.\n';
  const viteBody = `${viteStart}MIT License — © 2026 Synthetic\n${viteEnd}`;
  const viteFile = Buffer.from(`Intro\n${viteBody}\n# Bundled dependencies\n`, 'utf8');
  const viteExpected = Buffer.from(viteBody, 'utf8');
  assert.deepEqual(
    selectBlock(viteFile, { sha256: sha256(viteExpected), start: viteStart, end: viteEnd }),
    viteExpected,
  );

  assert.throws(
    () =>
      selectBlock(Buffer.from(w3cFile.toString('utf8').replace('Example Org', 'Other Org'), 'utf8'), {
        sha256: sha256(w3cExpected),
        start: w3cStart,
        end: w3cEnd,
      }),
    'changed text',
  );
  assert.throws(
    () =>
      selectBlock(w3cFile, {
        sha256: sha256(w3cExpected),
        start: '// Missing Start\r\n',
        end: w3cEnd,
      }),
    'lost start marker',
  );
  assert.throws(
    () =>
      selectBlock(w3cFile, {
        sha256: sha256(w3cExpected),
        start: w3cStart,
        end: '// Missing End\r\n',
      }),
    'lost end marker',
  );
  assert.throws(
    () =>
      selectBlock(Buffer.from(`${w3cStart}${w3cBody}`, 'utf8'), {
        sha256: sha256(w3cExpected),
        start: w3cStart,
        end: w3cEnd,
      }),
    'duplicate start marker',
  );
  assert.throws(
    () =>
      selectBlock(Buffer.from(`${w3cBody}${w3cEnd}`, 'utf8'), {
        sha256: sha256(w3cExpected),
        start: w3cStart,
        end: w3cEnd,
      }),
    'duplicate end marker',
  );
  assert.throws(
    () =>
      selectBlock(Buffer.from(`${w3cEnd}middle\r\n${w3cStart}`, 'utf8'), {
        sha256: sha256(w3cExpected),
        start: w3cStart,
        end: w3cEnd,
      }),
    'reversed markers',
  );
  assert.throws(
    () =>
      selectBlock(w3cFile.subarray(0, w3cFile.indexOf(w3cEnd) + 5), {
        sha256: sha256(w3cExpected),
        start: w3cStart,
        end: w3cEnd,
      }),
    'truncated block',
  );

  const sharedBuf = Buffer.from('Shared MIT Notice © 2026   \r\nAll rights reserved.\r\n', 'utf8');
  const uniqueBuf = Buffer.from('Distinct BSD-3-Clause Notice\r\nClause one.\r\n', 'utf8');
  const intro = 'YAW Synthetic Notices Header\n';
  const components = [
    {
      name: 'comp-a',
      version: '1.0.0',
      license: 'MIT OR Apache-2.0',
      selected: 'MIT',
      parts: ['shared-mit'],
    },
    {
      name: 'comp-b',
      version: '2.1.0',
      license: 'MIT AND BSD-3-Clause',
      selected: 'MIT AND BSD-3-Clause',
      parts: ['shared-mit', 'distinct-bsd'],
    },
  ];
  const out = formatNotices(components, { 'shared-mit': sharedBuf, 'distinct-bsd': uniqueBuf }, intro);
  assert.ok(Buffer.isBuffer(out));
  assert.ok(out.includes(Buffer.from(intro, 'utf8')));
  assert.ok(out.includes(Buffer.from('comp-a', 'utf8')));
  assert.ok(out.includes(Buffer.from('1.0.0', 'utf8')));
  assert.ok(out.includes(Buffer.from('comp-b', 'utf8')));
  assert.ok(out.includes(Buffer.from('2.1.0', 'utf8')));
  assert.ok(out.includes(Buffer.from('MIT AND BSD-3-Clause', 'utf8')));
  assert.ok(out.includes(sharedBuf), 'shared block preserved byte-for-byte');
  assert.ok(out.includes(uniqueBuf), 'second required block preserved byte-for-byte');

  assert.throws(
    () => formatNotices(components, { 'shared-mit': sharedBuf }, intro),
    'missing requested block',
  );
});

test('option-ext source and recipient instructions stay together', async () => {
  const { checkMpl, sourceInstructions } = await import('../check-notices.mjs');

  const archiveBuf = Buffer.from('synthetic-option-ext-0.2.0-crate-bytes');
  const licenseBuf = Buffer.from('Mozilla Public License Version 2.0 (synthetic)\r\n');
  const archiveHash = sha256(archiveBuf);
  const licenseHash = sha256(licenseBuf);
  const pins = { archive: archiveHash, license: licenseHash };
  const good = { version: '0.2.0', lockHash: archiveHash, archive: archiveBuf, license: licenseBuf };

  checkMpl(good, pins);

  assert.throws(() => checkMpl({ ...good, lockHash: '0'.repeat(64) }, pins), 'changed lock hash');
  assert.throws(() => checkMpl({ ...good, version: '0.2.1' }, pins), 'changed version');
  assert.throws(
    () => checkMpl({ ...good, archive: Buffer.from('tampered-archive') }, pins),
    'changed archive',
  );
  assert.throws(
    () => checkMpl({ ...good, license: Buffer.from('tampered-license') }, pins),
    'changed license',
  );
  assert.throws(() => checkMpl(good, { ...pins, archive: '1'.repeat(64) }), 'mismatched review archive');
  assert.throws(() => checkMpl(good, { ...pins, license: '2'.repeat(64) }), 'mismatched review license');

  const syntheticHash = sha256(Buffer.from('synthetic-option-ext-instructions-digest'));
  const text = sourceInstructions(syntheticHash);
  assert.equal(typeof text, 'string');
  assert.match(text, /ThirdParty[\\/]option-ext-0\.2\.0\.crate/);
  assert.match(text, /ThirdParty[\\/]option-ext-LICENSE\.txt/);
  assert.match(text, /0\.2\.0/);
  assert.match(text, /MPL-2\.0/);
  assert.match(text, /\bMIT\b/);
  assert.match(
    text,
    /(?:no(?:\s+(?:extra|additional))?\s+(?:cost|charge|fee)|free(?:\s+of\s+charge|\s+offline)?)/i,
  );
  assert.match(text, /\btar\b/i);
  assert.match(text, /SHA-256/i);
  assert.ok(text.includes(syntheticHash), 'includes supplied archive digest');
  assert.ok(
    text.includes('https://static.crates.io/crates/option-ext/option-ext-0.2.0.crate'),
    'includes exact crates.io URL',
  );
  assert.match(text, /\bNSIS\b/);
  assert.match(text, /\bLZMA\b/i);
  assert.match(text, /(?:\bCPL\b|Common Public License)/i);
  assert.ok(text.includes('a4ba28e60bd9e7c271cd2bfc1558889ce3355653'), 'includes NSIS source revision');
  assert.ok(text.includes('https://github.com/nsis-dev/nsis/'), 'includes NSIS source route');
});

test('SDK notices and both loader copies match the reviewed package', async () => {
  const { checkSdk } = await import('../check-notices.mjs');

  const archive = Buffer.from('synthetic-sdk-nupkg');
  const license = Buffer.from('synthetic-sdk-license');
  const notice = Buffer.from('synthetic-sdk-notice');
  const x64 = Buffer.from('synthetic-webview2-loader-x64');
  const arm64 = Buffer.from('synthetic-webview2-loader-arm64');
  const pins = {
    version: '1.0.3800.47',
    sha256: sha256(archive),
    license: sha256(license),
    notice: sha256(notice),
    loaders: { x64: sha256(x64), arm64: sha256(arm64) },
  };
  const makeActual = () => ({
    version: '1.0.3800.47',
    archive: Buffer.from(archive),
    license: Buffer.from(license),
    notice: Buffer.from(notice),
    loaders: { x64: Buffer.from(x64), arm64: Buffer.from(arm64) },
    crate: { x64: Buffer.from(x64), arm64: Buffer.from(arm64) },
    output: { x64: Buffer.from(x64), arm64: Buffer.from(arm64) },
  });

  checkSdk(makeActual(), pins);

  const reject = (label, mutate) => {
    const a = makeActual();
    mutate(a);
    assert.throws(() => checkSdk(a, pins), label);
  };

  reject('wrong version', (a) => {
    a.version = '1.0.9999.0';
  });
  reject('wrong archive', (a) => {
    a.archive = Buffer.from('wrong-nupkg');
  });
  reject('missing license', (a) => {
    a.license = undefined;
  });
  reject('changed license', (a) => {
    a.license = Buffer.from('changed-license');
  });
  reject('missing notice', (a) => {
    a.notice = undefined;
  });
  reject('changed notice', (a) => {
    a.notice = Buffer.from('changed-notice');
  });
  for (const pair of ['loaders', 'crate', 'output']) {
    reject(`swapped ${pair}`, (a) => {
      a[pair] = { x64: Buffer.from(arm64), arm64: Buffer.from(x64) };
    });
    reject(`missing ${pair}.x64`, (a) => {
      delete a[pair].x64;
    });
    reject(`missing ${pair}.arm64`, (a) => {
      delete a[pair].arm64;
    });
  }
  reject('drift in crate x64', (a) => {
    a.crate.x64 = Buffer.from('drifted-crate-x64');
  });
  reject('drift in crate arm64', (a) => {
    a.crate.arm64 = Buffer.from('drifted-crate-arm64');
  });
  reject('drift in output x64', (a) => {
    a.output.x64 = Buffer.from('drifted-output-x64');
  });
  reject('drift in output arm64', (a) => {
    a.output.arm64 = Buffer.from('drifted-output-arm64');
  });
});

test('tool provisioning verifies cold extraction and warm reuse', async () => {
  const { ensureTool, checkTree } = await import('../check-notices.mjs');

  const parent = mkdtempSync(join(tmpdir(), 'yaw notices cold warm '));
  try {
    const treeFiles = [
      ['z/last.txt', Buffer.from('last-content')],
      ['b/nested/inner.bin', Buffer.from([1, 2, 3, 4])],
      ['A/first.txt', Buffer.from('first-content')],
    ];
    const expectedTree = treeDigest(treeFiles.map(([p, b]) => [p, sha256(b)]));
    const archiveBytes = Buffer.from('synthetic-tool-archive-zip');
    const archiveHash = sha256(archiveBytes);
    const dir = 'target/.tauri/NSIS-3.13';

    const root = join(parent, 'good root');
    mkdirSync(root, { recursive: true });
    const events = [];
    await ensureTool({
      root,
      dir,
      sha256: archiveHash,
      tree: expectedTree,
      download: async () => {
        events.push('download');
        return archiveBytes;
      },
      unpack: (archivePath, freshDir) => {
        events.push('unpack');
        const st = lstatSync(archivePath);
        assert.ok(st.isFile() && !st.isSymbolicLink(), 'archivePath is a regular file');
        assert.deepEqual(readFileSync(archivePath), archiveBytes);
        writeTree(freshDir, treeFiles);
      },
    });
    assert.deepEqual(events, ['download', 'unpack']);
    const dest = join(root, ...dir.split('/'));
    assert.ok(existsSync(dest), 'tool tree published at root/dir');
    checkTree(dest, expectedTree);

    await ensureTool({
      root,
      dir,
      sha256: archiveHash,
      tree: expectedTree,
      download: () => {
        throw new Error('download must not run on warm reuse');
      },
      unpack: () => {
        throw new Error('unpack must not run on warm reuse');
      },
    });

    // Bad ZIP digest must reject before unpack and publish nothing.
    const badRoot = join(parent, 'bad zip');
    mkdirSync(badRoot, { recursive: true });
    let unpackedBad = false;
    await assert.rejects(() =>
      ensureTool({
        root: badRoot,
        dir,
        sha256: archiveHash,
        tree: expectedTree,
        download: async () => Buffer.from('corrupt-zip-bytes'),
        unpack: () => {
          unpackedBad = true;
        },
      }),
    );
    assert.equal(unpackedBad, false);
    assert.equal(existsSync(join(badRoot, ...dir.split('/'))), false);

    // Successful unpack missing a file must reject and publish nothing.
    const missingRoot = join(parent, 'missing file');
    mkdirSync(missingRoot, { recursive: true });
    await assert.rejects(() =>
      ensureTool({
        root: missingRoot,
        dir,
        sha256: archiveHash,
        tree: expectedTree,
        download: async () => archiveBytes,
        unpack: (_archivePath, freshDir) => {
          writeTree(freshDir, treeFiles.slice(1));
        },
      }),
    );
    assert.equal(existsSync(join(missingRoot, ...dir.split('/'))), false);

    // Failed unpack must reject and publish nothing.
    const failRoot = join(parent, 'failed unpack');
    mkdirSync(failRoot, { recursive: true });
    await assert.rejects(() =>
      ensureTool({
        root: failRoot,
        dir,
        sha256: archiveHash,
        tree: expectedTree,
        download: async () => archiveBytes,
        unpack: (_archivePath, freshDir) => {
          writeTree(freshDir, treeFiles.slice(0, 1));
          throw new Error('synthetic unpack failure');
        },
      }),
    );
    assert.equal(existsSync(join(failRoot, ...dir.split('/'))), false);
  } finally {
    rmSync(parent, { recursive: true, force: true });
  }
});

test('tampered or redirected tool trees stop packaging', async () => {
  const { ensureTool, checkTree } = await import('../check-notices.mjs');

  const parent = mkdtempSync(join(tmpdir(), 'yaw notices tamper '));
  try {
    const baseFiles = [
      ['makensis.exe', Buffer.from('launcher-v1')],
      ['Bin/makensis.exe', Buffer.from('compiler-v1')],
      ['Stubs/lzma_solid-x86-unicode', Buffer.from('stub-v1')],
      ['Plugins/x86-unicode/System.dll', Buffer.from('builtin-system-v1')],
      ['Plugins/x86-unicode/nsis_tauri_utils.dll', Buffer.from('plugin-v0.6.1')],
    ];
    const expectedTree = treeDigest(baseFiles.map(([p, b]) => [p, sha256(b)]));
    const archiveBytes = Buffer.from('synthetic-nsis-archive');
    const archiveHash = sha256(archiveBytes);
    const dir = 'tools/nsis';

    const controlRoot = join(parent, 'control');
    const controlDest = join(controlRoot, ...dir.split('/'));
    writeTree(controlDest, baseFiles);
    checkTree(controlDest, expectedTree);
    await ensureTool({
      root: controlRoot,
      dir,
      sha256: archiveHash,
      tree: expectedTree,
      download: () => {
        throw new Error('should not download');
      },
      unpack: () => {
        throw new Error('should not unpack');
      },
    });

    const mutations = [
      ['modified launcher', (dest) => writeFileSync(join(dest, 'makensis.exe'), Buffer.from('tampered'))],
      [
        'modified compiler',
        (dest) => writeFileSync(join(dest, 'Bin', 'makensis.exe'), Buffer.from('tampered')),
      ],
      [
        'modified stub',
        (dest) => writeFileSync(join(dest, 'Stubs', 'lzma_solid-x86-unicode'), Buffer.from('tampered')),
      ],
      [
        'modified built-in',
        (dest) => writeFileSync(join(dest, 'Plugins', 'x86-unicode', 'System.dll'), Buffer.from('tampered')),
      ],
      [
        'stale additional plugin',
        (dest) =>
          writeFileSync(
            join(dest, 'Plugins', 'x86-unicode', 'nsis_tauri_utils.dll'),
            Buffer.from('stale-v0.5'),
          ),
      ],
      [
        'extra file',
        (dest) => writeFileSync(join(dest, 'Plugins', 'x86-unicode', 'extra.dll'), Buffer.from('extra')),
      ],
      ['missing file', (dest) => rmSync(join(dest, 'Stubs', 'lzma_solid-x86-unicode'))],
    ];

    for (let i = 0; i < mutations.length; i++) {
      const [label, mutate] = mutations[i];
      const mutRoot = join(parent, `mut-${i}`);
      const mutDest = join(mutRoot, ...dir.split('/'));
      writeTree(mutDest, baseFiles);
      mutate(mutDest);
      assert.throws(() => checkTree(mutDest, expectedTree), `checkTree rejects ${label}`);
      let called = false;
      await assert.rejects(
        () =>
          ensureTool({
            root: mutRoot,
            dir,
            sha256: archiveHash,
            tree: expectedTree,
            download: () => {
              called = true;
              return archiveBytes;
            },
            unpack: () => {
              called = true;
            },
          }),
        `warm ensureTool rejects ${label}`,
      );
      assert.equal(called, false, `no warm fallback or repair for ${label}`);
    }

    // Traversal and absolute destination rejected before download.
    const unsafeRoot = join(parent, 'unsafe');
    mkdirSync(unsafeRoot, { recursive: true });
    for (const badDir of ['../escape', 'tools/../../escape', join(unsafeRoot, 'abs-dest'), '/abs/path']) {
      let called = false;
      await assert.rejects(
        () =>
          ensureTool({
            root: unsafeRoot,
            dir: badDir,
            sha256: archiveHash,
            tree: expectedTree,
            download: () => {
              called = true;
              return archiveBytes;
            },
            unpack: () => {
              called = true;
            },
          }),
        `rejects unsafe destination ${badDir}`,
      );
      assert.equal(called, false, `does not download for unsafe destination ${badDir}`);
    }

    // Linked parent and linked subtree rejected without writing through either.
    const linkType = process.platform === 'win32' ? 'junction' : 'dir';
    const outside = join(parent, 'outside sibling');
    mkdirSync(outside, { recursive: true });
    const sentinel = join(outside, 'sentinel.txt');
    const sentinelBody = 'outside-sentinel-intact';
    writeFileSync(sentinel, sentinelBody);

    const linkedParentRoot = join(parent, 'linked-parent');
    mkdirSync(linkedParentRoot, { recursive: true });
    symlinkSync(outside, join(linkedParentRoot, 'tools'), linkType);
    await assert.rejects(
      () =>
        ensureTool({
          root: linkedParentRoot,
          dir: 'tools/nsis',
          sha256: archiveHash,
          tree: expectedTree,
          download: async () => archiveBytes,
          unpack: (_archivePath, freshDir) => writeTree(freshDir, baseFiles),
        }),
      'rejects linked parent',
    );
    assert.equal(existsSync(join(outside, 'nsis')), false, 'did not write through linked parent');
    assert.equal(readFileSync(sentinel, 'utf8'), sentinelBody);

    const outsideSub = join(parent, 'outside-subtree');
    writeTree(outsideSub, [
      ['System.dll', Buffer.from('builtin-system-v1')],
      ['nsis_tauri_utils.dll', Buffer.from('plugin-v0.6.1')],
    ]);
    const linkedSubRoot = join(parent, 'linked-subtree');
    const linkedSubDest = join(linkedSubRoot, ...dir.split('/'));
    writeTree(linkedSubDest, baseFiles.slice(0, 3));
    mkdirSync(join(linkedSubDest, 'Plugins'), { recursive: true });
    symlinkSync(outsideSub, join(linkedSubDest, 'Plugins', 'x86-unicode'), linkType);
    assert.throws(() => checkTree(linkedSubDest, expectedTree), 'checkTree rejects linked subtree');
    let calledSub = false;
    await assert.rejects(
      () =>
        ensureTool({
          root: linkedSubRoot,
          dir,
          sha256: archiveHash,
          tree: expectedTree,
          download: () => {
            calledSub = true;
            return archiveBytes;
          },
          unpack: () => {
            calledSub = true;
          },
        }),
      'ensureTool rejects linked subtree',
    );
    assert.equal(calledSub, false);
    assert.equal(readFileSync(sentinel, 'utf8'), sentinelBody);
  } finally {
    rmSync(parent, { recursive: true, force: true });
  }
});

test('both bundles isolate verified NSIS tools from inherited settings', async () => {
  const { bundleConfig } = await import('../check-notices.mjs');
  const { STEPS, commandEnv } = await import('../check.mjs');

  const nsisRoot = join(ROOT, 'target', '.tauri', 'NSIS-3.13');
  const forcedKeys = ['NSIS_PATH', 'NSISDIR', 'NSISCONFDIR', 'APPDATA'];
  const forcedLower = new Set(forcedKeys.map((k) => k.toLowerCase()));

  const base = Object.freeze({
    NSIS_PATH: 'inherited-upper-nsis-path',
    Nsis_Path: 'inherited-mixed-nsis-path',
    NSISDIR: 'inherited-upper-nsisdir',
    nsisDir: 'inherited-mixed-nsisdir',
    NSISCONFDIR: 'inherited-upper-nsisconfdir',
    NsisConfDir: 'inherited-mixed-nsisconfdir',
    APPDATA: 'inherited-upper-appdata',
    AppData: 'inherited-mixed-appdata',
    UNRELATED_KEEP: 'preserved-value',
  });
  const baseSnapshot = { ...base };

  for (const [stepName, slot] of [
    ['installer', 'native'],
    ['installer-arm64', 'arm64'],
  ]) {
    const commands = STEPS[stepName].run();
    const [prepare, bundle, rendered, verify] = commands;
    const expectedOverlay = {
      NSIS_PATH: nsisRoot,
      NSISDIR: nsisRoot,
      NSISCONFDIR: nsisRoot,
      APPDATA: join(ROOT, 'target', 'notices', slot, 'appdata'),
    };
    assert.deepEqual(bundle.env, expectedOverlay, `${stepName} bundle env overlay`);

    const merged = commandEnv(base, bundle.env);
    assert.deepEqual(base, baseSnapshot, 'base env left untouched');
    assert.equal(merged.UNRELATED_KEEP, 'preserved-value');
    for (const key of forcedKeys) {
      const spellings = Object.keys(merged).filter((k) => k.toLowerCase() === key.toLowerCase());
      assert.deepEqual(spellings, [key], `${stepName} keeps only canonical ${key}`);
      assert.equal(merged[key], expectedOverlay[key], `${stepName} forces ${key}`);
    }

    for (const other of [prepare, rendered, verify]) {
      if (other.env) {
        for (const key of Object.keys(other.env)) {
          assert.ok(
            !forcedLower.has(key.toLowerCase()),
            `${stepName} non-bundle command must not set ${key}`,
          );
        }
      }
    }
  }

  for (const buildStep of ['app-build', 'app-build-arm64']) {
    for (const cmd of STEPS[buildStep].run()) {
      for (const key of Object.keys(cmd.env ?? {})) {
        assert.ok(!forcedLower.has(key.toLowerCase()), `${buildStep} must not set ${key}`);
      }
    }
  }

  const stage = join(ROOT, 'target', 'notices', 'native');
  const cfg = bundleConfig(stage, REQUIRED_FILES);
  assert.deepEqual(Object.keys(cfg), ['bundle']);
  assert.deepEqual(Object.keys(cfg.bundle).sort(), ['resources', 'useLocalToolsDir']);
  assert.equal(cfg.bundle.useLocalToolsDir, true);

  const entries = Object.entries(cfg.bundle.resources);
  assert.equal(entries.length, REQUIRED_FILES.length);
  assert.deepEqual(entries.map(([, dest]) => dest).sort(), [...REQUIRED_FILES].sort());
  const srcTauri = join(ROOT, 'src-tauri');
  for (const [source, dest] of entries) {
    assert.doesNotMatch(source, /[*?[\]]/, 'no glob in resource source');
    assert.equal(
      resolve(srcTauri, source),
      resolve(join(stage, 'files', ...dest.split('/'))),
      `source resolves from src-tauri to staged file for ${dest}`,
    );
  }

  const invalidDestinationSets = [
    ['../escape.txt'],
    ['ThirdParty/../escape.txt'],
    [winDrive('C', 'Synthetic', 'notice.txt')],
    ['/abs/notice.txt'],
    ['ThirdParty/*.txt'],
    ['ThirdParty/option-ext-LICENSE?.txt'],
    ['ThirdParty\\option-ext-LICENSE.txt'],
    ['yaw.exe'],
    ['Other/unrelated.txt'],
    ['THIRD-PARTY-NOTICES.txt', 'THIRD-PARTY-NOTICES.txt'],
    ['THIRD-PARTY-NOTICES.txt', 'third-party-notices.txt'],
    ['ThirdParty/option-ext-LICENSE.txt', 'ThirdParty/option-ext-license.txt'],
  ];
  for (const bad of invalidDestinationSets) {
    assert.throws(() => bundleConfig(stage, bad), `rejects invalid destinations ${JSON.stringify(bad)}`);
  }
});

test('rendered resources install and uninstall in the selected folder', async () => {
  const { checkRenderedNotices } = await import('../check-notices.mjs');

  const pluginDir = winDrive(
    'C',
    'Synthetic',
    'yaw',
    'target',
    '.tauri',
    'NSIS-plugins',
    'nsis_tauri_utils-0.6.1',
    'Plugins',
    'x86-unicode',
  );
  const textSource = winDrive(
    'C',
    'Synthetic',
    'yaw',
    'target',
    'notices',
    'native',
    'files',
    'THIRD-PARTY-NOTICES.txt',
  );
  const archiveSource = winDrive(
    'C',
    'Synthetic',
    'yaw',
    'target',
    'notices',
    'native',
    'files',
    'ThirdParty',
    'option-ext-0.2.0.crate',
  );
  const files = {
    'THIRD-PARTY-NOTICES.txt': textSource,
    'ThirdParty/option-ext-0.2.0.crate': archiveSource,
  };

  for (const arch of ['x64', 'arm64']) {
    const opts = { arch, pluginDir, files };
    checkRenderedNotices(renderNoticesFixture({ arch, pluginDir, textSource, archiveSource }), opts);
    checkRenderedNotices(
      renderNoticesFixture({ arch, pluginDir, textSource, archiveSource, bom: true, eol: '\r\n' }),
      opts,
    );
    checkRenderedNotices(
      renderNoticesFixture({ arch, pluginDir, textSource, archiveSource, instSep: '\\\\', eol: '\r\n' }),
      opts,
    );
  }

  const opts = { arch: 'x64', pluginDir, files };
  const rejectTransform = (label, transform) => {
    const script = renderNoticesFixture({ arch: 'x64', pluginDir, textSource, archiveSource, transform });
    assert.throws(() => checkRenderedNotices(script, opts), label);
  };

  rejectTransform('wrong SetOutPath', (lines) =>
    lines.map((l) => (l.includes('SetOutPath $INSTDIR') ? '  SetOutPath $LOCALAPPDATA' : l)),
  );
  rejectTransform('missing SetOutPath', (lines) => lines.filter((l) => !l.includes('SetOutPath')));
  rejectTransform('wrong source path', (lines) =>
    lines.map((l) =>
      l.includes(textSource) ? l.replace(textSource, winDrive('C', 'Synthetic', 'other.txt')) : l,
    ),
  );
  rejectTransform('wrong destination', (lines) =>
    lines.map((l) =>
      l.includes('/oname=THIRD-PARTY-NOTICES.txt')
        ? l.replace('/oname=THIRD-PARTY-NOTICES.txt', '/oname=OTHER-NOTICES.txt')
        : l,
    ),
  );
  rejectTransform('missing file', (lines) =>
    lines.filter((l) => !l.includes('/oname=ThirdParty\\option-ext-0.2.0.crate')),
  );
  rejectTransform('duplicate file', (lines) =>
    lines.flatMap((l) => (l.includes('/oname=THIRD-PARTY-NOTICES.txt') ? [l, l] : [l])),
  );
  rejectTransform('missing CreateDirectory', (lines) => lines.filter((l) => !l.includes('CreateDirectory')));
  rejectTransform('redirected CreateDirectory', (lines) =>
    lines.map((l) => (l.includes('CreateDirectory') ? '  CreateDirectory "$TEMP\\ThirdParty"' : l)),
  );
  rejectTransform('missing Delete', (lines) =>
    lines.filter((l) => !l.includes('Delete "$INSTDIR\\THIRD-PARTY-NOTICES.txt"')),
  );
  rejectTransform('commented Delete', (lines) =>
    lines.map((l) => (l.includes('Delete "$INSTDIR\\THIRD-PARTY-NOTICES.txt"') ? `  ; ${l.trim()}` : l)),
  );
  rejectTransform('wrong-section Delete', (lines) => {
    const delLine = lines.find((l) => l.includes('Delete "$INSTDIR\\THIRD-PARTY-NOTICES.txt"'));
    const without = lines.filter((l) => l !== delLine);
    const installEnd = without.indexOf('SectionEnd');
    without.splice(installEnd, 0, delLine);
    return without;
  });
  rejectTransform('redirected Delete', (lines) =>
    lines.map((l) =>
      l.includes('Delete "$INSTDIR\\THIRD-PARTY-NOTICES.txt"')
        ? '  Delete "$LOCALAPPDATA\\THIRD-PARTY-NOTICES.txt"'
        : l,
    ),
  );
  rejectTransform('missing RMDir', (lines) => lines.filter((l) => !l.includes('RMDir')));
  rejectTransform('recursive RMDir', (lines) =>
    lines.map((l) => (l.includes('RMDir') ? '  RMDir /r "$INSTDIR\\ThirdParty"' : l)),
  );
});

test('installer target and concrete plugin path are independent of app architecture', async () => {
  const { checkRenderedNotices } = await import('../check-notices.mjs');

  const pluginDir = winDrive(
    'C',
    'Synthetic',
    'yaw',
    'target',
    '.tauri',
    'NSIS-plugins',
    'nsis_tauri_utils-0.6.1',
    'Plugins',
    'x86-unicode',
  );
  const textSource = winDrive(
    'C',
    'Synthetic',
    'yaw',
    'target',
    'notices',
    'arm64',
    'files',
    'THIRD-PARTY-NOTICES.txt',
  );
  const archiveSource = winDrive(
    'C',
    'Synthetic',
    'yaw',
    'target',
    'notices',
    'arm64',
    'files',
    'ThirdParty',
    'option-ext-0.2.0.crate',
  );
  const files = {
    'THIRD-PARTY-NOTICES.txt': textSource,
    'ThirdParty/option-ext-0.2.0.crate': archiveSource,
  };

  for (const arch of ['x64', 'arm64']) {
    checkRenderedNotices(renderNoticesFixture({ arch, pluginDir, textSource, archiveSource }), {
      arch,
      pluginDir,
      files,
    });
  }

  assert.throws(
    () =>
      checkRenderedNotices(renderNoticesFixture({ arch: 'arm64', pluginDir, textSource, archiveSource }), {
        arch: 'x64',
        pluginDir,
        files,
      }),
    'swapped ARCH (arm64 script for x64)',
  );
  assert.throws(
    () =>
      checkRenderedNotices(renderNoticesFixture({ arch: 'x64', pluginDir, textSource, archiveSource }), {
        arch: 'arm64',
        pluginDir,
        files,
      }),
    'swapped ARCH (x64 script for arm64)',
  );

  const opts = { arch: 'arm64', pluginDir, files };
  const reject = (label, transform) => {
    const script = renderNoticesFixture({ arch: 'arm64', pluginDir, textSource, archiveSource, transform });
    assert.throws(() => checkRenderedNotices(script, opts), label);
  };

  reject('Target amd64-unicode', (lines) =>
    lines.map((l) => (l === 'Target x86-unicode' ? 'Target amd64-unicode' : l)),
  );
  reject('Unicode false', (lines) => lines.map((l) => (l === 'Unicode true' ? 'Unicode false' : l)));
  reject('non-solid lzma compression', (lines) =>
    lines.map((l) => (l === 'SetCompressor /SOLID "lzma"' ? 'SetCompressor "lzma"' : l)),
  );
  reject('other compression algorithm', (lines) =>
    lines.map((l) => (l === 'SetCompressor /SOLID "lzma"' ? 'SetCompressor /SOLID "zlib"' : l)),
  );
  reject('only compatibility addplugindir line', (lines) =>
    lines.filter((l) => l !== `!addplugindir "${pluginDir}"`),
  );
  reject('legacy unversioned plugin directory', (lines) => {
    const legacy = winDrive('C', 'Synthetic', 'yaw', 'target', '.tauri', 'NSIS', 'Plugins', 'x86-unicode');
    return lines.map((l) => (l === `!addplugindir "${pluginDir}"` ? `!addplugindir "${legacy}"` : l));
  });
  reject('plausible different concrete directory', (lines) => {
    const other = winDrive(
      'C',
      'Synthetic',
      'yaw',
      'target',
      '.tauri',
      'NSIS-plugins',
      'nsis_tauri_utils-0.6.0',
      'Plugins',
      'x86-unicode',
    );
    return lines.map((l) => (l === `!addplugindir "${pluginDir}"` ? `!addplugindir "${other}"` : l));
  });
  reject('concrete directive only after include', (lines) => {
    const directive = `!addplugindir "${pluginDir}"`;
    const without = lines.filter((l) => l !== directive);
    const inc = without.indexOf('!include MUI2.nsh');
    without.splice(inc + 1, 0, directive);
    return without;
  });
  reject('extra concrete directive', (lines) => {
    const extra = winDrive('C', 'Synthetic', 'extra-plugins');
    const idx = lines.indexOf(`!addplugindir "${pluginDir}"`);
    lines.splice(idx + 1, 0, `!addplugindir "${extra}"`);
    return lines;
  });
  reject('duplicated concrete directive', (lines) => {
    const directive = `!addplugindir "${pluginDir}"`;
    const idx = lines.indexOf(directive);
    lines.splice(idx + 1, 0, directive);
    return lines;
  });
  reject('redirected ADDITIONALPLUGINSPATH definition', (lines) => {
    const redirect = winDrive('C', 'Synthetic', 'hijacked-plugins');
    const idx = lines.indexOf('!addplugindir "${ADDITIONALPLUGINSPATH}"');
    lines.splice(idx, 0, `!define ADDITIONALPLUGINSPATH "${redirect}"`);
    return lines;
  });
});

test('both setup payloads require exact paths, app, notices and plugin bytes', async () => {
  const { inspectSetup } = await import('../check-notices.mjs');

  const parent = mkdtempSync(join(tmpdir(), 'yaw notices payload '));
  try {
    const routes = [
      { arch: 'x64', target: undefined },
      { arch: 'arm64', target: ARM64_TARGET },
    ];

    for (const { arch, target } of routes) {
      const routeParent = join(parent, `route ${arch}`);
      mkdirSync(routeParent, { recursive: true });
      const fx = createSetupFixture(routeParent, { arch, target });

      const goodRunner = fx.makeRunner(fx.makeMembers());
      inspectSetup({
        root: fx.root,
        arch,
        target,
        version: fx.version,
        sevenZip: fx.sevenZip,
        files: fx.files,
        plugins: fx.plugins,
        run: goodRunner.run,
      });

      assert.ok(goodRunner.calls.length >= 2, `${arch}: lists and extracts members`);
      let sawList = false;
      let sawExtract = false;
      for (const call of goodRunner.calls) {
        assert.equal(call.exe, fx.sevenZip);
        assert.equal(call.options.shell, false);
        assert.equal(call.options.windowsHide, true);
        assert.ok(typeof call.options.timeout === 'number' && call.options.timeout > 0);
        assert.ok(typeof call.options.maxBuffer === 'number' && call.options.maxBuffer > 0);
        const pos = positionalArgs(call.args);
        assert.equal(pos[0], fx.setupPath);
        if (call.args[0] === 'l') {
          sawList = true;
          assert.ok(call.args.includes('-slt'));
          assert.ok(call.args.includes('-ba'));
          assert.ok(call.args.includes('-tNsis'));
        } else if (call.args[0] === 'x') {
          sawExtract = true;
          assert.ok(call.args.includes('-so'));
          assert.ok(call.args.includes('-tNsis'));
          assert.ok(call.args.includes('-spd'));
        }
      }
      assert.ok(sawList && sawExtract, `${arch}: recorded both listing and extraction`);

      const rejectMembers = (label, mutate) => {
        const members = fx.makeMembers();
        mutate(members);
        const runner = fx.makeRunner(members);
        assert.throws(
          () =>
            inspectSetup({
              root: fx.root,
              arch,
              target,
              version: fx.version,
              sevenZip: fx.sevenZip,
              files: fx.files,
              plugins: fx.plugins,
              run: runner.run,
            }),
          `${arch}: ${label}`,
        );
      };

      rejectMembers('omitted resource', (m) => {
        const idx = m.findIndex((e) => e.path === 'ThirdParty\\option-ext-LICENSE.txt');
        m.splice(idx, 1);
      });
      rejectMembers('duplicate member', (m) => {
        m.push({ ...m[1] });
      });
      rejectMembers('case alias', (m) => {
        m.push({ ...m[1], path: 'third-party-notices.txt' });
      });
      rejectMembers('traversal member', (m) => {
        m.push({ path: '..\\escape.txt', bytes: Buffer.from('bad'), size: '3' });
      });
      rejectMembers('renamed ThirdParty member', (m) => {
        const entry = m.find((e) => e.path === 'ThirdParty\\option-ext-LICENSE.txt');
        entry.path = 'ThirdParty\\LICENSE.txt';
      });
      rejectMembers('unexpected ThirdParty member', (m) => {
        m.push({ path: 'ThirdParty\\unexpected.txt', bytes: Buffer.from('extra'), size: '5' });
      });
      rejectMembers('extra plugin', (m) => {
        m.push({ path: '$PLUGINSDIR\\extra.dll', bytes: Buffer.from('extra-dll'), size: '9' });
      });
      rejectMembers('missing nsis_tauri_utils.dll', (m) => {
        const idx = m.findIndex((e) => e.path === '$PLUGINSDIR\\nsis_tauri_utils.dll');
        m.splice(idx, 1);
      });
      rejectMembers('missing System.dll', (m) => {
        const idx = m.findIndex((e) => e.path === '$PLUGINSDIR\\System.dll');
        m.splice(idx, 1);
      });
      rejectMembers('changed DLL with otherwise good inputs', (m) => {
        const entry = m.find((e) => e.path === '$PLUGINSDIR\\nsis_tauri_utils.dll');
        entry.bytes = Buffer.from('stale-plugin-bytes');
      });
      rejectMembers('wrong app bytes', (m) => {
        const entry = m.find((e) => e.path === 'yaw.exe');
        entry.bytes = Buffer.from('wrong-yaw-binary');
      });
      rejectMembers('truncated option-ext archive', (m) => {
        const entry = m.find((e) => e.path === 'ThirdParty\\option-ext-0.2.0.crate');
        entry.bytes = entry.bytes.subarray(0, 5);
      });
      rejectMembers('mismatched license', (m) => {
        const entry = m.find((e) => e.path === 'ThirdParty\\option-ext-LICENSE.txt');
        entry.bytes = Buffer.from('mismatched-license');
      });
      rejectMembers('altered instructions or notice', (m) => {
        const entry = m.find((e) => e.path === 'THIRD-PARTY-NOTICES.txt');
        entry.bytes = Buffer.from('altered-notice-without-instructions');
      });
      rejectMembers('changed Rust companion', (m) => {
        const entry = m.find((e) => e.path === 'ThirdParty\\COPYRIGHT-library.html');
        entry.bytes = Buffer.from('<html>altered</html>');
      });
    }
  } finally {
    rmSync(parent, { recursive: true, force: true });
  }
});

test('setup selection and inspection errors fail closed without leaking inputs', async () => {
  const { inspectSetup } = await import('../check-notices.mjs');

  const SENTINEL = 'private-sentinel-token-9421';
  const parent = mkdtempSync(join(tmpdir(), `yaw notices ${SENTINEL} `));
  try {
    const makeCase = (name) => {
      const caseParent = join(parent, name);
      mkdirSync(caseParent, { recursive: true });
      return createSetupFixture(caseParent, { arch: 'x64', target: undefined });
    };

    const assertRedactedReject = (fn, label, root) => {
      assert.throws(
        fn,
        (err) => {
          const msg = String(err?.message ?? err);
          assert.ok(!msg.includes(SENTINEL), `${label}: must not leak sentinel`);
          assert.ok(!msg.includes(parent), `${label}: must not leak temp parent`);
          if (root) assert.ok(!msg.includes(root), `${label}: must not leak checkout root`);
          return true;
        },
        label,
      );
    };

    const prereqCase = (name, mutate) => {
      const fx = makeCase(name);
      const runner = fx.makeRunner(fx.makeMembers());
      const params = {
        root: fx.root,
        arch: 'x64',
        target: undefined,
        version: fx.version,
        sevenZip: fx.sevenZip,
        files: fx.files,
        plugins: fx.plugins,
        run: runner.run,
      };
      mutate(fx, params);
      assertRedactedReject(() => inspectSetup(params), name, fx.root);
      assert.equal(runner.calls.length, 0, `${name}: missing prerequisite must never invoke fake`);
    };

    prereqCase('unsupported target', (_fx, p) => {
      p.target = 'i686-pc-windows-msvc';
    });
    prereqCase('unsupported arch', (_fx, p) => {
      p.arch = 'ia32';
    });
    prereqCase('missing setup', (fx) => {
      rmSync(fx.setupPath);
    });
    prereqCase('empty setup', (fx) => {
      writeFileSync(fx.setupPath, Buffer.alloc(0));
    });
    prereqCase('nonregular setup', (fx) => {
      rmSync(fx.setupPath);
      mkdirSync(fx.setupPath);
    });
    prereqCase('wrongly named setup', (fx) => {
      rmSync(fx.setupPath);
      writeFileSync(join(fx.nsisDir, `YAW_${fx.version}_arm64-setup.exe`), Buffer.from('wrong-arch-name'));
    });
    prereqCase('extra setup file', (fx) => {
      writeFileSync(join(fx.nsisDir, `YAW_${fx.version}_${SENTINEL}-setup.exe`), Buffer.from('extra-clean'));
    });
    prereqCase('missing app', (fx) => {
      rmSync(fx.appPath);
    });
    prereqCase('relative tool path', (_fx, p) => {
      p.sevenZip = join('external 7zip', '7z.exe');
    });
    prereqCase('checkout-local tool path', (fx, p) => {
      const localTool = join(fx.root, '7z.exe');
      writeFileSync(localTool, Buffer.from('local-7z'));
      writeFileSync(join(fx.root, '7z.dll'), Buffer.from('local-dll'));
      p.sevenZip = localTool;
    });
    prereqCase('missing tool', (fx, p) => {
      p.sevenZip = join(fx.toolDir, `missing-${SENTINEL}`, '7z.exe');
    });
    prereqCase('missing 7z.dll beside tool', (fx) => {
      rmSync(join(fx.toolDir, '7z.dll'));
    });

    const runFailureCase = (name, override) => {
      const fx = makeCase(name);
      const runner = fx.makeRunner(fx.makeMembers(), override);
      assertRedactedReject(
        () =>
          inspectSetup({
            root: fx.root,
            arch: 'x64',
            target: undefined,
            version: fx.version,
            sevenZip: fx.sevenZip,
            files: fx.files,
            plugins: fx.plugins,
            run: runner.run,
          }),
        name,
        fx.root,
      );
      assert.ok(runner.calls.length > 0, `${name}: invokes fake`);
    };

    runFailureCase('failed listing exit status 1', {
      listResult: {
        status: 1,
        stdout: Buffer.alloc(0),
        stderr: Buffer.from(`Error in ${SENTINEL} at ${parent}`),
      },
    });
    runFailureCase('failed extraction exit status 1', {
      extractResult: {
        status: 1,
        stdout: Buffer.alloc(0),
        stderr: Buffer.from(`Extract failure ${SENTINEL}`),
      },
    });
    runFailureCase('signal termination', {
      listResult: {
        status: null,
        signal: 'SIGTERM',
        stdout: Buffer.alloc(0),
        stderr: Buffer.from(`Killed ${SENTINEL}`),
      },
    });
    runFailureCase('spawn error', {
      listResult: {
        status: null,
        error: new Error(`spawn ENOENT ${SENTINEL} ${parent}`),
        stdout: Buffer.alloc(0),
        stderr: Buffer.alloc(0),
      },
    });
    runFailureCase('nonempty warning diagnostics on listing', {
      run: (_exe, args, _options, members) => {
        if (args[0] === 'l') {
          const text = `${members
            .map((m) => `Path = ${m.path}\r\nSize = ${m.size}\r\nMethod = LZMA:23`)
            .join('\r\n\r\n')}\r\n`;
          return {
            status: 0,
            stdout: Buffer.from(text, 'utf8'),
            stderr: Buffer.from(`WARNING: ${SENTINEL}`),
          };
        }
        const pos = positionalArgs(args);
        const found = members.find((m) => m.path === pos[1]);
        return { status: 0, stdout: Buffer.from(found?.bytes ?? ''), stderr: Buffer.alloc(0) };
      },
    });
    runFailureCase('nonempty warning diagnostics on extraction', {
      run: (_exe, args, _options, members) => {
        if (args[0] === 'l') {
          const text = `${members
            .map((m) => `Path = ${m.path}\r\nSize = ${m.size}\r\nMethod = LZMA:23`)
            .join('\r\n\r\n')}\r\n`;
          return {
            status: 0,
            stdout: Buffer.from(text, 'utf8'),
            stderr: Buffer.alloc(0),
          };
        }
        const pos = positionalArgs(args);
        const found = members.find((m) => m.path === pos[1]);
        return {
          status: 0,
          stdout: Buffer.from(found?.bytes ?? ''),
          stderr: Buffer.from(`WARNING: ${SENTINEL}`),
        };
      },
    });
    runFailureCase('malformed listing', {
      listResult: {
        status: 0,
        stdout: Buffer.from(`not a technical listing ${SENTINEL}\r\n`),
        stderr: Buffer.alloc(0),
      },
    });
    runFailureCase('empty extracted stream', {
      extractResult: {
        status: 0,
        stdout: Buffer.alloc(0),
        stderr: Buffer.alloc(0),
      },
    });
  } finally {
    rmSync(parent, { recursive: true, force: true });
  }
});

test('guardrails run the offline notices check', async () => {
  const { STEPS } = await import('../check.mjs');
  const commands = STEPS.guardrails.run();
  const isOfflineNotices = (c) =>
    c.command === process.execPath &&
    Array.isArray(c.args) &&
    c.args.length === 1 &&
    c.args[0] === join('scripts', 'check-notices.mjs');
  const noticesIndex = commands.findIndex(isOfflineNotices);
  assert.ok(noticesIndex >= 0, 'guardrails must run the offline notices check');
  assert.equal(
    commands.filter(isOfflineNotices).length,
    1,
    'guardrails must run the offline notices check once',
  );
  const testIndex = commands.findIndex(
    (c) => c.command === process.execPath && Array.isArray(c.args) && c.args[0] === '--test',
  );
  assert.ok(testIndex > noticesIndex, 'offline notices check runs before the node test command');
  for (const c of commands) {
    assert.ok(!c.args?.includes('--prepare'), 'guardrails must not pass --prepare');
    assert.ok(!c.args?.includes('--verify'), 'guardrails must not pass --verify');
  }
});
