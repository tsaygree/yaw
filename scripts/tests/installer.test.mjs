// biome-ignore-all lint/suspicious/noTemplateCurlyInString: NSIS statements use ${...} as plain text.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { ROOT, readJson } from '../lib.mjs';

const read = (path) => readFileSync(join(ROOT, path), 'utf8');

// The uninstall hook of the spec, line for line.
const HOOK = [
  "; YAW's clean-up when it is uninstalled (docs/DESIGN.md sections 4.4 and 8).",
  "; Tauri's NSIS template inserts this macro at the end of its uninstall section, after its own deletions.",
  '; scripts/check-installer.mjs allows only the statements used here: change both together.',
  ';',
  '; Not in update mode, the start-with-Windows value and the notification identity point to the removed program, so',
  '; they go. YAW\'s folder goes only when the user ticks "Delete the application data": an upgrade through Tauri\'s',
  '; "Uninstall before installing" runs the old uninstaller too, and the settings must survive it.',
  '!macro NSIS_HOOK_POSTUNINSTALL',
  '  ${If} $UpdateMode <> 1',
  '    DeleteRegValue HKCU "Software\\Microsoft\\Windows\\CurrentVersion\\Run" "YAW"',
  '    DeleteRegKey HKCU "Software\\Classes\\AppUserModelId\\${BUNDLEID}"',
  '    ${If} $DeleteAppDataCheckboxState = 1',
  '      SetShellVarContext current',
  "      ; WebView2's processes can hold files for a moment after YAW has closed: try up to 10 times, 300 ms apart.",
  '      StrCpy $R0 0',
  '      ${Do}',
  '        RMDir /r "$LOCALAPPDATA\\Yaw"',
  '        ${IfNot} ${FileExists} "$LOCALAPPDATA\\Yaw\\*.*"',
  '          ${Break}',
  '        ${EndIf}',
  '        IntOp $R0 $R0 + 1',
  '        ${If} $R0 >= 10',
  '          ${Break}',
  '        ${EndIf}',
  '        Sleep 300',
  '      ${Loop}',
  '    ${EndIf}',
  '  ${EndIf}',
  '!macroend',
].join('\n');

// A valid hook without the retry loop.
const MINIMAL = [
  '!macro NSIS_HOOK_POSTUNINSTALL',
  '  ${If} $UpdateMode <> 1',
  '    DeleteRegValue HKCU "Software\\Microsoft\\Windows\\CurrentVersion\\Run" "YAW"',
  '    DeleteRegKey HKCU "Software\\Classes\\AppUserModelId\\${BUNDLEID}"',
  '    ${If} $DeleteAppDataCheckboxState = 1',
  '      RMDir /r "$LOCALAPPDATA\\Yaw"',
  '    ${EndIf}',
  '  ${EndIf}',
  '!macroend',
];

// MINIMAL's lines by index, for the reordered variants.
const M = {
  open: 0,
  update: 1,
  run: 2,
  identity: 3,
  ticked: 4,
  folder: 5,
  tickedEnd: 6,
  updateEnd: 7,
  close: 8,
};
const minimal = (...order) => order.map((i) => MINIMAL[i]).join('\n');

const hookLines = () => HOOK.split('\n');
const hookWithout = (start) =>
  hookLines()
    .filter((line) => !line.trim().startsWith(start))
    .join('\n');

const bundle = () => ({
  active: true,
  targets: ['nsis'],
  publisher: 'YAW',
  icon: ['icons/32x32.png', 'icons/128x128.png', 'icons/icon.ico'],
  windows: {
    webviewInstallMode: { type: 'skip' },
    nsis: {
      installMode: 'currentUser',
      installerHooks: 'installer/hooks.nsh',
      installerIcon: 'icons/icon.ico',
      uninstallerIcon: 'icons/icon.ico',
    },
  },
});

const conf = (change) => {
  const b = bundle();
  change(b);
  return { identifier: 'app.yaw.desktop', bundle: b };
};

