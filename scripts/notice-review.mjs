// Offline review rules shared by the guardrail and both packagers.
import { join } from 'node:path';
import { ROOT } from './lib.mjs';
import { hash, read, requireMatch, safeName, verified } from './notice-io.mjs';

export const REGISTRY = 'registry+https://github.com/rust-lang/crates.io-index';
export const NOTICES = 'THIRD-PARTY-NOTICES.txt';
export const SOURCE = 'ThirdParty/option-ext-0.2.0.crate';
export const LICENSE = 'ThirdParty/option-ext-LICENSE.txt';
export const COPYRIGHT = 'ThirdParty/COPYRIGHT-library.html';
export const FILES = [NOTICES, SOURCE, LICENSE, COPYRIGHT];
export const MPL_URL = 'https://static.crates.io/crates/option-ext/option-ext-0.2.0.crate';
export const readReview = () => JSON.parse(read(join(ROOT, 'scripts', 'notices.json')));
export const components = (review) => [...review.rust, ...review.ui, ...review.extra];

export function exactNames(actual, expected) {
  requireMatch(
    actual.length === expected.length &&
      new Set(actual).size === actual.length &&
      expected.every((name) => actual.includes(name)),
  );
}

export function checkInventory(expected, actual) {
  const key = ({ name, version }) => `${name}@${version}`;
  const licenses = new Map(expected.map((row) => [key(row), row.license]));
  requireMatch(licenses.size === expected.length);
  exactNames(actual.map(key), [...licenses.keys()]);
  for (const row of actual) requireMatch(row.license === licenses.get(key(row)));
}

function checkPackage(lock, expected, readPackage) {
  const { name, integrity } = expected;
  const pkg = lock.packages[`node_modules/${name}`];
  requireMatch(/^sha512-[\w+/]{86}==$/.test(integrity) && pkg.integrity === integrity);
  checkInventory([expected], [{ name, ...pkg }]);
  if (readPackage) checkInventory([expected], [readPackage(name)]);
}

export function checkUi(lock, expected, readPackage) {
  requireMatch(lock.lockfileVersion === 3);
  const prod = Object.entries(lock.packages).filter(([path, pkg]) => path && !pkg.dev);
  exactNames(
    prod.map(([path]) => path),
    expected.map(({ name }) => `node_modules/${name}`),
  );
  for (const row of expected) checkPackage(lock, row, readPackage);
}

export function checkDev(lock, dev, readPackage) {
  exactNames(
    dev.map((r) => r.name),
    ['vite', '@tauri-apps/cli'],
  );
  for (const row of dev) {
    requireMatch(lock.packages[`node_modules/${row.name}`].dev === true);
    checkPackage(lock, row, readPackage);
  }
}

const digest = (value) => requireMatch(typeof value === 'string' && /^[a-f0-9]{64}$/.test(value));

// Only the generated v4 lock grammar in this repository. Dependency strings
// can't declare package fields. Reject duplicate IDs and unfamiliar sources.
function lockedPackages(cargo) {
  const [header, ...entries] = cargo.toString().split(/^\[\[package\]\]\n/m);
  requireMatch(/^version = 4$/m.test(header));
  const packages = new Map();
  for (const entry of entries) {
    const match =
      /^name = "([\w-]+)"\nversion = "([\w.+-]+)"\n(?:source = "([^"\n]+)"\nchecksum = "([a-f0-9]{64})"\n)?(?:dependencies = \[\n(?: "[^"\n]+",\n)*\]\n)?\n?$/.exec(
        entry,
      );
    requireMatch(match);
    const [, name, version, source, checksum] = match;
    const key = `${name}@${version}`;
    requireMatch(!packages.has(key));
    packages.set(key, { name, version, source, checksum });
  }
  return packages;
}

function checkGrant({ name, license, selected }) {
  // Explicit choices for this inventory, including legacy slash alternatives.
  const choices = license.split(/\s+OR\s+|\s*\/\s*/);
  const grant =
    name === 'dunce'
      ? 'CC0-1.0'
      : name === 'brotli-decompressor'
        ? 'BSD-3-Clause'
        : choices.includes('MIT')
          ? 'MIT'
          : license;
  requireMatch(
    choices.includes(grant) &&
      grant === selected &&
      [
        'MIT',
        'Apache-2.0',
        'CC0-1.0',
        'Unicode-3.0',
        'BSD-3-Clause',
        'MPL-2.0',
        'Apache-2.0 AND MIT',
        'BSD-3-Clause AND MIT',
      ].includes(grant),
  );
}

