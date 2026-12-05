// biome-ignore-all lint/suspicious/noTemplateCurlyInString: NSIS statements use ${...} as plain text.
// The installer (DESIGN.md §4.4, §4.6, §8): tauri.conf.json builds only Tauri's NSIS installer, per user
// (no admin rights), with nothing downloaded or updated, and with YAW's hooks file; the hooks file holds
// only YAW's uninstall clean-up (the Run value and the notification identity key outside update mode,
// YAW's folder only when "Delete the application data" is ticked); the names in the hook are the names
// the Rust code uses. With --rendered, after the installer step has bundled: Tauri's generated NSIS
// script, read with the files it includes from the bundler's output folder, still includes the hook and
// provides what it relies on, and passes /DELETEAPPDATA only as the uninstaller's own option.
// Fixed executable, installer and uninstaller icons use icons/icon.ico.
// Usage: node scripts/check-installer.mjs [--rendered [--target <Windows target triple>]]
import { existsSync, readFileSync } from 'node:fs';
import { dirname, join, relative, sep } from 'node:path';
import { isMain, ROOT, readJson, report } from './lib.mjs';

export const RUN_KEY = 'Software\\Microsoft\\Windows\\CurrentVersion\\Run';
export const RUN_VALUE = 'YAW';
export const IDENTITY_PARENT = 'Software\\Classes\\AppUserModelId';
export const DATA_FOLDER = 'Yaw';
// Relative to src-tauri, as in tauri.conf.json.
export const HOOKS_FILE = 'installer/hooks.nsh';

const HOOKS_PATH = 'src-tauri/installer/hooks.nsh';
const MACRO = 'NSIS_HOOK_POSTUNINSTALL';
const OPEN = `!macro ${MACRO}`;
const CLOSE = '!macroend';
const UPDATE = '${If} $UpdateMode <> 1';
const TICKED = '${If} $DeleteAppDataCheckboxState = 1';
const DELETE_RUN = `DeleteRegValue HKCU "${RUN_KEY}" "${RUN_VALUE}"`;
const DELETE_IDENTITY = `DeleteRegKey HKCU "${IDENTITY_PARENT}\\\${BUNDLEID}"`;
const DELETE_FOLDER = `RMDir /r "$LOCALAPPDATA\\${DATA_FOLDER}"`;

// The only statements the macro body may hold.
const ALLOWED = new Set([
  UPDATE,
  TICKED,
  '${EndIf}',
  DELETE_RUN,
  DELETE_IDENTITY,
  'SetShellVarContext current',
  'StrCpy $R0 0',
  '${Do}',
  DELETE_FOLDER,
  `\${IfNot} \${FileExists} "$LOCALAPPDATA\\${DATA_FOLDER}\\*.*"`,
  '${Break}',
  'IntOp $R0 $R0 + 1',
  '${If} $R0 >= 10',
  'Sleep 300',
  '${Loop}',
]);

/** Findings for the `bundle` keys of the parsed tauri.conf.json. */
export function checkBundle(conf) {
  const b = conf?.bundle;
  const w = b?.windows;
  const n = w?.nsis;
  const rules = [
    [Array.isArray(b?.icon) && b.icon.includes('icons/icon.ico'), 'bundle.icon must contain icons/icon.ico'],
    [n?.installerIcon === 'icons/icon.ico', 'bundle.windows.nsis.installerIcon must be icons/icon.ico'],
    [n?.uninstallerIcon === 'icons/icon.ico', 'bundle.windows.nsis.uninstallerIcon must be icons/icon.ico'],
    [b?.active === true, 'bundle.active must be true'],
    [
      Array.isArray(b?.targets) && b.targets.length === 1 && b.targets[0] === 'nsis',
      'bundle.targets must be ["nsis"]: YAW ships Tauri\'s NSIS installer only',
    ],
    [
      n?.installMode === 'currentUser',
      'bundle.windows.nsis.installMode must be "currentUser": per-user, no admin rights',
    ],
    [
      w?.webviewInstallMode?.type === 'skip',
      'bundle.windows.webviewInstallMode must be {"type": "skip"}: the installer downloads nothing',
    ],
    [
      n?.installerHooks === HOOKS_FILE,
      'bundle.windows.nsis.installerHooks must be "installer/hooks.nsh": YAW\'s uninstall clean-up',
    ],
    [
      n?.template === undefined,
      "bundle.windows.nsis.template must not be set: YAW uses Tauri's template with its hooks file",
    ],
    [
      n?.minimumWebview2Version === undefined,
      "bundle.windows.nsis.minimumWebview2Version must not be set: it runs Edge's updater",
    ],
    [
      b?.createUpdaterArtifacts === undefined || b?.createUpdaterArtifacts === false,
      'bundle.createUpdaterArtifacts must not be set: YAW has no updater',
    ],
  ];
  return rules.filter(([ok]) => !ok).map(([, what]) => `tauri.conf.json: ${what}`);
}