// A synthetic generated script with the parts of Tauri's template the hook relies on.
const RENDERED_LINES = [
  'Unicode true',
  '!include "<repo>\\src-tauri\\installer\\hooks.nsh"',
  '!define BUNDLEID "app.yaw.desktop"',
  '!define INSTALLMODE "currentUser"',
  '!define INSTALLWEBVIEW2MODE ""',
  '!define INSTALLERICON "C:\\Synthetic\\YAW\\src-tauri\\icons\\icon.ico"',
  '!define UNINSTALLERICON "C:\\Synthetic\\YAW\\src-tauri\\icons\\icon.ico"',
  'Var UpdateMode',
  'Var DeleteAppDataCheckboxState',
  'Function un.ConfirmLeave',
  '  SendMessage $DeleteAppDataCheckbox ${BM_GETCHECK} 0 0 $DeleteAppDataCheckboxState',
  'FunctionEnd',
  'Function un.onInit',
  '  ${GetOptions} $CMDLINE "/UPDATE" $UpdateMode',
  'FunctionEnd',
  'Section Uninstall',
  '  !ifmacrodef NSIS_HOOK_POSTUNINSTALL',
  '    !insertmacro NSIS_HOOK_POSTUNINSTALL',
  '  !endif',
  'SectionEnd',
];
const RENDERED = RENDERED_LINES.join('\n');
const renderedWithout = (start) => RENDERED_LINES.filter((line) => !line.trim().startsWith(start)).join('\n');

/** Exactly one finding, matching `re`. */
function one(findings, re) {
  assert.equal(findings.length, 1, findings.join('\n'));
  assert.match(findings[0], re);
}

/** The findings, joined, match `re`. */
function some(findings, re) {
  assert.match(findings.join('\n'), re);
}

test("the repository's bundle configuration builds only a per-user NSIS installer that downloads nothing", async () => {
  const { checkBundle } = await import('../check-installer.mjs');
  assert.deepEqual(checkBundle(readJson(join(ROOT, 'src-tauri', 'tauri.conf.json'))), []);
});

test('the bundle check flags every other installer configuration', async () => {
  const { checkBundle } = await import('../check-installer.mjs');
  assert.deepEqual(checkBundle(conf(() => {})), []);
  let bare;
  assert.doesNotThrow(() => {
    bare = checkBundle({ identifier: 'app.yaw.desktop' });
  });
  assert.ok(bare.length > 0, 'a configuration without a bundle is flagged');

  const cases = [
    [
      (b) => {
        b.active = false;
      },
      /bundle\.active/,
    ],
    [
      (b) => {
        delete b.active;
      },
      /bundle\.active/,
    ],
    [
      (b) => {
        b.targets = ['nsis', 'msi'];
      },
      /bundle\.targets/,
    ],
    [
      (b) => {
        b.targets = 'all';
      },
      /bundle\.targets/,
    ],
    [
      (b) => {
        b.windows.nsis.installMode = 'perMachine';
      },
      /installMode/,
    ],
    [
      (b) => {
        b.windows.nsis.installMode = 'both';
      },
      /installMode/,
    ],
    [
      (b) => {
        delete b.windows.nsis.installMode;
      },
      /installMode/,
    ],
    [
      (b) => {
        b.windows.webviewInstallMode = { type: 'downloadBootstrapper' };
      },
      /webviewInstallMode/,
    ],
    [
      (b) => {
        b.windows.webviewInstallMode = { type: 'embedBootstrapper' };
      },
      /webviewInstallMode/,
    ],
    [
      (b) => {
        delete b.windows.webviewInstallMode;
      },
      /webviewInstallMode/,
    ],
    [
      (b) => {
        delete b.windows.nsis.installerHooks;
      },
      /installerHooks/,
    ],
    [
      (b) => {
        b.windows.nsis.installerHooks = 'hooks.nsh';
      },
      /installerHooks/,
    ],
    [
      (b) => {
        b.windows.nsis.template = 'installer/installer.nsi';
      },
      /template/,
    ],
    [
      (b) => {
        b.windows.nsis.minimumWebview2Version = '110.0.1531.0';
      },
      /minimumWebview2Version/,
    ],
    [
      (b) => {
        b.createUpdaterArtifacts = true;
      },
      /createUpdaterArtifacts/,
    ],
  ];
  for (const [change, re] of cases) one(checkBundle(conf(change)), re);
});

test("the repository's uninstall hook passes the hook check", async () => {
  const { checkHooks } = await import('../check-installer.mjs');
  assert.deepEqual(checkHooks(read('src-tauri/installer/hooks.nsh')), []);
});