export function checkReview(review, { cargo, npm, toolchain }) {
  const { locks, rust, ui, dev, blocks, files, plugins, tools, sdk, roots } = review;
  requireMatch(review.schema === 1 && rust.length === 139 && ui.length === 5);
  verified(cargo, locks.cargo);
  verified(npm, locks.npm);
  verified(toolchain, locks.toolchain);

  const packages = lockedPackages(cargo);
  const local = [...packages.values()].filter((row) => !row.source);
  exactNames(
    local.map((row) => row.name),
    ['yaw', 'yaw-core', 'yaw-windows'],
  );
  const version = local.find((r) => r.name === 'yaw').version;
  requireMatch(local.every((row) => row.version === version) && /^\d+\.\d+\.\d+$/.test(version));
  checkInventory(rust, rust);
  for (const { name, version } of rust) {
    requireMatch(packages.get(`${name}@${version}`)?.source === REGISTRY);
  }
  const lock = JSON.parse(npm);
  checkUi(lock, ui);
  checkDev(lock, dev);
  for (const row of [...rust, ...ui]) checkGrant(row);

  const used = new Set();
  for (const row of components(review)) {
    requireMatch(
      row.name &&
        row.version &&
        row.selected &&
        row.parts.length &&
        new Set(row.parts).size === row.parts.length,
    );
    for (const id of row.parts) {
      requireMatch(Object.hasOwn(blocks, id));
      used.add(id);
    }
  }
  exactNames([...used], Object.keys(blocks));
  for (const part of Object.values(blocks)) {
    safeName(part.path);
    digest(part.sha256);
    if (part.start !== undefined || part.end !== undefined)
      requireMatch(typeof part.start === 'string' && part.start && typeof part.end === 'string' && part.end);
  }
  exactNames(Object.keys(roots), ['alloc-stdlib', 'ts-rs', 'webview2-com', 'webview2-com-sys']);
  for (const { repository, revision } of Object.values(roots)) {
    digest(repository);
    requireMatch(/^[a-f0-9]{40}$/.test(revision));
  }
  exactNames(Object.keys(files), FILES);
  const lockHash = packages.get('option-ext@0.2.0').checksum;
  requireMatch(files[SOURCE] === lockHash && files[LICENSE] === blocks['option-ext'].sha256);
  requireMatch(
    tools.nsis.version === '3.13' &&
      tools.plugin.version === '0.6.1' &&
      sdk.version === '1.0.3800.47' &&
      sdk.license === blocks['sdk-license'].sha256 &&
      sdk.notice === blocks['sdk-notice'].sha256,
  );
  exactNames(Object.keys(sdk.loaders), ['x64', 'arm64']);
  for (const tool of [tools.nsis, tools.plugin]) {
    digest(tool.sha256);
    digest(tool.tree);
  }
  for (const pin of [
    review.wizard,
    sdk.sha256,
    ...Object.values(sdk.loaders),
    ...Object.values(plugins),
    ...Object.values(review.archives),
    ...Object.values(files),
  ])
    digest(pin);
  // The lockfiles alone cannot detect a replaced component, a lost nested
  // attribution, or a different choice of runtime helpers or embedded DLLs.
  requireMatch(
    hash(JSON.stringify(review)) === '979a4eda9614e8a857476eb0ebe154ba46b66731068c831fba29fdf7e125e1c3',
  );
  return { version, lockHash, lock };
}

export function selectBlock(bytes, { sha256, start, end }) {
  if (start === undefined && end === undefined) return verified(bytes, sha256);
  requireMatch(typeof start === 'string' && start && typeof end === 'string' && end);
  const first = bytes.indexOf(start);
  const last = bytes.indexOf(end);
  requireMatch(
    first >= 0 &&
      first === bytes.lastIndexOf(start) &&
      last >= first + Buffer.byteLength(start) &&
      last === bytes.lastIndexOf(end),
  );
  return verified(bytes.subarray(first, last + Buffer.byteLength(end)), sha256);
}

export function checkMpl({ version, lockHash, archive, license }, pins) {
  requireMatch(version === '0.2.0' && lockHash === pins.archive);
  verified(archive, pins.archive);
  verified(license, pins.license);
}

export function checkSdk(actual, pins) {
  requireMatch(actual.version === pins.version);
  verified(actual.archive, pins.sha256);
  verified(actual.license, pins.license);
  verified(actual.notice, pins.notice);
  for (const pair of [actual.loaders, actual.crate, actual.output]) {
    for (const arch of ['x64', 'arm64']) verified(pair[arch], pins.loaders[arch]);
  }
}
