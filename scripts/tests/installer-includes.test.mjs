// biome-ignore-all lint/suspicious/noTemplateCurlyInString: NSIS statements use ${...} as plain text.
// Tauri 2.13 splits its NSIS template into include files next to installer.nsi: the generated-script check reads
// the script with the files it includes (DESIGN.md §4.7).
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';

const ID = 'app.yaw.desktop';

// A synthetic generated script in Tauri 2.13's layout: the confirm page's variable and checkbox read live in
// pages\uninstall-confirm.nsh, which installer.nsi includes.
const INSTALLER = [
  'Unicode true',
  '!include MUI2.nsh',
  '!include "Win\\COM.nsh"',
  '!include "C:\\Synthetic\\YAW\\src-tauri\\installer\\hooks.nsh"',
  '!define BUNDLEID "app.yaw.desktop"',
  '!define INSTALLMODE "currentUser"',
  '!define INSTALLWEBVIEW2MODE ""',
  '!define INSTALLERICON "C:\\Synthetic\\YAW\\src-tauri\\icons\\icon.ico"',
  '!define UNINSTALLERICON "C:\\Synthetic\\YAW\\src-tauri\\icons\\icon.ico"',
  'Var PassiveMode    ; /P',
  'Var UpdateMode     ; /UPDATE',
  '!include "pages\\uninstall-confirm.nsh"',
  'Function un.onInit',
  '  ${GetOptions} $CMDLINE "/UPDATE" $UpdateMode',
  '  ${GetOptions} $CMDLINE "/DELETEAPPDATA" $DeleteAppDataCheckboxState',
  'FunctionEnd',
  'Section Uninstall',
  '  !ifmacrodef NSIS_HOOK_POSTUNINSTALL',
  '    !insertmacro NSIS_HOOK_POSTUNINSTALL',
  '  !endif',
  'SectionEnd',
];
const CONFIRM = [
  '; Functions used to add a `Delete app data` checkbox',
  'Var DeleteAppDataCheckbox',
  'Var DeleteAppDataCheckboxState',
  'Function un.ConfirmShow',
  '  ${If} $DeleteAppDataCheckboxState = 1 ; Pre-checked by `/DELETEAPPDATA`',
  '    SendMessage $DeleteAppDataCheckbox ${BM_SETCHECK} ${BST_CHECKED} 0',
  '  ${EndIf}',
  'FunctionEnd',
  'Function un.ConfirmLeave',
  '  SendMessage $DeleteAppDataCheckbox ${BM_GETCHECK} 0 0 $DeleteAppDataCheckboxState',
  'FunctionEnd',
];

/** A reader that knows only the confirm page, with `confirm` as its lines, BOM first as Tauri writes it. */
const confirmReader =
  (confirm = CONFIRM) =>
  (path) =>
    path === 'pages/uninstall-confirm.nsh' ? `\uFEFF${confirm.join('\n')}` : undefined;

/** A reader over `files` (path -> text) that records each path it is asked for in `asked`. */
function recorder(files) {
  const asked = [];
  const read = (path) => {
    asked.push(path);
    return files[path];
  };
  return { asked, read };
}

/** Exactly one finding, matching `re`. */
function one(findings, re) {
  assert.equal(findings.length, 1, findings.join('\n'));
  assert.match(findings[0], re);
}

/** The two findings of a script whose confirm page is missing. */
function confirmMissing(findings) {
  assert.equal(findings.length, 2, findings.join('\n'));
  assert.match(findings.join('\n'), /declares \$DeleteAppDataCheckboxState/);
  assert.match(findings.join('\n'), /checkbox is no longer read/);
}

test("include expansion follows each relative include with the file's text", async () => {
  const { expandIncludes } = await import('../check-installer.mjs');
  const { asked, read } = recorder({
    'pages/confirm.nsh': '\uFEFFVar A\r\nVar B',
    'outer.nsh': 'O1\n!include "inner.nsh"\nO2',
    'inner.nsh': '\uFEFFI1',
  });
  const text = [
    '\uFEFFfirst',
    '!include "pages\\confirm.nsh"',
    '  !include   "outer.nsh"  ',
    '!include "pages/confirm.nsh"',
    'last',
  ].join('\r\n');
  assert.equal(
    expandIncludes(text, read),
    [
      'first',
      '!include "pages\\confirm.nsh"',
      'Var A',
      'Var B',
      '  !include   "outer.nsh"  ',
      'O1',
      '!include "inner.nsh"',
      'I1',
      'O2',
      '!include "pages/confirm.nsh"',
      'Var A',
      'Var B',
      'last',
    ].join('\n'),
  );
  assert.deepEqual(asked, ['pages/confirm.nsh', 'outer.nsh', 'inner.nsh', 'pages/confirm.nsh']);
});