test("the hook check allows only YAW's clean-up, in update-safe conditions", async () => {
  const { checkHooks } = await import('../check-installer.mjs');
  assert.deepEqual(checkHooks(HOOK), []);
  assert.deepEqual(checkHooks(HOOK.replaceAll('\n', '\r\n')), []);
  assert.deepEqual(checkHooks(MINIMAL.join('\n')), []);

  const outsideUpdate = /must be inside \$\{If\} \$UpdateMode <> 1/;
  // (a) the Run value deleted before the update-mode condition
  one(
    checkHooks(
      minimal(M.open, M.run, M.update, M.identity, M.ticked, M.folder, M.tickedEnd, M.updateEnd, M.close),
    ),
    outsideUpdate,
  );
  // (b) the identity key deleted before the update-mode condition
  one(
    checkHooks(
      minimal(M.open, M.identity, M.update, M.run, M.ticked, M.folder, M.tickedEnd, M.updateEnd, M.close),
    ),
    outsideUpdate,
  );
  // (c) the folder deleted without the checkbox condition
  one(
    checkHooks(minimal(M.open, M.update, M.run, M.identity, M.folder, M.updateEnd, M.close)),
    /must be inside \$\{If\} \$DeleteAppDataCheckboxState = 1/,
  );
  // (d) the checkbox block after the update-mode block
  one(
    checkHooks(
      minimal(M.open, M.update, M.run, M.identity, M.updateEnd, M.ticked, M.folder, M.tickedEnd, M.close),
    ),
    outsideUpdate,
  );
  // (e) another deletion
  const extra = hookLines();
  extra.splice(
    extra.findIndex((line) => line.trim().startsWith('DeleteRegKey')) + 1,
    0,
    '    RMDir /r "$INSTDIR"',
  );
  one(checkHooks(extra.join('\n')), /statement not allowed: RMDir \/r "\$INSTDIR"/);
  // (f) a misspelt macro name
  one(
    checkHooks(
      hookLines()
        .map((line) => (line === '!macro NSIS_HOOK_POSTUNINSTALL' ? '!macro NSIS_HOOK_POSTUNINSTAL' : line))
        .join('\n'),
    ),
    /must define the macro NSIS_HOOK_POSTUNINSTALL/,
  );
  // (g) a statement after the macro
  one(
    checkHooks(
      [...MINIMAL, 'DeleteRegValue HKCU "Software\\Microsoft\\Windows\\CurrentVersion\\Run" "YAW"'].join(
        '\n',
      ),
    ),
    /outside the NSIS_HOOK_POSTUNINSTALL macro/,
  );
  // (h) the inner ${EndIf} missing
  one(
    checkHooks(minimal(M.open, M.update, M.run, M.identity, M.ticked, M.folder, M.updateEnd, M.close)),
    /unbalanced block: \$\{If\} \$UpdateMode <> 1 is never closed/,
  );
  // (i) ${Break} with no loop
  const broken = [...MINIMAL];
  broken.splice(M.folder + 1, 0, '      ${Break}');
  one(checkHooks(broken.join('\n')), /\$\{Break\} outside a \$\{Do\} loop/);

  // (j) to (l): a deletion missing
  some(checkHooks(hookWithout('DeleteRegValue')), /does not delete the Run value "YAW"/);
  some(checkHooks(hookWithout('DeleteRegKey')), /does not delete the notification identity key/);
  some(checkHooks(hookWithout('RMDir')), /does not delete \$LOCALAPPDATA\\Yaw/);
  // (m) a renamed checkbox variable
  some(
    checkHooks(HOOK.replaceAll('$DeleteAppDataCheckboxState', '$DeleteAppDataBoxState')),
    /statement not allowed: \$\{If\} \$DeleteAppDataBoxState = 1/,
  );
  // (n) the identity key in the machine hive
  const machine = checkHooks(HOOK.replaceAll('DeleteRegKey HKCU', 'DeleteRegKey HKLM'));
  some(machine, /statement not allowed: DeleteRegKey HKLM/);
  some(machine, /does not delete the notification identity key/);
});

