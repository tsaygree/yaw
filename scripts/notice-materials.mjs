// Resolve only reviewed origins. The installer and YAW need none of these build inputs at runtime.
import { lstatSync, readdirSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { ARM64 } from './check-artifacts.mjs';
import { ROOT } from './lib.mjs';
import {
  directory,
  download,
  execute,
  fromArchive,
  hash,
  read,
  requireMatch,
  verified,
  walk,
} from './notice-io.mjs';
import {
  COPYRIGHT,
  checkDev,
  checkInventory,
  checkMpl,
  checkSdk,
  checkUi,
  components,
  exactNames,
  LICENSE,
  MPL_URL,
  NOTICES,
  REGISTRY,
  SOURCE,
  selectBlock,
} from './notice-review.mjs';
import { formatNotices, sourceInstructions } from './notice-text.mjs';

const TARGETS = { x64: 'x86_64-pc-windows-msvc', arm64: ARM64 };
const workspace = { yaw: 'src-tauri', 'yaw-core': 'crates/yaw-core', 'yaw-windows': 'crates/yaw-windows' };
const sdkBase = 'https://api.nuget.org/v3-flatcontainer/microsoft.web.webview2/1.0.3800.47/';
const tzUrl = 'https://data.iana.org/time-zones/releases/tzdata2026f.tar.gz';
const pluginUrl = 'https://static.crates.io/crates/nsis-plugin/nsis-plugin-0.1.2.crate';
const npm = join(ROOT, 'ui', 'node_modules');
const readJson = (path) => JSON.parse(read(path));

function inventory(target, expected, version) {
  const cargo = (...args) =>
    execute('cargo', ['--color', 'never', ...args, '--locked', '--features', 'custom-protocol']).toString();
  const tree = cargo(
    'tree',
    '-p',
    'yaw',
    '--target',
    target,
    '-e',
    'normal,no-proc-macro',
    '--prefix',
    'none',
    '--no-dedupe',
    '--format',
    '{p}|{l}|{lib}',
  );
  const md = JSON.parse(cargo('metadata', '--quiet', '--format-version', '1', '--filter-platform', target));
  requireMatch(resolve(md.target_directory) === join(ROOT, 'target') && resolve(md.workspace_root) === ROOT);
  const internal = [];
  const external = [];
  for (const line of new Set(tree.trimEnd().split(/\r?\n/))) {
    const [, name, v, path, license, lib] = /^([\w-]+) v([\w.+-]+)(?: \(([^|]+)\))?\|([^|]+)\|([^|]+)$/.exec(
      line,
    );
    const found = md.packages.filter((pkg) => pkg.name === name && pkg.version === v);
    const pkg = found[0];
    requireMatch(found.length === 1 && pkg.license === license && pkg.targets.some((t) => t.name === lib));
    const dir = directory(dirname(pkg.manifest_path));
    if (md.workspace_members.includes(pkg.id)) {
      requireMatch(
        Object.hasOwn(workspace, name) &&
          !pkg.source &&
          v === version &&
          dir === join(ROOT, workspace[name]) &&
          path === dir,
      );
      internal.push(pkg.id);
    } else {
      requireMatch(!path && pkg.source === REGISTRY && pkg.id.startsWith(`${REGISTRY}#`));
      external.push({ ...pkg, dir });
    }
  }
  exactNames(internal, md.workspace_members);
  requireMatch(internal.length === 3);
  checkInventory(expected, external);
  return external;
}

function rustPackages(review, version) {
  const compiler = execute('rustc', ['-vV']).toString().split(/\r?\n/);
  requireMatch(compiler.includes('release: 1.100.0') && compiler.includes(`host: ${TARGETS[process.arch]}`));
  const [native, cross] = Object.values(TARGETS).map((t) => inventory(t, review.rust, version));
  // These two reviewed trees are identical. Confirm that they use the same sources too.
  const ids = (rows) => rows.map((r) => JSON.stringify([r.id, r.manifest_path]));
  exactNames(ids(native), ids(cross));
  return new Map(native.map((r) => [r.name, r]));
}

async function crateMaterials({ rust, blocks, roots }, packages, material) {
  for (const { name, parts } of rust) {
    const { dir, repository } = packages.get(name);
    for (const id of parts) {
      const part = blocks[id];
      let bytes;
      if (part.path === 'upstream/LICENSE') {
        const pin = roots[name];
        const { git } = readJson(join(dir, '.cargo_vcs_info.json'));
        requireMatch(hash(repository) === pin.repository && git.sha1 === pin.revision && !git.dirty);
        const [, repo] = /^https:\/\/github\.com\/([\w-]+\/[\w-]+)(?:\.git)?\/?$/.exec(repository);
        bytes = await download(
          `https://raw.githubusercontent.com/${repo}/${pin.revision}/LICENSE`,
          part.sha256,
        );
      } else bytes = read(join(dir, part.path));
      // A shared text is still checked against every package's own copy.
      material[id] = selectBlock(bytes, part);
    }
  }
}

function uiMaterials(review, lock, material) {
  const installed = (name) => readJson(join(npm, name, 'package.json'));
  checkUi(lock, review.ui, installed);
  checkDev(lock, review.dev, installed);
  const actual = readJson(join(npm, '.package-lock.json'));
  checkUi(actual, review.ui);
  checkDev(actual, review.dev);
  const load = (name, id) => {
    const part = review.blocks[id];
    material[id] = selectBlock(read(join(npm, name, part.path)), part);
  };
  for (const { name, parts } of review.ui) for (const id of parts) load(name, id);
  load('@tauri-apps/api', 'tslib');
  load('vite', 'vite');
  requireMatch(!walk(join(ROOT, 'ui', 'dist')).some((name) => /\.map$/i.test(name)));
}

function rustLibrary(review, material) {
  const sysroot = execute('rustc', ['--print', 'sysroot']).toString().trim();
  const docs = join(sysroot, 'share', 'doc', 'rust');
  for (const [id, part] of Object.entries(review.blocks)) {
    if (part.path.startsWith('licenses/')) material[id] = selectBlock(read(join(docs, part.path)), part);
  }
  return verified(read(join(docs, 'COPYRIGHT-library.html')), review.files[COPYRIGHT]);
}

// Cargo 1.100 places the actual build script run alongside the compiler and lib
// fingerprints. Don't pick a loader by glob order or the newest timestamp.
function activeOutput(release, arch, version) {
  const base = directory(join(release, 'build', 'webview2-com-sys'));
  const runs = readdirSync(base)
    .map((name) => {
      requireMatch(/^[a-f0-9]{16}$/.test(name));
      return directory(join(base, name));
    })
    .filter((dir) => lstatSync(join(dir, 'run'), { throwIfNoEntry: false }));
  requireMatch(runs.length === 1);
  const dir = runs[0];
  const fingerprint = readJson(join(dir, 'fingerprint', 'run-build-script-build-script-build.json'));
  requireMatch(fingerprint.local.some((entry) => entry.Precalculated === version));
  const output = directory(join(dir, 'out'));
  requireMatch(
    resolve(
      read(join(dir, 'run', 'root-output'))
        .toString()
        .trim(),
    ) === output,
  );
  const links = read(join(dir, 'run', 'stdout'))
    .toString()
    .split(/\r?\n/)
    .filter((l) => l.includes('rustc-link-search'));
  const prefix = 'cargo:rustc-link-search=native=';
  requireMatch(
    links.length === 1 &&
      links[0].startsWith(prefix) &&
      resolve(links[0].slice(prefix.length)) === join(output, arch),
  );
  return output;
}

async function sdkMaterials({ sdk, blocks }, pkg, { stage, release, arch }, material) {
  const version = '1.0.3800.47';
  const archive = await download(`${sdkBase}microsoft.web.webview2.${version}.nupkg`, sdk.sha256);
  const pair = (get) =>
    Object.fromEntries(Object.keys(TARGETS).map((cpu) => [cpu, get(`${cpu}/WebView2LoaderStatic.lib`)]));
  const output = activeOutput(release, arch, pkg.version);
  fromArchive(stage, archive, sdk.sha256, (get) => {
    const license = get(blocks['sdk-license'].path);
    const notice = get(blocks['sdk-notice'].path);
    checkSdk(
      {
        version,
        archive,
        license,
        notice,
        loaders: pair((file) => get(`build/native/${file}`)),
        crate: pair((file) => read(join(pkg.dir, file))),
        output: pair((file) => read(join(output, file))),
      },
      sdk,
    );
    material['sdk-license'] = license;
    material['sdk-notice'] = notice;
  });
}

async function coveredSource({ files }, pkg, stage, lockHash) {
  const archive = await download(MPL_URL, lockHash);
  const license = fromArchive(stage, archive, lockHash, (get) => {
    // Compare the published source with the crate Cargo actually used, including
    // the manifest. A changed checkout needs its own corresponding source.
    const names = walk(pkg.dir).filter((n) => n !== '.cargo-ok');
    exactNames(names, [
      '.cargo_vcs_info.json',
      '.gitignore',
      'Cargo.toml',
      'Cargo.toml.orig',
      'LICENSE.txt',
      'README.md',
      'src/impl.rs',
      'src/lib.rs',
    ]);
    for (const name of names) requireMatch(get(`option-ext-0.2.0/${name}`).equals(read(join(pkg.dir, name))));
    return get('option-ext-0.2.0/LICENSE.txt');
  });
  checkMpl(
    { version: pkg.version, lockHash, archive, license },
    { archive: files[SOURCE], license: files[LICENSE] },
  );
  return { [SOURCE]: archive, [LICENSE]: license };
}

export async function generate(review, { version, lock, lockHash }, paths) {
  const { stage, nsis, plugin } = paths;
  const { blocks, archives } = review;
  const material = {};
  const packages = rustPackages(review, version);
  const page = rustLibrary(review, material);
  uiMaterials(review, lock, material);
  await crateMaterials(review, packages, material);
  requireMatch(
    read(join(packages.get('jiff-tzdb').dir, 'tzname.rs'))
      .toString()
      .startsWith('pub(super) static VERSION: &str = "2026f";'),
  );
  await sdkMaterials(review, packages.get('webview2-com-sys'), paths, material);
  const source = await coveredSource(review, packages.get('option-ext'), stage, lockHash);
  for (const [id, url, pin] of [
    ['iana', tzUrl, archives.iana],
    ['nsis-plugin', pluginUrl, archives.nsisPlugin],
  ]) {
    const archive = await download(url, pin);
    material[id] = fromArchive(stage, archive, pin, (get) => selectBlock(get(blocks[id].path), blocks[id]));
  }
  material.nsis = selectBlock(read(join(nsis, 'COPYING')), blocks.nsis);
  material.plugin = selectBlock(read(join(plugin, 'LICENSE_MIT')), blocks.plugin);
  exactNames(Object.keys(material), Object.keys(blocks));
  const text = formatNotices(components(review), material, sourceInstructions(lockHash));
  return { ...source, [COPYRIGHT]: page, [NOTICES]: verified(text, review.files[NOTICES]) };
}