/** Findings for the hooks file's text: only YAW's clean-up, in update-safe conditions. */
export function checkHooks(text) {
  const H = HOOKS_PATH;
  const statements = [];
  String(text ?? '')
    .split(/\r?\n/)
    .forEach((line, i) => {
      const trimmed = line.trim();
      if (trimmed === '' || trimmed.startsWith(';') || trimmed.startsWith('#')) return;
      statements.push({ n: i + 1, s: trimmed.replace(/\s+/g, ' ') });
    });

  const open = statements.findIndex((st) => st.s === OPEN);
  if (open < 0)
    return [`${H}: must define the macro ${MACRO} (Tauri skips a hook macro with any other name)`];
  const findings = [];
  let close = statements.findIndex((st, i) => i > open && st.s === CLOSE);
  if (close < 0) {
    findings.push(`${H}: the macro ${MACRO} has no !macroend`);
    close = statements.length;
  }
  statements.forEach((st, i) => {
    if (i < open || i > close) findings.push(`${H}:${st.n}: outside the ${MACRO} macro: ${st.s}`);
  });

  const stack = [];
  const found = { run: false, identity: false, folder: false };
  const notInside = (st, condition) => `${H}:${st.n}: must be inside ${condition}: ${st.s}`;
  for (const st of statements.slice(open + 1, close)) {
    const s = st.s;
    if (!ALLOWED.has(s)) findings.push(`${H}:${st.n}: statement not allowed: ${s}`);

    if (s === DELETE_RUN || s === DELETE_IDENTITY || s === DELETE_FOLDER) {
      if (s === DELETE_RUN) found.run = true;
      if (s === DELETE_IDENTITY) found.identity = true;
      if (s === DELETE_FOLDER) found.folder = true;
      if (!stack.includes(UPDATE)) findings.push(notInside(st, UPDATE));
      if (s === DELETE_FOLDER && !stack.includes(TICKED)) findings.push(notInside(st, TICKED));
    }

    if (s.startsWith('${If} ') || s.startsWith('${IfNot} ') || s === '${Do}') {
      stack.push(s);
    } else if (s === '${EndIf}') {
      const top = stack.at(-1);
      if (top !== undefined && (top.startsWith('${If} ') || top.startsWith('${IfNot} '))) stack.pop();
      else findings.push(`${H}:${st.n}: unbalanced block: ${s}`);
    } else if (s === '${Loop}') {
      if (stack.at(-1) === '${Do}') stack.pop();
      else findings.push(`${H}:${st.n}: unbalanced block: ${s}`);
    } else if (s === '${Break}' && !stack.includes('${Do}')) {
      findings.push(`${H}:${st.n}: \${Break} outside a \${Do} loop`);
    }
  }
  for (const entry of stack) findings.push(`${H}: unbalanced block: ${entry} is never closed`);

  if (!found.run) findings.push(`${H}: does not delete the Run value "${RUN_VALUE}"`);
  if (!found.identity) {
    findings.push(`${H}: does not delete the notification identity key ${IDENTITY_PARENT}\\\${BUNDLEID}`);
  }
  if (!found.folder) findings.push(`${H}: does not delete $LOCALAPPDATA\\${DATA_FOLDER}`);
  return findings;
}

/** Findings for the Rust sources that use the hook's names: { autostart, appIdentity, main, tray }. */
export function checkNames(sources) {
  const rules = [
    ['autostart', 'crates/yaw-windows/src/autostart.rs', JSON.stringify(RUN_KEY)],
    ['autostart', 'crates/yaw-windows/src/autostart.rs', `w!(${JSON.stringify(RUN_VALUE)})`],
    ['appIdentity', 'crates/yaw-windows/src/app_identity.rs', JSON.stringify(IDENTITY_PARENT)],
    ['main', 'src-tauri/src/main.rs', `local_data_dir()?.join(${JSON.stringify(DATA_FOLDER)})`],
    // The identity key's name is the identifier, the template's BUNDLEID.
    ['tray', 'src-tauri/src/tray.rs', 'app.config().identifier'],
  ];
  const findings = [];
  for (const [key, path, needle] of rules) {
    const source = sources?.[key];
    if (typeof source === 'string' && source.includes(needle)) continue;
    findings.push(
      `${path}: does not contain ${needle}; src-tauri/installer/hooks.nsh and scripts/check-installer.mjs ` +
        'use this name, so change them together',
    );
  }
  return findings;
}