const sources = () => ({
  autostart: read('crates/yaw-windows/src/autostart.rs'),
  appIdentity: read('crates/yaw-windows/src/app_identity.rs'),
  main: read('src-tauri/src/main.rs'),
  tray: read('src-tauri/src/tray.rs'),
});

test("the hook's names are the names the app uses", async () => {
  const { checkNames } = await import('../check-installer.mjs');
  assert.deepEqual(checkNames(sources()), []);
});

test('the name check flags a renamed Run value, identity parent, data folder or identifier source', async () => {
  const { checkNames } = await import('../check-installer.mjs');
  const changed = (key, from, to) => {
    const s = sources();
    s[key] = s[key].replaceAll(from, to);
    return checkNames(s);
  };
  one(changed('autostart', 'w!("YAW")', 'w!("YAW2")'), /autostart\.rs/);
  one(changed('autostart', 'CurrentVersion\\\\Run"', 'CurrentVersion\\\\RunOnce"'), /autostart\.rs/);
  one(changed('appIdentity', 'AppUserModelId"', 'AppUserModelIds"'), /app_identity\.rs/);
  one(changed('main', '.join("Yaw")', '.join("YAW-data")'), /main\.rs/);
  one(changed('tray', 'app.config().identifier', 'app.config().product_name'), /tray\.rs/);
});

test('the generated-script check flags a template that no longer fits the hook', async () => {
  const { checkRendered } = await import('../check-installer.mjs');
  const id = 'app.yaw.desktop';
  assert.deepEqual(checkRendered(RENDERED, id), []);
  assert.deepEqual(checkRendered(`\uFEFF${RENDERED}`, id), []);

  one(
    checkRendered(RENDERED.replace('INSTALLMODE "currentUser"', 'INSTALLMODE "perMachine"'), id),
    /INSTALLMODE/,
  );
  one(
    checkRendered(
      RENDERED.replace('INSTALLWEBVIEW2MODE ""', 'INSTALLWEBVIEW2MODE "downloadBootstrapper"'),
      id,
    ),
    /INSTALLWEBVIEW2MODE/,
  );
  one(checkRendered(RENDERED, 'other.example'), /BUNDLEID/);
  one(checkRendered(renderedWithout('Var UpdateMode'), id), /declares \$UpdateMode/);
  one(
    checkRendered(renderedWithout('Var DeleteAppDataCheckboxState'), id),
    /declares \$DeleteAppDataCheckboxState/,
  );
  one(checkRendered(renderedWithout('SendMessage'), id), /checkbox is no longer read/);
  one(checkRendered(renderedWithout('${GetOptions}'), id), /\/UPDATE no longer sets \$UpdateMode/);
  one(
    checkRendered(RENDERED.replace('Section Uninstall', 'Section Install'), id),
    /not inserted in Section Uninstall/,
  );
  one(checkRendered(renderedWithout('!include'), id), /does not include src-tauri\/installer\/hooks\.nsh/);
});

test('the generated-script check accepts a comment after a declaration, as Tauri 2.13 writes them', async () => {
  const { checkRendered } = await import('../check-installer.mjs');
  const id = 'app.yaw.desktop';
  // RENDERED with the line that starts with `start` replaced by `line`.
  const replaced = (start, line) => RENDERED_LINES.map((l) => (l.startsWith(start) ? line : l)).join('\n');

  assert.deepEqual(checkRendered(replaced('Var UpdateMode', 'Var UpdateMode     ; /UPDATE'), id), []);
  assert.deepEqual(
    checkRendered(replaced('Var UpdateMode', 'Var UpdateMode\t# /UPDATE').replaceAll('\n', '\r\n'), id),
    [],
  );
  assert.deepEqual(checkRendered(replaced('Var UpdateMode', 'Var /GLOBAL UpdateMode ; /UPDATE'), id), []);
  assert.deepEqual(
    checkRendered(
      replaced(
        'Var DeleteAppDataCheckboxState',
        'Var DeleteAppDataCheckboxState ; read by Section Uninstall',
      ),
      id,
    ),
    [],
  );

  one(checkRendered(replaced('Var UpdateMode', '; Var UpdateMode ; /UPDATE'), id), /declares \$UpdateMode/);
  one(checkRendered(replaced('Var UpdateMode', 'Var UpdateModeX ; /UPDATE'), id), /declares \$UpdateMode/);
  one(checkRendered(replaced('Var UpdateMode', 'Var UpdateMode /UPDATE'), id), /declares \$UpdateMode/);
  one(
    checkRendered(replaced('Var DeleteAppDataCheckboxState', 'Var DeleteAppDataCheckboxStateX ; x'), id),
    /declares \$DeleteAppDataCheckboxState/,
  );
});

