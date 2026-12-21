// biome-ignore-all lint/suspicious/noTemplateCurlyInString: Tauri's NSIS macros are literal.
import { readdirSync, readFileSync, realpathSync } from 'node:fs';
import { basename, dirname, isAbsolute, join, relative, sep, win32 } from 'node:path';
import { ARM64 } from './check-artifacts.mjs';
import { directory, execute, hash, regular, requireMatch, verified } from './notice-io.mjs';
import { exactNames, FILES } from './notice-review.mjs';

const compatible = '!addplugindir "${ADDITIONALPLUGINSPATH}"';
const mainFile = 'File "${MAINBINARYSRCPATH}"';

function checkDirectives(lines, arch, pluginDir) {
  const one = (pattern, value) => {
    const matches = lines.filter((line) => pattern.test(line));
    requireMatch(matches.length === 1 && matches[0] === value);
  };
  one(/^Target\b/i, 'Target x86-unicode');
  one(/^Unicode\b/i, 'Unicode true');
  one(/^!define\s+ARCH\b/i, `!define ARCH "${arch}"`);
  one(/^SetCompressor\b/i, 'SetCompressor /SOLID "lzma"');
  if (lines.some((line) => /^SetCompress\b/i.test(line))) {
    one(/^SetCompress\b/i, 'SetCompress off');
    const i = lines.indexOf('SetCompress off');
    requireMatch(
      lines[i - 1] === '!if "lzma" == "none"' &&
        lines[i + 1] === '!else' &&
        lines[i + 2] === 'SetCompressor /SOLID "lzma"' &&
        lines[i + 3] === '!endif',
    );
  }
  const dirs = lines.filter((line) => /^!addplugindir\b/i.test(line));
  const include = lines.findIndex((line) => /^!include\b/i.test(line));
  requireMatch(
    dirs.length === 2 &&
      dirs[1] === compatible &&
      lines.indexOf(dirs[0]) < include &&
      lines.indexOf(compatible) > include &&
      !lines.some((l) => l !== compatible && /ADDITIONALPLUGINSPATH/i.test(l)),
  );
  const path = /^!addplugindir "([^"]+)"$/.exec(dirs[0])?.[1];
  requireMatch(
    path &&
      win32.isAbsolute(path) &&
      win32.normalize(path) === pluginDir &&
      pluginDir.endsWith('\\NSIS-plugins\\nsis_tauri_utils-0.6.1\\Plugins\\x86-unicode'),
  );
}

export function checkRenderedNotices(text, { arch, pluginDir, files }) {
  requireMatch(['x64', 'arm64'].includes(arch) && !text.includes('/*'));
  const lines = text
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter((l) => l && !/^[;#]/.test(l));
  checkDirectives(lines, arch, pluginDir);
  const names = Object.keys(files);
  requireMatch(names.length && names.every((name) => FILES.includes(name)));
  const copies = [];
  const deletions = [];
  const sections = [];
  let section, output, main, created, removed;
  for (const raw of lines) {
    const line = raw.replaceAll('$INSTDIR\\\\', '$INSTDIR\\');
    if (/^Section\b/i.test(line)) {
      requireMatch(!section);
      section = line;
      sections.push(section);
    } else if (/^SectionEnd\b/i.test(line)) {
      requireMatch(section);
      section = undefined;
    } else if (/^SetOutPath\b/i.test(line) && section === 'Section Install') {
      requireMatch(!output && line === 'SetOutPath $INSTDIR');
      output = true;
    } else if (line === mainFile) {
      requireMatch(section === 'Section Install' && output && !main);
      main = true;
    } else if (
      /^File\b/i.test(line) &&
      (section === 'Section Install' || /ThirdParty|THIRD-PARTY|^File\s+\/a\b/i.test(line))
    ) {
      const [, dest, src] = /^File \/a "\/oname=([^"]+)" "([^"]+)"$/.exec(line);
      const name = dest.replaceAll('\\', '/');
      requireMatch(
        section === 'Section Install' &&
          main &&
          created &&
          !dest.includes('/') &&
          win32.isAbsolute(src) &&
          win32.normalize(src) === files[name],
      );
      copies.push(name);
    } else if (/^(?:Delete|RMDir|CreateDirectory)\b.*(?:ThirdParty|THIRD-PARTY-NOTICES)/i.test(line)) {
      if (line === 'CreateDirectory "$INSTDIR\\ThirdParty"') {
        requireMatch(section === 'Section Install' && output && !created);
        created = true;
      } else if (line === 'RMDir /REBOOTOK "$INSTDIR\\ThirdParty"') {
        requireMatch(section === 'Section Uninstall' && !removed && deletions.length === names.length);
        removed = true;
      } else {
        const dest = /^Delete "\$INSTDIR\\([^"]+)"$/.exec(line)?.[1];
        requireMatch(section === 'Section Uninstall' && dest && !dest.includes('/'));
        deletions.push(dest.replaceAll('\\', '/'));
      }
    }
  }
  requireMatch(
    !section &&
      removed &&
      sections.filter((s) => s === 'Section Install').length === 1 &&
      sections.filter((s) => s === 'Section Uninstall').length === 1,
  );
  exactNames(copies, names);
  exactNames(deletions, names);
}