const escapeRegExp = (s) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');

/**
 * The generated script's text with each relative `!include "<path>"` line followed by the included file's text,
 * as makensis reads it from the bundler's output folder (Tauri 2.13 splits its template into such files).
 * `read(path)` gets the path's segments joined with `/` and returns the file's text or undefined. Absolute
 * paths, paths with a `..` segment, unquoted names (NSIS's own headers) and files `read` does not know stay as
 * they are, and a file is not expanded again inside itself. A leading BOM is removed from each text.
 */
export function expandIncludes(text, read) {
  const expand = (t, chain) =>
    String(t ?? '')
      .replace(/^\uFEFF/, '')
      .split(/\r?\n/)
      .flatMap((line) => {
        const m = /^\s*!include\s+"([^"\r\n]+)"\s*$/.exec(line);
        if (!m || /^(?:[A-Za-z]:|[\\/])/.test(m[1])) return [line];
        const segments = m[1].split(/[\\/]/);
        const path = segments.join('/');
        const key = path.toLowerCase();
        if (segments.includes('..') || chain.includes(key)) return [line];
        const inner = read(path);
        return typeof inner === 'string' ? [line, expand(inner, [...chain, key])] : [line];
      })
      .join('\n');
  return expand(text, []);
}

/** A file's text, or undefined when it is missing or is not a readable file. */
function readText(path) {
  try {
    return readFileSync(path, 'utf8');
  } catch {
    return undefined;
  }
}

/** Tauri's generated installer.nsi in `dir` with the files it includes from `dir`, or undefined without it. */
export function readRendered(dir) {
  const text = readText(join(dir, 'installer.nsi'));
  return text === undefined
    ? undefined
    : expandIncludes(text, (path) => readText(join(dir, ...path.split('/'))));
}

/**
 * Findings for Tauri's generated installer.nsi with its includes expanded (readRendered): it still includes the
 * hook, provides what it relies on, and passes /DELETEAPPDATA only as the uninstaller's own option.
 */