test("the generated-script check allows /DELETEAPPDATA only as the uninstaller's own option", async () => {
  const { checkRendered } = await import('../check-installer.mjs');
  const id = 'app.yaw.desktop';
  // RENDERED with `line` added after un.onInit's /UPDATE option.
  const withLine = (line) =>
    RENDERED_LINES.flatMap((l) => (l.includes('"/UPDATE"') ? [l, line] : [l])).join('\n');

  for (const line of [
    '  ${GetOptions} $CMDLINE "/DELETEAPPDATA" $DeleteAppDataCheckboxState',
    '  ; Delete app data without user interaction, e.g. /DELETEAPPDATA',
    '  ${If} $DeleteAppDataCheckboxState = 1 ; Pre-checked by `/DELETEAPPDATA`',
  ]) {
    assert.deepEqual(checkRendered(withLine(line), id), [], line);
  }
  for (const line of [
    '  StrCpy $UninstallCommand "$UninstallCommand /DELETEAPPDATA"',
    '  StrCpy $UninstallCommand "$UninstallCommand /deleteappdata"',
    '  ${GetOptions} $CMDLINE "/DELETEAPPDATA" $R0',
    '  Exec \'"$INSTDIR\\uninstall.exe" /S /DELETEAPPDATA\'',
  ]) {
    one(checkRendered(withLine(line), id), /\/DELETEAPPDATA appears outside the uninstaller's own option/);
  }
});

for (const key of ['installerIcon', 'uninstallerIcon']) {
  test(`bundle check requires the fixed ${key}`, async () => {
    const { checkBundle } = await import('../check-installer.mjs');
    assert.deepEqual(checkBundle(conf(() => {})), []);
    const named = new RegExp(`\\b${key}\\b`);
    const variants = [
      (nsis) => {
        delete nsis[key];
      },
      (nsis) => {
        nsis[key] = '';
      },
      (nsis) => {
        nsis[key] = 'icons/other.ico';
      },
    ];
    for (const change of variants) one(checkBundle(conf((b) => change(b.windows.nsis))), named);
  });
}

test('bundle check requires the fixed executable resource', async () => {
  const { checkBundle } = await import('../check-installer.mjs');
  assert.deepEqual(checkBundle(conf(() => {})), []);
  const variants = [
    (b) => {
      delete b.icon;
    },
    (b) => {
      b.icon = 'icons/icon.ico';
    },
    (b) => {
      b.icon = ['icons/32x32.png', 'icons/128x128.png'];
    },
  ];
  for (const change of variants) one(checkBundle(conf(change)), /bundle\.icon/);
});

for (const define of ['INSTALLERICON', 'UNINSTALLERICON']) {
  test(`rendered check requires the fixed ${define}`, async () => {
    const { checkRendered } = await import('../check-installer.mjs');
    const id = 'app.yaw.desktop';
    const statement = `!define ${define} `;
    // RENDERED with this define's line replaced by the lines `change` returns for it.
    const withLine = (change) =>
      RENDERED_LINES.flatMap((line) => (line.startsWith(statement) ? change(line) : [line])).join('\n');

    assert.deepEqual(checkRendered(RENDERED, id), [], 'backslashes');
    const forward = withLine((line) => [line.replaceAll('\\', '/')]);
    assert.ok(forward.includes(`${statement}"C:/Synthetic/YAW/src-tauri/icons/icon.ico"`));
    assert.deepEqual(checkRendered(forward, id), [], 'forward slashes');
    assert.deepEqual(checkRendered(`\uFEFF${RENDERED.replaceAll('\n', '\r\n')}`, id), [], 'BOM and CRLF');

    const named = new RegExp(`\\b${define}\\b`);
    const variants = [() => [], () => [`${statement}""`], (line) => [line.replace('icon.ico', 'other.ico')]];
    for (const change of variants) one(checkRendered(withLine(change), id), named);
  });
}

test('check.mjs builds the installer on Windows, in the gate right after app-build, not in dev', async () => {
  const { STEPS, GROUPS } = await import('../check.mjs');
  assert.ok(STEPS.installer, 'check.mjs has an installer step');
  assert.equal(STEPS.installer.windowsOnly, true);
  const commands = STEPS.installer.run();
  assert.equal(commands.length, 4);
  const [prepare, bundleCommand, rendered, verify] = commands;
  assert.deepEqual(prepare, {
    command: process.execPath,
    args: [join('scripts', 'check-notices.mjs'), '--prepare'],
  });
  if (bundleCommand.missing) {
    assert.match(bundleCommand.missing, /@tauri-apps\/cli/);
  } else {
    assert.equal(bundleCommand.command, process.execPath);
    assert.match(bundleCommand.args[0], /[\\/]@tauri-apps[\\/]cli[\\/]tauri\.js$/);
    assert.deepEqual(bundleCommand.args.slice(1), [
      'bundle',
      '--bundles',
      'nsis',
      '--no-sign',
      '--no-binary-patching',
      '--ci',
      '--config',
      join('target', 'notices', 'native', 'bundle.json'),
    ]);
    assert.equal(bundleCommand.cwd, ROOT);
  }
  assert.deepEqual(rendered, {
    command: process.execPath,
    args: [join('scripts', 'check-installer.mjs'), '--rendered'],
  });
  assert.deepEqual(verify, {
    command: process.execPath,
    args: [join('scripts', 'check-notices.mjs'), '--verify'],
  });
  assert.equal(GROUPS.gate.indexOf('installer'), GROUPS.gate.indexOf('app-build') + 1);
  assert.ok(!GROUPS.dev.includes('installer'), 'the dev group does not build the installer');
});

test('the guardrails step runs the installer check', async () => {
  const { STEPS } = await import('../check.mjs');
  assert.ok(
    STEPS.guardrails
      .run()
      .some(
        (c) =>
          c.command === process.execPath &&
          c.args.length === 1 &&
          c.args[0] === join('scripts', 'check-installer.mjs'),
      ),
    'guardrails run scripts/check-installer.mjs',
  );
});

const ARM64_TARGET = 'aarch64-pc-windows-msvc';
const X64_TARGET = 'x86_64-pc-windows-msvc';

test('rendered installer paths follow cross-target architecture instead of the host', async () => {
  const { renderedPath } = await import('../check-installer.mjs');
  assert.equal(
    renderedPath('x64', ARM64_TARGET),
    join(ROOT, 'target', ARM64_TARGET, 'release', 'nsis', 'arm64', 'installer.nsi'),
  );
  assert.equal(
    renderedPath('arm64', X64_TARGET),
    join(ROOT, 'target', X64_TARGET, 'release', 'nsis', 'x64', 'installer.nsi'),
  );
  assert.equal(renderedPath('x64'), join(ROOT, 'target', 'release', 'nsis', 'x64', 'installer.nsi'));
  assert.equal(renderedPath('arm64'), join(ROOT, 'target', 'release', 'nsis', 'arm64', 'installer.nsi'));
  assert.throws(() => renderedPath('x64', 'i686-pc-windows-msvc'), /unsupported target/);
  assert.throws(() => renderedPath('x64', '../../outside'), /unsupported target/);
});

test('generated installer checks require the requested architecture', async () => {
  const { checkRendered } = await import('../check-installer.mjs');
  const id = 'app.yaw.desktop';
  // RENDERED with an ARCH define after its include.
  const withArch = (arch, eol = '\n') =>
    [...RENDERED_LINES.slice(0, 2), `!define ARCH "${arch}"`, ...RENDERED_LINES.slice(2)].join(eol);
  one(checkRendered(withArch('x64'), id, 'arm64'), /ARCH.*arm64/);
  assert.deepEqual(checkRendered(withArch('arm64'), id, 'arm64'), []);
  assert.deepEqual(checkRendered(withArch('x64'), id, 'x64'), []);
  one(checkRendered(RENDERED, id, 'arm64'), /ARCH.*arm64/);
  one(checkRendered(withArch('arm64'), id, 'x64'), /ARCH.*x64/);
  one(checkRendered(withArch('arm64ec'), id, 'arm64'), /ARCH.*arm64/);
  assert.deepEqual(checkRendered(`﻿${withArch('arm64', '\r\n')}`, id, 'arm64'), []);
  // Without an expected architecture, the ARCH define is not checked.
  assert.deepEqual(checkRendered(withArch('x64'), id), []);
  assert.deepEqual(checkRendered(RENDERED, id), []);
});

test('ARM64 build and installer steps use the cross target outside both groups', async () => {
  const { ARM64, STEPS, GROUPS } = await import('../check.mjs');
  assert.ok(STEPS['app-build-arm64'], 'check.mjs has an app-build-arm64 step');
  assert.ok(STEPS['installer-arm64'], 'check.mjs has an installer-arm64 step');
  assert.equal(ARM64, ARM64_TARGET);
  for (const name of ['app-build-arm64', 'installer-arm64']) {
    assert.equal(STEPS[name].windowsOnly, true, `${name} is Windows only`);
    assert.equal(typeof STEPS[name].needs, 'function', `${name} checks for the Rust target`);
    assert.equal(typeof STEPS[name].what, 'string');
  }

  const build = STEPS['app-build-arm64'].run();
  assert.equal(build.length, 1);
  assert.equal(build[0].command, 'cargo');
  assert.deepEqual(build[0].args, [
    'build',
    '-p',
    'yaw',
    '--release',
    '--locked',
    '--features',
    'custom-protocol',
    '--target',
    ARM64_TARGET,
  ]);

  const commands = STEPS['installer-arm64'].run();
  assert.equal(commands.length, 4);
  const [prepare, bundleCommand, rendered, verify] = commands;
  assert.deepEqual(prepare, {
    command: process.execPath,
    args: [join('scripts', 'check-notices.mjs'), '--prepare', '--target', ARM64_TARGET],
  });
  if (bundleCommand.missing) {
    assert.match(bundleCommand.missing, /@tauri-apps\/cli/);
  } else {
    assert.equal(bundleCommand.command, process.execPath);
    assert.match(bundleCommand.args[0], /[\\/]@tauri-apps[\\/]cli[\\/]tauri\.js$/);
    assert.deepEqual(bundleCommand.args.slice(1), [
      'bundle',
      '--bundles',
      'nsis',
      '--no-sign',
      '--no-binary-patching',
      '--ci',
      '--config',
      join('target', 'notices', 'arm64', 'bundle.json'),
      '--target',
      ARM64_TARGET,
    ]);
    assert.equal(bundleCommand.cwd, ROOT);
  }
  assert.deepEqual(rendered, {
    command: process.execPath,
    args: [join('scripts', 'check-installer.mjs'), '--rendered', '--target', ARM64_TARGET],
  });
  assert.deepEqual(verify, {
    command: process.execPath,
    args: [join('scripts', 'check-notices.mjs'), '--verify', '--target', ARM64_TARGET],
  });

  for (const name of ['app-build-arm64', 'installer-arm64']) {
    assert.ok(!GROUPS.dev.includes(name), `the dev group does not run ${name}`);
    assert.ok(!GROUPS.gate.includes(name), `the gate does not run ${name}`);
  }
  assert.equal(GROUPS.gate.length, 15);
});

test('installer CLI rejects malformed or unsupported cross targets', () => {
  const script = join(ROOT, 'scripts', 'check-installer.mjs');
  const cli = (...args) => spawnSync(process.execPath, [script, ...args], { cwd: ROOT, encoding: 'utf8' });
  const rejected = (args, re) => {
    const r = cli(...args);
    assert.equal(r.status, 1, `${args.join(' ')}: exit status\n${r.stderr}`);
    assert.match(r.stderr, re, args.join(' '));
    assert.doesNotMatch(r.stderr, /^\s+at /m, `${args.join(' ')}: an uncaught stack trace`);
  };
  rejected(['--rendered', '--target', 'not-a-windows-target'], /unsupported target/);
  rejected(['--rendered', '--target'], /--target/);
  rejected(['--rendered', '--target', ARM64_TARGET, '--target', ARM64_TARGET], /--target/);
  rejected(['--target', ARM64_TARGET], /--target/);
});