function listing(bytes) {
  // Parse whole technical records. In particular, never collapse duplicate
  // names into a map. Solid members can have absent or misleading sizes.
  const text = new TextDecoder('utf-8', { fatal: true }).decode(bytes).replaceAll('\r\n', '\n');
  return text
    .replace(/\n+$/, '')
    .split('\n\n')
    .map((record) => {
      const fields = new Map();
      for (const line of record.split('\n')) {
        const [, key, value] =
          /^(Path|Size|Packed Size|Modified|Attributes|Method|Solid|Offset) = ([^\r\n]*)$/.exec(line);
        requireMatch(!fields.has(key));
        fields.set(key, value);
      }
      requireMatch(
        fields.get('Path') &&
          /^\d*$/.test(fields.get('Size')) &&
          fields.get('Method') === 'LZMA:23' &&
          (!fields.has('Solid') || fields.get('Solid') === '+'),
      );
      return fields.get('Path');
    });
}

function externalTool(root, sevenZip) {
  const exe = sevenZip ?? join(process.env.ProgramFiles, '7-Zip', '7z.exe');
  requireMatch(isAbsolute(exe) && basename(exe).toLowerCase() === '7z.exe');
  const outside = relative(realpathSync.native(directory(root)), realpathSync.native(regular(exe)));
  requireMatch(isAbsolute(outside) || outside.startsWith(`..${sep}`));
  regular(join(dirname(exe), '7z.dll'));
  return exe;
}

function payload({ root, arch, target, version, sevenZip, files, plugins, wizard, run }) {
  requireMatch(
    ['x64', 'arm64'].includes(arch) &&
      (target === undefined || (target === ARM64 && arch === 'arm64')) &&
      /^\d+\.\d+\.\d+$/.test(version),
  );
  const exe = externalTool(root, sevenZip);
  const dir = join(root, 'target', target ?? '', 'release');
  const nsis = directory(join(dir, 'bundle', 'nsis'));
  const expected = `YAW_${version}_${arch}-setup.exe`;
  exactNames(
    readdirSync(nsis).filter((n) => /-setup\.exe$/i.test(n)),
    [expected],
  );
  const setup = regular(join(nsis, expected));
  const app = readFileSync(regular(join(dir, 'yaw.exe'), { cargoApp: true }));
  const entries = new Map([['yaw.exe', hash(app)]]);
  exactNames(Object.keys(files), FILES);
  for (const [name, pin] of Object.entries(files)) entries.set(name.replaceAll('/', '\\'), pin);
  for (const [name, pin] of Object.entries(plugins)) {
    requireMatch(/^[\w-]+\.dll$/.test(name));
    entries.set(`$PLUGINSDIR\\${name}`, pin);
  }
  if (wizard) entries.set('$PLUGINSDIR\\modern-wizard.bmp', wizard);
  const bytes = execute(exe, ['l', '-slt', '-ba', '-tNsis', '-sccUTF-8', setup], {
    run,
    maxBuffer: 1024 * 1024,
  });
  exactNames(listing(bytes), [...entries.keys(), 'uninstall.exe']);
  for (const [name, pin] of entries) {
    const data = execute(exe, ['x', '-so', '-tNsis', '-spd', setup, name], { run });
    verified(data, pin);
  }
}

export function inspectSetup(options) {
  try {
    payload(options);
  } catch {
    throw new Error('Could not verify the setup or its contents');
  }
}
