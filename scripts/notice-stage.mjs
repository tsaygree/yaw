// Tauri reads the generated override from the checkout and resolves resources
// from src-tauri. Keep the two release directories and staging areas separate.
import { lstatSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join, relative, sep } from 'node:path';
import { ROOT } from './lib.mjs';
import {
  checkTree,
  directory,
  download,
  ensureTool,
  read,
  regular,
  requireMatch,
  tar,
  verified,
  walk,
} from './notice-io.mjs';
import { exactNames, FILES, NOTICES } from './notice-review.mjs';

const tools = {
  nsis: {
    dir: 'target/.tauri/NSIS-3.13',
    url: 'https://github.com/tauri-apps/binary-releases/releases/download/nsis-3.13/nsis-3.13.zip',
  },
  plugin: {
    dir: 'target/.tauri/NSIS-plugins/nsis_tauri_utils-0.6.1',
    url: 'https://github.com/tauri-apps/nsis-tauri-utils/releases/download/nsis_tauri_utils-v0.6.1/nsis_tauri_utils.zip',
  },
};

export function bundleConfig(stage, names) {
  exactNames(names, FILES);
  const resources = {};
  for (const name of names) {
    const source = relative(join(ROOT, 'src-tauri'), join(stage, 'files', name))
      .split(sep)
      .join('/');
    requireMatch(!/[*?[\]]/.test(source));
    resources[source] = name;
  }
  return { bundle: { useLocalToolsDir: true, resources } };
}

export function buildPaths(target, arch) {
  const stage = join(ROOT, 'target', 'notices', target ? 'arm64' : 'native');
  const plugin = join(ROOT, tools.plugin.dir);
  return {
    stage,
    arch,
    target,
    release: join(ROOT, 'target', target ?? '', 'release'),
    nsis: join(ROOT, tools.nsis.dir),
    plugin,
    pluginDir: join(plugin, 'Plugins', 'x86-unicode'),
    files: Object.fromEntries(FILES.map((name) => [name, join(stage, 'files', name)])),
  };
}

function checkPlugins(review, paths) {
  verified(read(join(paths.nsis, 'Contrib', 'Graphics', 'Wizard', 'win.bmp')), review.wizard);
  for (const [name, pin] of Object.entries(review.plugins)) {
    const base =
      name === 'nsis_tauri_utils.dll' ? paths.pluginDir : join(paths.nsis, 'Plugins', 'x86-unicode');
    verified(read(join(base, name)), pin);
  }
}

export async function provision(review, paths) {
  for (const [key, { dir, url }] of Object.entries(tools)) {
    const pin = review.tools[key];
    await ensureTool({
      root: ROOT,
      dir,
      sha256: pin.sha256,
      tree: pin.tree,
      download: () => download(url, pin.sha256),
      unpack: (archive, fresh) => {
        tar('-xf', archive, '-C', fresh, ...(key === 'nsis' ? ['--strip-components', '1'] : []));
      },
    });
  }
  checkPlugins(review, paths);
}

function stagedConfig(stage) {
  return Buffer.from(JSON.stringify(bundleConfig(stage, FILES)));
}

function layout(stage, create) {
  const entries = new Map([
    ['', ['bundle.json', 'appdata', 'files']],
    ['appdata', []],
    ['files', [NOTICES, 'ThirdParty']],
    [
      'files/ThirdParty',
      FILES.filter((name) => name.startsWith('ThirdParty/')).map((name) => name.slice('ThirdParty/'.length)),
    ],
  ]);
  for (const [sub, allowed] of entries) {
    const dir = directory(join(stage, sub), create);
    const names = readdirSync(dir);
    if (create) requireMatch(names.every((name) => allowed.includes(name)));
    else exactNames(names, allowed);
  }
}

export function stageFiles({ stage, files }, outputs, review) {
  layout(stage, true);
  for (const name of FILES) verified(outputs[name], review.files[name]);
  for (const [path, data] of [
    ...FILES.map((name) => [files[name], outputs[name]]),
    [join(stage, 'bundle.json'), stagedConfig(stage)],
  ]) {
    const present = lstatSync(path, { throwIfNoEntry: false });
    if (present) regular(path);
    writeFileSync(path, data, { flag: present ? 'w' : 'wx' });
  }
}

export function checkStage(review, paths) {
  const { stage, files } = paths;
  layout(stage, false);
  for (const name of FILES) verified(read(files[name]), review.files[name]);
  requireMatch(read(join(stage, 'bundle.json')).equals(stagedConfig(stage)));
  for (const key of Object.keys(tools)) checkTree(paths[key], review.tools[key].tree);
  checkPlugins(review, paths);
}

// Bind the actual PE machine to the chosen route, including standalone inspection.
export function checkApp({ release, arch }) {
  const app = readFileSync(regular(join(release, 'yaw.exe'), { cargoApp: true }));
  const pe = app.readUInt32LE(0x3c);
  requireMatch(
    app.readUInt16LE() === 0x5a4d &&
      app.readUInt32LE(pe) === 0x4550 &&
      app.readUInt16LE(pe + 4) === (arch === 'arm64' ? 0xaa64 : 0x8664),
  );
}

// Refuse redirected output directories before asking Tauri to write into them.
export function preparePaths({ stage, release, arch }) {
  layout(stage, true);
  const nsis = directory(join(release, 'bundle', 'nsis'), true);
  for (const name of readdirSync(nsis)) if (/-setup\.exe$/i.test(name)) regular(join(nsis, name));
  walk(directory(join(release, 'nsis', arch), true));
}