test('include expansion leaves absolute, parent, unquoted and unknown includes as they are', async () => {
  const { expandIncludes } = await import('../check-installer.mjs');
  const kept = [
    '!include "C:\\Synthetic\\YAW\\src-tauri\\installer\\hooks.nsh"',
    '!include "c:/Synthetic/x.nsh"',
    '!include "\\Synthetic\\x.nsh"',
    '!include "\\\\server\\share\\x.nsh"',
    '!include "/Synthetic/x.nsh"',
    '!include "..\\x.nsh"',
    '!include "pages\\..\\..\\x.nsh"',
    '!include MUI2.nsh',
    '!include /NONFATAL "pages\\x.nsh"',
    '!include "unknown.nsh"',
    '!include "Win\\COM.nsh"',
    '; !include "pages\\x.nsh"',
  ];
  const asked = [];
  const read = (path) => {
    asked.push(path);
    return path === 'unknown.nsh' || path === 'Win/COM.nsh' ? undefined : 'INLINED';
  };
  assert.equal(expandIncludes(kept.join('\n'), read), kept.join('\n'));
  assert.deepEqual(asked, ['unknown.nsh', 'Win/COM.nsh']);
});

test('include expansion stops at a file that includes itself, directly or not', async () => {
  const { expandIncludes } = await import('../check-installer.mjs');
  const { asked, read } = recorder({
    'a.nsh': 'A\n!include "b.nsh"',
    'b.nsh': 'B\n!include "A.NSH"',
    'self.nsh': 'S\n!include "self.nsh"',
    'x.nsh': 'X',
  });
  assert.equal(
    expandIncludes('!include "a.nsh"', read),
    ['!include "a.nsh"', 'A', '!include "b.nsh"', 'B', '!include "A.NSH"'].join('\n'),
  );
  assert.deepEqual(asked, ['a.nsh', 'b.nsh']);
  assert.equal(expandIncludes('!include "self.nsh"', read), '!include "self.nsh"\nS\n!include "self.nsh"');
  assert.equal(
    expandIncludes('!include "x.nsh"\n!include "x.nsh"', read),
    '!include "x.nsh"\nX\n!include "x.nsh"\nX',
  );
});

test("the generated-script check reads Tauri 2.13's layout through the included files", async () => {
  const { checkRendered, expandIncludes } = await import('../check-installer.mjs');
  const expanded = (installer, read) => expandIncludes(installer.join('\r\n'), read);
  assert.deepEqual(checkRendered(expanded(INSTALLER, confirmReader()), ID), []);
  // Without the included file, the variable and the checkbox read are missing.
  confirmMissing(checkRendered(INSTALLER.join('\n'), ID));
  confirmMissing(
    checkRendered(
      expanded(INSTALLER, () => undefined),
      ID,
    ),
  );
  confirmMissing(
    checkRendered(
      expanded(
        INSTALLER.filter((l) => !l.startsWith('!include "pages')),
        confirmReader(),
      ),
      ID,
    ),
  );
  // Each piece of the confirm page still counts.
  one(
    checkRendered(
      expanded(INSTALLER, confirmReader(CONFIRM.filter((l) => l !== 'Var DeleteAppDataCheckboxState'))),
      ID,
    ),
    /declares \$DeleteAppDataCheckboxState/,
  );
  one(
    checkRendered(expanded(INSTALLER, confirmReader(CONFIRM.filter((l) => !l.includes('BM_GETCHECK')))), ID),
    /checkbox is no longer read/,
  );
});

test("the generated script is read with its included files from the bundler's folder", async () => {
  const { checkRendered, readRendered } = await import('../check-installer.mjs');
  const dir = mkdtempSync(join(tmpdir(), 'yaw-nsis-'));
  try {
    assert.equal(readRendered(dir), undefined, 'no installer.nsi');
    writeFileSync(join(dir, 'installer.nsi'), `\uFEFF${INSTALLER.join('\r\n')}\r\n`);
    mkdirSync(join(dir, 'pages'));
    writeFileSync(join(dir, 'pages', 'uninstall-confirm.nsh'), `\uFEFF${CONFIRM.join('\n')}\n`);
    const text = readRendered(dir);
    assert.match(text, /^Var DeleteAppDataCheckboxState$/m);
    assert.deepEqual(checkRendered(text, ID), []);

    rmSync(join(dir, 'pages'), { recursive: true });
    confirmMissing(checkRendered(readRendered(dir), ID));
    // A folder where the included file should be is not a file: no exception, the same findings.
    mkdirSync(join(dir, 'pages', 'uninstall-confirm.nsh'), { recursive: true });
    confirmMissing(checkRendered(readRendered(dir), ID));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