export function checkRendered(text, identifier, expectedArch) {
  const t = String(text ?? '').replace(/^﻿/, '');
  const review = '; review src-tauri/installer/hooks.nsh';
  const rules = [
    [
      /^\s*!include\s+".*[\\/]src-tauri[\\/]installer[\\/]hooks\.nsh"\s*$/m,
      'does not include src-tauri/installer/hooks.nsh',
    ],
    [/^!define INSTALLMODE "currentUser"\s*$/m, 'INSTALLMODE is not "currentUser"'],
    [
      /^!define INSTALLWEBVIEW2MODE ""\s*$/m,
      'INSTALLWEBVIEW2MODE is not "": the installer would download or carry WebView2',
    ],
    [
      new RegExp(`^!define BUNDLEID "${escapeRegExp(String(identifier))}"\\s*$`, 'm'),
      `BUNDLEID is not the identifier "${identifier}"`,
    ],
    [
      /^Var(\s+\/GLOBAL)?\s+UpdateMode(?:[ \t]+[;#][^\r\n]*)?\s*$/m,
      `Tauri's template no longer declares $UpdateMode${review}`,
    ],
    [
      /^Var(\s+\/GLOBAL)?\s+DeleteAppDataCheckboxState(?:[ \t]+[;#][^\r\n]*)?\s*$/m,
      `Tauri's template no longer declares $DeleteAppDataCheckboxState${review}`,
    ],
    [
      /\$\{BM_GETCHECK\}.*\$DeleteAppDataCheckboxState\s*$/m,
      `the "Delete the application data" checkbox is no longer read into $DeleteAppDataCheckboxState${review}`,
    ],
    [
      /\$\{GetOptions\}\s+\$CMDLINE\s+"\/UPDATE"\s+\$UpdateMode/,
      `/UPDATE no longer sets $UpdateMode${review}`,
    ],
  ];
  for (const name of ['INSTALLERICON', 'UNINSTALLERICON']) {
    const fixed =
      /^\s*!define\s+NAME\s+"(?:[A-Za-z]:[\\/]|[\\/])[^"\r\n]*[\\/]src-tauri[\\/]icons[\\/]icon\.ico"\s*$/m;
    rules.push([
      new RegExp(fixed.source.replace('NAME', name), 'm'),
      `${name} must use src-tauri/icons/icon.ico`,
    ]);
  }
  const findings = rules.filter(([re]) => !re.test(t)).map(([, what]) => `generated installer.nsi: ${what}`);
  // Tauri 2.13's uninstaller takes /DELETEAPPDATA as "Delete the application data" ticked, so only the user may
  // pass it: the template itself (an upgrade's uninstall) must not. A `;` or `#` after a space starts a comment.
  const deleteOption =
    /^\s*\$\{GetOptions\}\s+\$CMDLINE\s+"\/DELETEAPPDATA"\s+\$DeleteAppDataCheckboxState\s*$/;
  const passed = t.split(/\r?\n/).some((line) => {
    const code = line.replace(/(^|[ \t])[;#].*$/, '');
    return /\/DELETEAPPDATA/i.test(code) && !deleteOption.test(code);
  });
  if (passed) {
    findings.push(
      `generated installer.nsi: /DELETEAPPDATA appears outside the uninstaller's own option, so an upgrade could pass it${review}`,
    );
  }
  if (
    expectedArch !== undefined &&
    !new RegExp(`^!define ARCH "${escapeRegExp(expectedArch)}"[ \\t]*\\r?$`, 'm').test(t)
  ) {
    findings.push(`generated installer.nsi: ARCH must be "${expectedArch}"`);
  }

  const lines = t.split(/\r?\n/);
  const start = lines.findIndex((line) => /^\s*Section\s+Uninstall\s*$/.test(line));
  const end = start < 0 ? -1 : lines.findIndex((line, i) => i > start && /^\s*SectionEnd\b/.test(line));
  const inserted =
    end > start &&
    lines.slice(start + 1, end).some((line) => /^\s*!insertmacro\s+NSIS_HOOK_POSTUNINSTALL\s*$/.test(line));
  if (!inserted)
    findings.push('generated installer.nsi: NSIS_HOOK_POSTUNINSTALL is not inserted in Section Uninstall');
  return findings;
}

/** Where Tauri's bundler writes the generated NSIS script for this machine's architecture. */
function targetArch(target) {
  if (target === 'aarch64-pc-windows-msvc') return 'arm64';
  if (target === 'x86_64-pc-windows-msvc') return 'x64';
  throw new Error('unsupported target');
}

export function renderedPath(arch = process.arch, target) {
  if (target !== undefined) {
    const expectedArch = targetArch(target);
    return join(ROOT, 'target', target, 'release', 'nsis', expectedArch, 'installer.nsi');
  }
  return join(ROOT, 'target', 'release', 'nsis', arch === 'arm64' ? 'arm64' : 'x64', 'installer.nsi');
}

const readIfExists = (path) => (existsSync(path) ? readFileSync(path, 'utf8') : undefined);

function main() {
  const args = process.argv.slice(2);
  let target;
  let rendered = false;
  const usage = [];
  for (let i = 0; i < args.length; i++) {
    if (args[i] === '--rendered' && !rendered) rendered = true;
    else if (args[i] === '--target') {
      if (target !== undefined || !args[i + 1] || args[i + 1].startsWith('--')) {
        usage.push('--target needs exactly one value');
        break;
      }
      target = args[++i];
      try {
        targetArch(target);
      } catch {
        usage.push('--target: unsupported target');
      }
    } else usage.push('usage: --rendered [--target <Windows target triple>]');
  }
  if (target !== undefined && !rendered) usage.push('--target requires --rendered');
  if (usage.length) {
    report('installer', usage);
    return;
  }
  const conf = readJson(join(ROOT, 'src-tauri', 'tauri.conf.json'));
  if (rendered) {
    const path = renderedPath(process.arch, target);
    const text = readRendered(dirname(path));
    const findings =
      text === undefined
        ? [`${relative(ROOT, path).split(sep).join('/')}: missing (build it with the installer step)`]
        : checkRendered(text, conf.identifier, target === undefined ? undefined : targetArch(target));
    report('installer (generated script)', findings);
    return;
  }
  const findings = checkBundle(conf);
  const hooks = readIfExists(join(ROOT, ...HOOKS_PATH.split('/')));
  findings.push(...(hooks === undefined ? [`${HOOKS_PATH}: missing`] : checkHooks(hooks)));
  const files = {
    autostart: 'crates/yaw-windows/src/autostart.rs',
    appIdentity: 'crates/yaw-windows/src/app_identity.rs',
    main: 'src-tauri/src/main.rs',
    tray: 'src-tauri/src/tray.rs',
  };
  const sources = {};
  const missing = [];
  for (const [key, path] of Object.entries(files)) {
    sources[key] = readIfExists(join(ROOT, ...path.split('/')));
    if (sources[key] === undefined) missing.push(path);
  }
  findings.push(...missing.map((path) => `${path}: missing`));
  // A missing file is reported once, as missing, not again for each name it should contain.
  findings.push(...checkNames(sources).filter((f) => !missing.some((path) => f.startsWith(`${path}: `))));
  report('installer', findings);
}

if (isMain(import.meta.url)) main();
