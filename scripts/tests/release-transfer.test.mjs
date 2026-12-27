// Behavioral tests for the inline Node transfer steps in .github/workflows/release.yml.
import assert from 'node:assert/strict';
import * as crypto from 'node:crypto';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import vm from 'node:vm';
import { ROOT } from '../lib.mjs';

const sha256 = (buf) => crypto.createHash('sha256').update(buf).digest('hex');

const TAG = 'v1.2.3';
const X64_NAME = 'YAW_1.2.3_x64-setup.exe';
const ARM64_NAME = 'YAW_1.2.3_arm64-setup.exe';
const X64_BYTES = Buffer.from([0x4d, 0x5a, 0x90, 0x00, 0x78, 0x36, 0x34, 0x01]);
const ARM64_BYTES = Buffer.from([0x4d, 0x5a, 0x90, 0x00, 0x61, 0x72, 0x6d, 0x36, 0x34, 0x02]);
const X64_SHA = sha256(X64_BYTES);
const ARM64_SHA = sha256(ARM64_BYTES);
const MANIFEST_TEXT = `${X64_SHA}  ${X64_NAME}\n${ARM64_SHA}  ${ARM64_NAME}\n`;
const MANIFEST_BYTES = Buffer.from(MANIFEST_TEXT, 'ascii');
const MANIFEST_SHA = sha256(MANIFEST_BYTES);
const COMMIT = 'a'.repeat(40);
const RUN_ID = '12345';
const ATTEMPT = '2';
const X64_ID = '101';
const ARM64_ID = '102';
const REPO = 'tsaygree/yaw';
const GH_OUTPUT = '/github/output';
const GH_TOKEN = 'test-release-token';
const X64_NSIS = 'target/release/bundle/nsis';
const ARM64_NSIS = 'target/aarch64-pc-windows-msvc/release/bundle/nsis';

const validBuildX64 = (overrides = {}) => ({
  file: X64_NAME,
  sha256: X64_SHA,
  run_id: RUN_ID,
  attempt: ATTEMPT,
  commit: COMMIT,
  artifact_id: X64_ID,
  artifact_digest: X64_SHA,
  ...overrides,
});

const validBuildArm64 = (overrides = {}) => ({
  file: ARM64_NAME,
  sha256: ARM64_SHA,
  run_id: RUN_ID,
  attempt: ATTEMPT,
  commit: COMMIT,
  artifact_id: ARM64_ID,
  artifact_digest: ARM64_SHA,
  ...overrides,
});

const validAttest = (overrides = {}) => ({
  manifest_sha256: MANIFEST_SHA,
  run_id: RUN_ID,
  attempt: ATTEMPT,
  commit: COMMIT,
  ...overrides,
});

/** Read a literal `run: |` block by job ID and step ID from the actual release.yml. */
function readStepScript(jobId, stepId) {
  const text = readFileSync(join(ROOT, '.github', 'workflows', 'release.yml'), 'utf8');
  const lines = text.split(/\r?\n/);
  const jobsIdx = lines.findIndex((l) => /^jobs:\s*(?:#.*)?$/.test(l));
  if (jobsIdx < 0) return null;
  const jobRe = new RegExp(`^ {2}${jobId}:\\s*(?:#.*)?$`);
  const jobStart = lines.findIndex((l, i) => i > jobsIdx && jobRe.test(l));
  if (jobStart < 0) return null;
  let jobEnd = lines.length;
  for (let i = jobStart + 1; i < lines.length; i++) {
    if (/^ {0,2}[^\s#]/.test(lines[i])) {
      jobEnd = i;
      break;
    }
  }
  const jobLines = lines.slice(jobStart + 1, jobEnd);
  const stepsIdx = jobLines.findIndex((l) => /^ {4}steps:\s*(?:#.*)?$/.test(l));
  if (stepsIdx < 0) return null;
  let stepsEnd = jobLines.length;
  for (let i = stepsIdx + 1; i < jobLines.length; i++) {
    if (/^ {0,4}[^\s#]/.test(jobLines[i])) {
      stepsEnd = i;
      break;
    }
  }
  const chunks = [];
  for (let i = stepsIdx + 1; i < stepsEnd; i++) {
    const l = jobLines[i];
    if (l.startsWith('      - ')) chunks.push([l.replace(/^ {6}- /, '        ')]);
    else if (chunks.length) chunks.at(-1).push(l);
  }
  const step = chunks.find((chunk) =>
    chunk.some((l) => {
      const m = l.match(/^ {8}id:\s*(.+?)\s*(?:#.*)?$/);
      if (!m) return false;
      const val = m[1].replace(/^(["'])(.*)\1$/, '$2');
      return val === stepId;
    }),
  );
  if (!step) return null;
  const runIdx = step.findIndex((l) => /^ {8}run:\s*\|(?:\s+#.*)?$/.test(l));
  if (runIdx < 0) return null;
  let contentIndent;
  const body = [];
  for (let i = runIdx + 1; i < step.length; i++) {
    const l = step[i];
    if (!l.trim()) {
      body.push('');
      continue;
    }
    const ind = l.length - l.trimStart().length;
    if (contentIndent === undefined) {
      if (ind <= 8) return null;
      contentIndent = ind;
    }
    if (ind < contentIndent) break;
    body.push(l.slice(contentIndent));
  }
  while (body.length && body.at(-1) === '') body.pop();
  return body.length ? body.join('\n') : null;
}

/** Case-sensitive in-memory virtual filesystem exposing only the specified synchronous fs API. */
function createVirtualFs({ files = {}, dirs = [], links = {} } = {}) {
  const norm = (raw) => {
    const s = String(raw).replaceAll('\\', '/');
    const abs = s.startsWith('/');
    const parts = [];
    for (const seg of s.split('/')) {
      if (!seg || seg === '.') continue;
      if (seg === '..') {
        if (!parts.length) throw Object.assign(new Error('invalid path'), { code: 'ENOENT' });
        parts.pop();
      } else {
        parts.push(seg);
      }
    }
    return abs ? `/${parts.join('/')}` : parts.join('/');
  };

  const parentOf = (p) => {
    if (p === '' || p === '/') return p;
    const idx = p.lastIndexOf('/');
    if (idx < 0) return '';
    return idx === 0 ? '/' : p.slice(0, idx);
  };

  const dirSet = new Set(['', '/', '/github']);
  const fileMap = new Map();
  const linkMap = new Map();

  const ensureParents = (p) => {
    let cur = parentOf(p);
    while (cur !== '' && cur !== '/' && !dirSet.has(cur)) {
      dirSet.add(cur);
      cur = parentOf(cur);
    }
  };

  for (const d of dirs) {
    const p = norm(d);
    ensureParents(p);
    dirSet.add(p);
  }
  for (const [k, v] of Object.entries(files)) {
    const p = norm(k);
    ensureParents(p);
    fileMap.set(p, Buffer.isBuffer(v) ? Buffer.from(v) : Buffer.from(String(v), 'utf8'));
  }
  for (const [k, target] of Object.entries(links)) {
    const p = norm(k);
    ensureParents(p);
    linkMap.set(p, norm(target));
  }

  const enoent = (p) => Object.assign(new Error(`ENOENT: ${p}`), { code: 'ENOENT' });
  const eexist = (p) => Object.assign(new Error(`EEXIST: ${p}`), { code: 'EEXIST' });
  const enotdir = (p) => Object.assign(new Error(`ENOTDIR: ${p}`), { code: 'ENOTDIR' });
  const eisdir = (p) => Object.assign(new Error(`EISDIR: ${p}`), { code: 'EISDIR' });

  const resolvePath = (raw, followFinal) => {
    let cur = norm(raw);
    for (let depth = 0; depth < 16; depth++) {
      const abs = cur.startsWith('/');
      const segs = cur.split('/').filter(Boolean);
      let built = abs ? '/' : '';
      let redirected = false;
      for (let i = 0; i < segs.length; i++) {
        built = built === '' ? segs[i] : built === '/' ? `/${segs[i]}` : `${built}/${segs[i]}`;
        const isLast = i === segs.length - 1;
        if ((!isLast || followFinal) && linkMap.has(built)) {
          const rest = segs.slice(i + 1);
          const target = linkMap.get(built);
          cur = rest.length ? norm(`${target}/${rest.join('/')}`) : target;
          redirected = true;
          break;
        }
      }
      if (!redirected) return cur;
    }
    throw Object.assign(new Error('ELOOP'), { code: 'ELOOP' });
  };

  const makeStat = (kind, size = 0) => ({
    isFile: () => kind === 'file',
    isDirectory: () => kind === 'dir',
    isSymbolicLink: () => kind === 'link',
    size,
  });

  const api = {
    lstatSync(p, options) {
      const target = resolvePath(p, false);
      if (linkMap.has(target)) return makeStat('link', 0);
      if (fileMap.has(target)) return makeStat('file', fileMap.get(target).length);
      if (dirSet.has(target)) return makeStat('dir', 0);
      if (options?.throwIfNoEntry === false) return undefined;
      throw enoent(target);
    },
    readdirSync(p, options) {
      const target = resolvePath(p, true);
      if (fileMap.has(target)) throw enotdir(target);
      if (!dirSet.has(target)) throw enoent(target);
      const entries = new Map();
      const collect = (path, kind) => {
        if (path === '' || path === '/' || path === target) return;
        if (parentOf(path) === target) {
          const name = path.includes('/') ? path.slice(path.lastIndexOf('/') + 1) : path;
          entries.set(name, kind);
        }
      };
      for (const d of dirSet) collect(d, 'dir');
      for (const f of fileMap.keys()) collect(f, 'file');
      for (const l of linkMap.keys()) collect(l, 'link');
      const names = [...entries.keys()].sort();
      if (options && typeof options === 'object' && options.withFileTypes) {
        return names.map((name) => {
          const kind = entries.get(name);
          return {
            name,
            isFile: () => kind === 'file',
            isDirectory: () => kind === 'dir',
            isSymbolicLink: () => kind === 'link',
          };
        });
      }
      return names;
    },
    readFileSync(p, options) {
      const target = resolvePath(p, true);
      if (dirSet.has(target)) throw eisdir(target);
      if (!fileMap.has(target)) throw enoent(target);
      const buf = Buffer.from(fileMap.get(target));
      const enc = typeof options === 'string' ? options : options?.encoding;
      return enc ? buf.toString(enc) : buf;
    },
    writeFileSync(p, data, options) {
      const target = resolvePath(p, false);
      const flag = typeof options === 'object' ? options?.flag : undefined;
      if (
        (flag === 'wx' || flag === 'wx+') &&
        (fileMap.has(target) || dirSet.has(target) || linkMap.has(target))
      ) {
        throw eexist(target);
      }
      if (dirSet.has(target)) throw eisdir(target);
      if (!dirSet.has(parentOf(target))) throw enoent(target);
      const enc = typeof options === 'string' ? options : (options?.encoding ?? 'utf8');
      const buf = Buffer.isBuffer(data) ? Buffer.from(data) : Buffer.from(String(data), enc);
      fileMap.set(target, buf);
    },
    appendFileSync(p, data, options) {
      const target = resolvePath(p, true);
      if (dirSet.has(target)) throw eisdir(target);
      if (!dirSet.has(parentOf(target))) throw enoent(target);
      const enc = typeof options === 'string' ? options : (options?.encoding ?? 'utf8');
      const chunk = Buffer.isBuffer(data) ? Buffer.from(data) : Buffer.from(String(data), enc);
      const prev = fileMap.get(target) ?? Buffer.alloc(0);
      fileMap.set(target, Buffer.concat([prev, chunk]));
    },
    mkdirSync(p, options) {
      const target = resolvePath(p, false);
      if (options?.recursive) {
        if (fileMap.has(target) || linkMap.has(target)) throw eexist(target);
        ensureParents(target);
        dirSet.add(target);
        return;
      }
      if (dirSet.has(target) || fileMap.has(target) || linkMap.has(target)) throw eexist(target);
      if (!dirSet.has(parentOf(target))) throw enoent(target);
      dirSet.add(target);
    },
  };

  return {
    api,
    hasFile: (p) => fileMap.has(norm(p)),
    hasDir: (p) => dirSet.has(norm(p)),
    readBytes: (p) => (fileMap.has(norm(p)) ? Buffer.from(fileMap.get(norm(p))) : undefined),
    readText: (p) => (fileMap.has(norm(p)) ? fileMap.get(norm(p)).toString('utf8') : undefined),
  };
}

function parseGithubOutput(text) {
  if (!text) return {};
  assert.ok(!text.includes('\r'), 'GITHUB_OUTPUT uses LF only');
  assert.ok(text.endsWith('\n'), 'GITHUB_OUTPUT ends with LF');
  const out = {};
  for (const line of text.slice(0, -1).split('\n')) {
    const eq = line.indexOf('=');
    assert.ok(eq > 0, `single-line output entry: ${JSON.stringify(line)}`);
    const key = line.slice(0, eq);
    const val = line.slice(eq + 1);
    assert.ok(!Object.hasOwn(out, key), `duplicate output key ${key}`);
    out[key] = val;
  }
  return out;
}

function runInlineJs(code, { env, fsFacade, execFileSync, filename = 'inline-step.js' }) {
  const sandboxRequire = (mod) => {
    if (mod === 'node:fs') return fsFacade.api;
    if (mod === 'node:crypto') return crypto;
    if (mod === 'node:assert/strict') return assert;
    if (mod === 'node:child_process' && execFileSync) return Object.freeze({ execFileSync });
    throw new Error(`disallowed require: ${mod}`);
  };
  const ctx = vm.createContext({
    Buffer,
    process: Object.freeze({ env: Object.freeze({ ...env }) }),
    __require: sandboxRequire,
  });
  vm.runInContext(
    `(function(require, module, exports) {\n${code}\n})(__require, { exports: {} }, {});`,
    ctx,
    { filename, timeout: 2000 },
  );
}

/** Shared negative bind cases for both attest.bind (case 5) and draft.bind (case 6). */
function sharedBindNegatives() {
  const baseEnv = () => ({
    GITHUB_REF_NAME: TAG,
    GITHUB_RUN_ID: RUN_ID,
    GITHUB_RUN_ATTEMPT: ATTEMPT,
    GITHUB_SHA: COMMIT,
    GITHUB_OUTPUT: GH_OUTPUT,
    BUILD_X64: JSON.stringify(validBuildX64()),
    BUILD_ARM64: JSON.stringify(validBuildArm64()),
  });
  const withX64 = (overrides) => ({ ...baseEnv(), BUILD_X64: JSON.stringify(validBuildX64(overrides)) });
  const withArm64 = (overrides) => ({
    ...baseEnv(),
    BUILD_ARM64: JSON.stringify(validBuildArm64(overrides)),
  });

  const missingKeyX64 = validBuildX64();
  delete missingKeyX64.sha256;
  const missingKeyArm64 = validBuildArm64();
  delete missingKeyArm64.artifact_id;

  const cases = [
    [
      'absent BUILD_X64',
      (() => {
        const e = baseEnv();
        delete e.BUILD_X64;
        return e;
      })(),
    ],
    [
      'absent BUILD_ARM64',
      (() => {
        const e = baseEnv();
        delete e.BUILD_ARM64;
        return e;
      })(),
    ],
    ['malformed BUILD_X64 JSON', { ...baseEnv(), BUILD_X64: '{bad' }],
    ['malformed BUILD_ARM64 JSON', { ...baseEnv(), BUILD_ARM64: 'null' }],
    ['array BUILD_X64 JSON', { ...baseEnv(), BUILD_X64: '[]' }],
    ['missing sha256 key on x64', { ...baseEnv(), BUILD_X64: JSON.stringify(missingKeyX64) }],
    ['missing artifact_id key on arm64', { ...baseEnv(), BUILD_ARM64: JSON.stringify(missingKeyArm64) }],
    ['empty artifact_id on x64', withX64({ artifact_id: '' })],
    ['duplicate artifact_id', withArm64({ artifact_id: X64_ID })],
    ['numeric artifact_id on x64', withX64({ artifact_id: 101 })],
    ['comma-list artifact_id on arm64', withArm64({ artifact_id: '101,102' })],
    ['partial numeric artifact_id on x64', withX64({ artifact_id: '101abc' })],
    ['zero artifact_id on arm64', withArm64({ artifact_id: '0' })],
    ['leading-zero artifact_id on x64', withX64({ artifact_id: '0101' })],
    ['whitespace artifact_id on arm64', withArm64({ artifact_id: ' 102' })],
    ['newline artifact_id on x64', withX64({ artifact_id: '101\n' })],
    ['unsafe integer artifact_id on arm64', withArm64({ artifact_id: '9007199254740992' })],
    ['stale run_id on x64', withX64({ run_id: '12344' })],
    ['stale run_id on arm64', withArm64({ run_id: '99999' })],
    ['stale attempt on x64', withX64({ attempt: '1' })],
    ['stale attempt on arm64', withArm64({ attempt: '3' })],
    ['wrong commit on x64', withX64({ commit: 'b'.repeat(40) })],
    ['wrong commit on arm64', withArm64({ commit: 'c'.repeat(40) })],
    ['malformed current tag leading zero', { ...baseEnv(), GITHUB_REF_NAME: 'v01.2.3' }],
    ['malformed current tag newline', { ...baseEnv(), GITHUB_REF_NAME: `${TAG}\n` }],
    ['malformed current tag prerelease', { ...baseEnv(), GITHUB_REF_NAME: 'v1.2.3-rc.1' }],
    ['malformed current SHA uppercase', { ...baseEnv(), GITHUB_SHA: 'A'.repeat(40) }],
    ['malformed current SHA short', { ...baseEnv(), GITHUB_SHA: 'a'.repeat(39) }],
    ['malformed current run_id leading zero', { ...baseEnv(), GITHUB_RUN_ID: '012345' }],
    ['malformed current attempt zero', { ...baseEnv(), GITHUB_RUN_ATTEMPT: '0' }],
    ['wrong x64 filename', withX64({ file: 'YAW_1.2.4_x64-setup.exe' })],
    ['wrong arm64 filename case', withArm64({ file: 'yaw_1.2.3_arm64-setup.exe' })],
    [
      'swapped build records',
      {
        ...baseEnv(),
        BUILD_X64: JSON.stringify(validBuildArm64()),
        BUILD_ARM64: JSON.stringify(validBuildX64()),
      },
    ],
    ['invalid hex digest on x64', withX64({ sha256: 'g'.repeat(64), artifact_digest: 'g'.repeat(64) })],
    ['short digest on arm64', withArm64({ sha256: 'a'.repeat(63), artifact_digest: 'a'.repeat(63) })],
    ['long digest on x64', withX64({ sha256: 'a'.repeat(65), artifact_digest: 'a'.repeat(65) })],
    [
      'uppercase digest on arm64',
      withArm64({ sha256: ARM64_SHA.toUpperCase(), artifact_digest: ARM64_SHA.toUpperCase() }),
    ],
    [
      'prefixed sha256 on x64',
      withX64({ sha256: `sha256:${X64_SHA}`, artifact_digest: `sha256:${X64_SHA}` }),
    ],
    ['prefixed artifact_digest on arm64', withArm64({ artifact_digest: `sha256:${ARM64_SHA}` })],
    ['trailing newline digest on x64', withX64({ sha256: `${X64_SHA}\n`, artifact_digest: `${X64_SHA}\n` })],
    ['hash vs upload digest mismatch on x64', withX64({ artifact_digest: ARM64_SHA })],
    ['hash vs upload digest mismatch on arm64', withArm64({ artifact_digest: X64_SHA })],
    ['identical hashes for both targets', withArm64({ sha256: X64_SHA, artifact_digest: X64_SHA })],
  ];
  return cases;
}

const EXPECTED_CREATE_ARGV = [
  'release',
  'create',
  TAG,
  `x64/${X64_NAME}`,
  `arm64/${ARM64_NAME}`,
  'SHA256SUMS.txt',
  '--repo',
  REPO,
  '--verify-tag',
  '--draft',
  '--title',
  `YAW ${TAG}`,
  '--notes',
  'Unsigned installers. Maintainer review required before publication.',
];

function validDraftAssets() {
  return [
    { name: X64_NAME, state: 'uploaded', size: X64_BYTES.length, digest: `sha256:${X64_SHA}` },
    { name: ARM64_NAME, state: 'uploaded', size: ARM64_BYTES.length, digest: `sha256:${ARM64_SHA}` },
    {
      name: 'SHA256SUMS.txt',
      state: 'uploaded',
      size: MANIFEST_BYTES.length,
      digest: `sha256:${MANIFEST_SHA}`,
    },
  ];
}

function createGhMock(scenario, fsFacade) {
  const calls = [];
  const violations = [];
  let phase = 'pre';
  let snapshotAtCreate = null;

  const execFileSync = (cmd, argv, options) => {
    const args = Array.isArray(argv) ? [...argv] : [];
    const call = { phase, cmd, argv: args, options: options ? { ...options } : options };
    calls.push(call);

    if (cmd !== 'gh') {
      violations.push(`unexpected executable: ${cmd}`);
      throw new Error(`harness violation: executable ${cmd}`);
    }
    if (!Array.isArray(argv) || !argv.every((a) => typeof a === 'string')) {
      violations.push('argv must be string array');
      throw new Error('harness violation: argv');
    }
    if (!options || typeof options !== 'object') {
      violations.push('missing options');
      throw new Error('harness violation: options');
    }
    if (options.shell) {
      violations.push('shell mode forbidden');
      throw new Error('harness violation: shell');
    }
    if (options.encoding !== 'utf8' && options.encoding !== 'utf-8') {
      violations.push(`unexpected encoding: ${options.encoding}`);
      throw new Error('harness violation: encoding');
    }
    if (options.stdio !== 'pipe') {
      violations.push(`unexpected stdio: ${String(options.stdio)}`);
      throw new Error('harness violation: stdio');
    }
    const isPaginated = args.includes('--paginate');
    if (
      (isPaginated || options.maxBuffer !== undefined) &&
      (typeof options.maxBuffer !== 'number' ||
        !Number.isSafeInteger(options.maxBuffer) ||
        options.maxBuffer < 1024 * 1024 ||
        options.maxBuffer > 128 * 1024 * 1024)
    ) {
      violations.push(`unexpected maxBuffer: ${String(options.maxBuffer)}`);
      throw new Error('harness violation: maxBuffer');
    }

    const reply = (handler, fallbackLabel) => {
      if (handler === undefined) {
        violations.push(`missing fixture response for ${fallbackLabel}`);
        throw new Error(`harness violation: missing response ${fallbackLabel}`);
      }
      const val = typeof handler === 'function' ? handler(args, phase) : handler;
      return typeof val === 'string' ? val : JSON.stringify(val);
    };

    if (args.length === 2 && args[0] === 'api' && args[1] === `repos/${REPO}/git/ref/tags/${TAG}`) {
      return reply(phase === 'pre' ? scenario.preRef : (scenario.postRef ?? scenario.preRef), `${phase} ref`);
    }
    if (args.length === 2 && args[0] === 'api') {
      const m = args[1].match(new RegExp(`^repos/${REPO}/git/tags/([0-9a-f]{40})$`));
      if (m) {
        const tagFn = phase === 'pre' ? scenario.preTag : (scenario.postTag ?? scenario.preTag);
        return reply(tagFn ? () => tagFn(m[1], phase) : undefined, `${phase} tag ${m[1]}`);
      }
    }
    if (
      args.length === 4 &&
      args[0] === 'api' &&
      ((args[1] === '--paginate' && args[2] === '--slurp') ||
        (args[1] === '--slurp' && args[2] === '--paginate')) &&
      args[3] === `repos/${REPO}/releases?per_page=100`
    ) {
      return reply(phase === 'pre' ? scenario.preReleases : scenario.postReleases, `${phase} releases`);
    }
    if (args.length === EXPECTED_CREATE_ARGV.length && args.every((a, i) => a === EXPECTED_CREATE_ARGV[i])) {
      if (phase === 'post') {
        violations.push('duplicate release create attempted');
        throw new Error('harness violation: duplicate create');
      }
      snapshotAtCreate = {
        x64: fsFacade.readBytes(`x64/${X64_NAME}`),
        arm64: fsFacade.readBytes(`arm64/${ARM64_NAME}`),
        manifest: fsFacade.readBytes('SHA256SUMS.txt'),
      };
      phase = 'post';
      if (scenario.onCreate) return reply(scenario.onCreate, 'create');
      return 'https://github.com/tsaygree/yaw/releases/tag/untagged-000000\n';
    }

    violations.push(`unrecognized gh argv: ${JSON.stringify(args)}`);
    throw new Error(`harness violation: unrecognized argv ${JSON.stringify(args)}`);
  };

  return {
    execFileSync,
    calls,
    violations,
    getSnapshotAtCreate: () => snapshotAtCreate,
  };
}

function validDraftEnv(overrides = {}) {
  return {
    GITHUB_JOB: 'draft',
    GITHUB_REPOSITORY: REPO,
    GITHUB_REF_NAME: TAG,
    GITHUB_RUN_ID: RUN_ID,
    GITHUB_RUN_ATTEMPT: ATTEMPT,
    GITHUB_SHA: COMMIT,
    BUILD_X64: JSON.stringify(validBuildX64()),
    BUILD_ARM64: JSON.stringify(validBuildArm64()),
    ATTEST: JSON.stringify(validAttest()),
    GH_TOKEN,
    ...overrides,
  };
}

function validDraftFs(overrides = {}) {
  return createVirtualFs({
    dirs: ['x64', 'arm64'],
    files: {
      [`x64/${X64_NAME}`]: X64_BYTES,
      [`arm64/${ARM64_NAME}`]: ARM64_BYTES,
    },
    ...overrides,
  });
}

test('tag builds select only their exact verified setup', () => {
  const selectX64 = readStepScript('build_x64', 'select');
  assert.ok(selectX64, 'missing build_x64.select');
  const selectArm64 = readStepScript('build_arm64', 'select');
  assert.ok(selectArm64, 'missing build_arm64.select');

  const targets = [
    {
      job: 'build_x64',
      script: selectX64,
      arch: 'x64',
      nsis: X64_NSIS,
      name: X64_NAME,
      bytes: X64_BYTES,
      sha: X64_SHA,
    },
    {
      job: 'build_arm64',
      script: selectArm64,
      arch: 'arm64',
      nsis: ARM64_NSIS,
      name: ARM64_NAME,
      bytes: ARM64_BYTES,
      sha: ARM64_SHA,
    },
  ];

  // Positive cases: exact setup plus nearby unrelated non-setup file.
  for (const t of targets) {
    const fsFacade = createVirtualFs({
      files: {
        [`${t.nsis}/${t.name}`]: t.bytes,
        [`${t.nsis}/installer.nsi`]: 'unrelated build artifact',
      },
    });
    runInlineJs(t.script, {
      env: {
        ARCH: t.arch,
        NSIS: t.nsis,
        GITHUB_JOB: t.job,
        GITHUB_REF_NAME: TAG,
        GITHUB_RUN_ID: RUN_ID,
        GITHUB_RUN_ATTEMPT: ATTEMPT,
        GITHUB_SHA: COMMIT,
        GITHUB_OUTPUT: GH_OUTPUT,
      },
      fsFacade,
      filename: `${t.job}.select.js`,
    });
    assert.deepEqual(parseGithubOutput(fsFacade.readText(GH_OUTPUT)), {
      file: t.name,
      path: `${t.nsis}/${t.name}`,
      sha256: t.sha,
      run_id: RUN_ID,
      attempt: ATTEMPT,
      commit: COMMIT,
    });
  }

  // Negative cases: reject invalid candidates or metadata without writing outputs.
  const baseEnv = (t, overrides = {}) => ({
    ARCH: t.arch,
    NSIS: t.nsis,
    GITHUB_JOB: t.job,
    GITHUB_REF_NAME: TAG,
    GITHUB_RUN_ID: RUN_ID,
    GITHUB_RUN_ATTEMPT: ATTEMPT,
    GITHUB_SHA: COMMIT,
    GITHUB_OUTPUT: GH_OUTPUT,
    ...overrides,
  });

  const negatives = [
    [
      'missing setup file',
      targets[0],
      createVirtualFs({ files: { [`${X64_NSIS}/notes.txt`]: 'not a setup' } }),
      baseEnv(targets[0]),
    ],
    [
      'wrong case basename',
      targets[0],
      createVirtualFs({ files: { [`${X64_NSIS}/yaw_1.2.3_x64-setup.exe`]: X64_BYTES } }),
      baseEnv(targets[0]),
    ],
    [
      'wrong case suffix',
      targets[1],
      createVirtualFs({ files: { [`${ARM64_NSIS}/YAW_1.2.3_arm64-SETUP.EXE`]: ARM64_BYTES } }),
      baseEnv(targets[1]),
    ],
    [
      'wrong version',
      targets[0],
      createVirtualFs({ files: { [`${X64_NSIS}/YAW_1.2.4_x64-setup.exe`]: X64_BYTES } }),
      baseEnv(targets[0]),
    ],
    [
      'wrong arch',
      targets[0],
      createVirtualFs({ files: { [`${X64_NSIS}/${ARM64_NAME}`]: X64_BYTES } }),
      baseEnv(targets[0]),
    ],
    [
      'multiple setup candidates (case-insensitive)',
      targets[0],
      createVirtualFs({
        files: {
          [`${X64_NSIS}/${X64_NAME}`]: X64_BYTES,
          [`${X64_NSIS}/extra-SETUP.EXE`]: ARM64_BYTES,
        },
      }),
      baseEnv(targets[0]),
    ],
    [
      'empty setup file',
      targets[1],
      createVirtualFs({ files: { [`${ARM64_NSIS}/${ARM64_NAME}`]: Buffer.alloc(0) } }),
      baseEnv(targets[1]),
    ],
    [
      'directory in place of setup file',
      targets[0],
      createVirtualFs({ dirs: [`${X64_NSIS}/${X64_NAME}`] }),
      baseEnv(targets[0]),
    ],
    [
      'symlink in place of setup file',
      targets[0],
      createVirtualFs({
        files: { 'outside/real.exe': X64_BYTES },
        links: { [`${X64_NSIS}/${X64_NAME}`]: 'outside/real.exe' },
      }),
      baseEnv(targets[0]),
    ],
    [
      'malformed tag leading zero',
      targets[0],
      createVirtualFs({ files: { [`${X64_NSIS}/${X64_NAME}`]: X64_BYTES } }),
      baseEnv(targets[0], { GITHUB_REF_NAME: 'v01.2.3' }),
    ],
    [
      'malformed tag trailing newline',
      targets[1],
      createVirtualFs({ files: { [`${ARM64_NSIS}/${ARM64_NAME}`]: ARM64_BYTES } }),
      baseEnv(targets[1], { GITHUB_REF_NAME: `${TAG}\n` }),
    ],
    [
      'missing GITHUB_RUN_ATTEMPT',
      targets[0],
      createVirtualFs({ files: { [`${X64_NSIS}/${X64_NAME}`]: X64_BYTES } }),
      (() => {
        const e = baseEnv(targets[0]);
        delete e.GITHUB_RUN_ATTEMPT;
        return e;
      })(),
    ],
  ];

  for (const [label, t, fsFacade, env] of negatives) {
    assert.throws(() => runInlineJs(t.script, { env, fsFacade, filename: `${t.job}.select.js` }), label);
    assert.equal(fsFacade.hasFile(GH_OUTPUT), false, `${label}: no output written`);
  }
});

test('attestation binds exactly two current installer subjects', () => {
  const attestBind = readStepScript('attest', 'bind');
  assert.ok(attestBind, 'missing attest.bind');

  // Positive case: writes exact SHA256SUMS.txt and four outputs.
  const fsOk = createVirtualFs();
  runInlineJs(attestBind, {
    env: {
      GITHUB_JOB: 'attest',
      GITHUB_REF_NAME: TAG,
      GITHUB_RUN_ID: RUN_ID,
      GITHUB_RUN_ATTEMPT: ATTEMPT,
      GITHUB_SHA: COMMIT,
      GITHUB_OUTPUT: GH_OUTPUT,
      BUILD_X64: JSON.stringify(validBuildX64()),
      BUILD_ARM64: JSON.stringify(validBuildArm64()),
    },
    fsFacade: fsOk,
    filename: 'attest.bind.js',
  });
  assert.deepEqual(fsOk.readBytes('SHA256SUMS.txt'), MANIFEST_BYTES, 'exact manifest bytes');
  assert.deepEqual(parseGithubOutput(fsOk.readText(GH_OUTPUT)), {
    manifest_sha256: MANIFEST_SHA,
    run_id: RUN_ID,
    attempt: ATTEMPT,
    commit: COMMIT,
  });

  // Exclusive write: preexisting SHA256SUMS.txt fails without writing outputs.
  const fsExisting = createVirtualFs({ files: { 'SHA256SUMS.txt': MANIFEST_BYTES } });
  assert.throws(
    () =>
      runInlineJs(attestBind, {
        env: {
          GITHUB_JOB: 'attest',
          GITHUB_REF_NAME: TAG,
          GITHUB_RUN_ID: RUN_ID,
          GITHUB_RUN_ATTEMPT: ATTEMPT,
          GITHUB_SHA: COMMIT,
          GITHUB_OUTPUT: GH_OUTPUT,
          BUILD_X64: JSON.stringify(validBuildX64()),
          BUILD_ARM64: JSON.stringify(validBuildArm64()),
        },
        fsFacade: fsExisting,
        filename: 'attest.bind.js',
      }),
    'preexisting SHA256SUMS.txt rejected',
  );
  assert.equal(fsExisting.hasFile(GH_OUTPUT), false, 'no output when manifest exists');

  // Shared negative table: throw before manifest or output.
  for (const [label, env] of sharedBindNegatives()) {
    const fsFacade = createVirtualFs();
    assert.throws(
      () =>
        runInlineJs(attestBind, {
          env: { ...env, GITHUB_JOB: 'attest' },
          fsFacade,
          filename: 'attest.bind.js',
        }),
      label,
    );
    assert.equal(fsFacade.hasFile('SHA256SUMS.txt'), false, `${label}: no manifest written`);
    assert.equal(fsFacade.hasFile(GH_OUTPUT), false, `${label}: no output written`);
  }
});

test('draft validates the attested attempt before choosing download IDs', () => {
  const draftBind = readStepScript('draft', 'bind');
  assert.ok(draftBind, 'missing draft.bind');

  // Positive case: creates empty x64 and arm64 directories, outputs only the two IDs, no manifest yet.
  const fsOk = createVirtualFs();
  runInlineJs(draftBind, {
    env: {
      GITHUB_JOB: 'draft',
      GITHUB_REF_NAME: TAG,
      GITHUB_RUN_ID: RUN_ID,
      GITHUB_RUN_ATTEMPT: ATTEMPT,
      GITHUB_SHA: COMMIT,
      GITHUB_OUTPUT: GH_OUTPUT,
      BUILD_X64: JSON.stringify(validBuildX64()),
      BUILD_ARM64: JSON.stringify(validBuildArm64()),
      ATTEST: JSON.stringify(validAttest()),
    },
    fsFacade: fsOk,
    filename: 'draft.bind.js',
  });
  assert.deepEqual(parseGithubOutput(fsOk.readText(GH_OUTPUT)), {
    x64_id: X64_ID,
    arm64_id: ARM64_ID,
  });
  assert.equal(fsOk.hasDir('x64'), true, 'x64 directory created');
  assert.equal(fsOk.hasDir('arm64'), true, 'arm64 directory created');
  assert.deepEqual(fsOk.api.readdirSync('x64'), [], 'x64 directory empty');
  assert.deepEqual(fsOk.api.readdirSync('arm64'), [], 'arm64 directory empty');
  assert.equal(fsOk.hasFile('SHA256SUMS.txt'), false, 'no manifest written during draft bind');

  // Shared negative table (with valid ATTEST added).
  for (const [label, env] of sharedBindNegatives()) {
    const fsFacade = createVirtualFs();
    assert.throws(
      () =>
        runInlineJs(draftBind, {
          env: { ...env, GITHUB_JOB: 'draft', ATTEST: JSON.stringify(validAttest()) },
          fsFacade,
          filename: 'draft.bind.js',
        }),
      `draft bind: ${label}`,
    );
    assert.equal(fsFacade.hasFile(GH_OUTPUT), false, `draft bind: ${label}: no ID output`);
  }

  // Draft-specific negatives: ATTEST mismatches and preexisting destination paths.
  const baseEnv = (overrides = {}) => ({
    GITHUB_JOB: 'draft',
    GITHUB_REF_NAME: TAG,
    GITHUB_RUN_ID: RUN_ID,
    GITHUB_RUN_ATTEMPT: ATTEMPT,
    GITHUB_SHA: COMMIT,
    GITHUB_OUTPUT: GH_OUTPUT,
    BUILD_X64: JSON.stringify(validBuildX64()),
    BUILD_ARM64: JSON.stringify(validBuildArm64()),
    ATTEST: JSON.stringify(validAttest()),
    ...overrides,
  });

  const draftNegatives = [
    [
      'ATTEST absent',
      createVirtualFs(),
      (() => {
        const e = baseEnv();
        delete e.ATTEST;
        return e;
      })(),
    ],
    ['ATTEST malformed JSON', createVirtualFs(), baseEnv({ ATTEST: '{bad' })],
    [
      'ATTEST wrong manifest_sha256',
      createVirtualFs(),
      baseEnv({ ATTEST: JSON.stringify(validAttest({ manifest_sha256: '0'.repeat(64) })) }),
    ],
    [
      'ATTEST stale run_id',
      createVirtualFs(),
      baseEnv({ ATTEST: JSON.stringify(validAttest({ run_id: '12344' })) }),
    ],
    [
      'ATTEST stale attempt',
      createVirtualFs(),
      baseEnv({ ATTEST: JSON.stringify(validAttest({ attempt: '1' })) }),
    ],
    [
      'ATTEST wrong commit',
      createVirtualFs(),
      baseEnv({ ATTEST: JSON.stringify(validAttest({ commit: 'b'.repeat(40) })) }),
    ],
    ['preexisting x64 directory', createVirtualFs({ dirs: ['x64'] }), baseEnv()],
    ['preexisting arm64 directory', createVirtualFs({ dirs: ['arm64'] }), baseEnv()],
    ['preexisting x64 file', createVirtualFs({ files: { x64: 'stale' } }), baseEnv()],
    ['preexisting arm64 symlink', createVirtualFs({ dirs: ['other'], links: { arm64: 'other' } }), baseEnv()],
  ];

  for (const [label, fsFacade, env] of draftNegatives) {
    assert.throws(
      () => runInlineJs(draftBind, { env, fsFacade, filename: 'draft.bind.js' }),
      `draft bind: ${label}`,
    );
    assert.equal(fsFacade.hasFile(GH_OUTPUT), false, `draft bind: ${label}: no ID output`);
  }
});

test('draft verifies downloaded bytes and creates only the checked draft', () => {
  const createDraft = readStepScript('draft', 'create_draft');
  assert.ok(createDraft, 'missing draft.create_draft');

  // Positive 1: lightweight tag, paginated releases with unrelated entries.
  {
    const fsFacade = validDraftFs();
    const gh = createGhMock(
      {
        preRef: { ref: `refs/tags/${TAG}`, object: { type: 'commit', sha: COMMIT } },
        preReleases: [
          [{ tag_name: 'v0.9.0', draft: false, assets: [] }],
          [{ tag_name: 'v1.0.0', draft: true, assets: [] }],
        ],
        postReleases: [
          [{ tag_name: 'v0.9.0', draft: false, assets: [] }],
          [
            { tag_name: 'v1.0.0', draft: true, assets: [] },
            { tag_name: TAG, draft: true, assets: validDraftAssets() },
          ],
        ],
      },
      fsFacade,
    );
    runInlineJs(createDraft, {
      env: validDraftEnv(),
      fsFacade,
      execFileSync: gh.execFileSync,
      filename: 'draft.create_draft.js',
    });
    assert.deepEqual(gh.violations, [], 'no harness violations on lightweight tag');
    assert.deepEqual(fsFacade.readBytes('SHA256SUMS.txt'), MANIFEST_BYTES, 'exact manifest written');
    const snap = gh.getSnapshotAtCreate();
    assert.ok(snap, 'create was invoked');
    assert.deepEqual(snap.x64, X64_BYTES, 'x64 bytes present at creation');
    assert.deepEqual(snap.arm64, ARM64_BYTES, 'arm64 bytes present at creation');
    assert.deepEqual(snap.manifest, MANIFEST_BYTES, 'manifest bytes present at creation');

    const preCalls = gh.calls.filter((c) => c.phase === 'pre');
    const createCalls = gh.calls.filter((c) => c.argv[0] === 'release');
    const postCalls = gh.calls.filter((c) => c.phase === 'post');
    assert.equal(createCalls.length, 1, 'exactly one release create call');
    assert.deepEqual(createCalls[0].argv, EXPECTED_CREATE_ARGV);
    assert.equal(preCalls.length, 3, 'preflight ref, preflight list, and create');
    assert.ok(
      preCalls.some((c) => c.argv[1] === `repos/${REPO}/git/ref/tags/${TAG}`),
      'preflight ref',
    );
    assert.ok(
      preCalls.some((c) => c.argv[3] === `repos/${REPO}/releases?per_page=100`),
      'preflight list',
    );
    assert.equal(postCalls.length, 2, 'postflight ref and postflight list');
    assert.ok(
      postCalls.some((c) => c.argv[1] === `repos/${REPO}/git/ref/tags/${TAG}`),
      'postflight ref',
    );
    assert.ok(
      postCalls.some((c) => c.argv[3] === `repos/${REPO}/releases?per_page=100`),
      'postflight list',
    );
  }

  // Positive 2: annotated tag peeled to commit, empty preflight listing [[]].
  {
    const tagObjSha = 'd'.repeat(40);
    const fsFacade = validDraftFs();
    const gh = createGhMock(
      {
        preRef: { ref: `refs/tags/${TAG}`, object: { type: 'tag', sha: tagObjSha } },
        preTag: (sha) => {
          assert.equal(sha, tagObjSha);
          return { sha: tagObjSha, object: { type: 'commit', sha: COMMIT } };
        },
        preReleases: [[]],
        postReleases: [[{ tag_name: TAG, draft: true, assets: validDraftAssets() }]],
      },
      fsFacade,
    );
    runInlineJs(createDraft, {
      env: validDraftEnv(),
      fsFacade,
      execFileSync: gh.execFileSync,
      filename: 'draft.create_draft.js',
    });
    assert.deepEqual(gh.violations, [], 'no harness violations on annotated tag');
    assert.deepEqual(fsFacade.readBytes('SHA256SUMS.txt'), MANIFEST_BYTES);
    const tagPeels = gh.calls.filter((c) => c.argv[1] === `repos/${REPO}/git/tags/${tagObjSha}`);
    assert.equal(tagPeels.length, 2, 'annotated tag peeled both before and after creation');
    assert.equal(gh.calls.filter((c) => c.argv[0] === 'release').length, 1, 'single create');
  }

  // Local verification failures: MUST fail before any gh call.
  const localNegatives = [
    [
      'missing x64 file',
      createVirtualFs({ dirs: ['x64', 'arm64'], files: { [`arm64/${ARM64_NAME}`]: ARM64_BYTES } }),
      validDraftEnv(),
    ],
    [
      'missing arm64 file',
      createVirtualFs({ dirs: ['x64', 'arm64'], files: { [`x64/${X64_NAME}`]: X64_BYTES } }),
      validDraftEnv(),
    ],
    [
      'wrong version in x64',
      createVirtualFs({
        dirs: ['x64', 'arm64'],
        files: { 'x64/YAW_1.2.4_x64-setup.exe': X64_BYTES, [`arm64/${ARM64_NAME}`]: ARM64_BYTES },
      }),
      validDraftEnv(),
    ],
    [
      'wrong case in x64',
      createVirtualFs({
        dirs: ['x64', 'arm64'],
        files: { 'x64/yaw_1.2.3_x64-setup.exe': X64_BYTES, [`arm64/${ARM64_NAME}`]: ARM64_BYTES },
      }),
      validDraftEnv(),
    ],
    [
      'wrong arch in x64',
      createVirtualFs({
        dirs: ['x64', 'arm64'],
        files: { [`x64/${ARM64_NAME}`]: X64_BYTES, [`arm64/${ARM64_NAME}`]: ARM64_BYTES },
      }),
      validDraftEnv(),
    ],
    [
      'swapped bytes',
      createVirtualFs({
        dirs: ['x64', 'arm64'],
        files: { [`x64/${X64_NAME}`]: ARM64_BYTES, [`arm64/${ARM64_NAME}`]: X64_BYTES },
      }),
      validDraftEnv(),
    ],
    [
      'empty downloaded file',
      createVirtualFs({
        dirs: ['x64', 'arm64'],
        files: { [`x64/${X64_NAME}`]: Buffer.alloc(0), [`arm64/${ARM64_NAME}`]: ARM64_BYTES },
      }),
      validDraftEnv(),
    ],
    [
      'tampered arm64 bytes',
      createVirtualFs({
        dirs: ['x64', 'arm64'],
        files: {
          [`x64/${X64_NAME}`]: X64_BYTES,
          [`arm64/${ARM64_NAME}`]: Buffer.from([...ARM64_BYTES.subarray(0, -1), 0xff]),
        },
      }),
      validDraftEnv(),
    ],
    [
      'symlink in place of downloaded file',
      createVirtualFs({
        dirs: ['x64', 'arm64'],
        files: { 'outside/x64.exe': X64_BYTES, [`arm64/${ARM64_NAME}`]: ARM64_BYTES },
        links: { [`x64/${X64_NAME}`]: 'outside/x64.exe' },
      }),
      validDraftEnv(),
    ],
    [
      'hidden extra entry in x64',
      createVirtualFs({
        dirs: ['x64', 'arm64'],
        files: { [`x64/${X64_NAME}`]: X64_BYTES, 'x64/.keep': '', [`arm64/${ARM64_NAME}`]: ARM64_BYTES },
      }),
      validDraftEnv(),
    ],
    [
      'nested directory in arm64',
      createVirtualFs({
        dirs: ['x64', 'arm64', 'arm64/nested'],
        files: { [`x64/${X64_NAME}`]: X64_BYTES, [`arm64/${ARM64_NAME}`]: ARM64_BYTES },
      }),
      validDraftEnv(),
    ],
    [
      'linked directory x64',
      createVirtualFs({
        dirs: ['real_x64', 'arm64'],
        files: { [`real_x64/${X64_NAME}`]: X64_BYTES, [`arm64/${ARM64_NAME}`]: ARM64_BYTES },
        links: { x64: 'real_x64' },
      }),
      validDraftEnv(),
    ],
    [
      'hash vs upload digest mismatch',
      validDraftFs(),
      validDraftEnv({ BUILD_X64: JSON.stringify(validBuildX64({ artifact_digest: ARM64_SHA })) }),
    ],
    [
      'wrong ATTEST manifest hash',
      validDraftFs(),
      validDraftEnv({ ATTEST: JSON.stringify(validAttest({ manifest_sha256: '0'.repeat(64) })) }),
    ],
    [
      'preexisting checksum file',
      createVirtualFs({
        dirs: ['x64', 'arm64'],
        files: {
          [`x64/${X64_NAME}`]: X64_BYTES,
          [`arm64/${ARM64_NAME}`]: ARM64_BYTES,
          'SHA256SUMS.txt': MANIFEST_BYTES,
        },
      }),
      validDraftEnv(),
    ],
  ];

  for (const [label, fsFacade, env] of localNegatives) {
    const gh = createGhMock({}, fsFacade);
    assert.throws(
      () =>
        runInlineJs(createDraft, {
          env,
          fsFacade,
          execFileSync: gh.execFileSync,
          filename: 'draft.create_draft.js',
        }),
      label,
    );
    assert.equal(gh.calls.length, 0, `${label}: zero gh calls before local validation passes`);
    assert.deepEqual(gh.violations, [], `${label}: no harness violations`);
  }
});

test('draft refuses existing releases and detects remote or partial failures', () => {
  const createDraft = readStepScript('draft', 'create_draft');
  assert.ok(createDraft, 'missing draft.create_draft');

  const childErr = (marker) => {
    const err = new Error(`gh exited 1: ${marker}`);
    err.stderr = marker;
    err.stdout = marker;
    return err;
  };

  // Explicit positive control to prove negative tests cannot pass due to harness errors.
  {
    const fsFacade = validDraftFs();
    const gh = createGhMock(
      {
        preRef: { ref: `refs/tags/${TAG}`, object: { type: 'commit', sha: COMMIT } },
        preReleases: [[]],
        postReleases: [[{ tag_name: TAG, draft: true, assets: validDraftAssets() }]],
      },
      fsFacade,
    );
    runInlineJs(createDraft, {
      env: validDraftEnv(),
      fsFacade,
      execFileSync: gh.execFileSync,
      filename: 'draft.create_draft.js',
    });
    assert.deepEqual(gh.violations, [], 'positive control has no harness violations');
    assert.equal(gh.calls.filter((c) => c.argv[0] === 'release').length, 1);
  }

  // Preflight failures: zero mutations allowed.
  const tagA = '1'.repeat(40);
  const tagB = '2'.repeat(40);
  const preflightFailures = [
    [
      'missing tag / API failure',
      validDraftEnv(),
      {
        preRef: () => {
          throw childErr('RAW_PRE_REF_SECRET_901');
        },
        preReleases: [[]],
      },
      'RAW_PRE_REF_SECRET_901',
    ],
    [
      'wrong ref name',
      validDraftEnv(),
      {
        preRef: { ref: 'refs/tags/v9.9.9', object: { type: 'commit', sha: COMMIT } },
        preReleases: [[]],
      },
    ],
    [
      'unexpected git object type',
      validDraftEnv(),
      {
        preRef: { ref: `refs/tags/${TAG}`, object: { type: 'tree', sha: COMMIT } },
        preReleases: [[]],
      },
    ],
    [
      'moved commit on preflight',
      validDraftEnv(),
      {
        preRef: { ref: `refs/tags/${TAG}`, object: { type: 'commit', sha: 'b'.repeat(40) } },
        preReleases: [[]],
      },
    ],
    [
      'cyclic annotated tag',
      validDraftEnv(),
      {
        preRef: { ref: `refs/tags/${TAG}`, object: { type: 'tag', sha: tagA } },
        preTag: (sha) => ({ sha, object: { type: 'tag', sha: sha === tagA ? tagB : tagA } }),
        preReleases: [[]],
      },
    ],
    [
      'mismatched annotated tag sha',
      validDraftEnv(),
      {
        preRef: { ref: `refs/tags/${TAG}`, object: { type: 'tag', sha: tagA } },
        preTag: () => ({ sha: tagB, object: { type: 'commit', sha: COMMIT } }),
        preReleases: [[]],
      },
    ],
    [
      'existing published release',
      validDraftEnv(),
      {
        preRef: { ref: `refs/tags/${TAG}`, object: { type: 'commit', sha: COMMIT } },
        preReleases: [[{ tag_name: TAG, draft: false, assets: [] }]],
      },
    ],
    [
      'existing draft on later page',
      validDraftEnv(),
      {
        preRef: { ref: `refs/tags/${TAG}`, object: { type: 'commit', sha: COMMIT } },
        preReleases: [[{ tag_name: 'v0.1.0', draft: false }], [{ tag_name: TAG, draft: true }]],
      },
    ],
    [
      'invalid JSON on releases list',
      validDraftEnv(),
      {
        preRef: { ref: `refs/tags/${TAG}`, object: { type: 'commit', sha: COMMIT } },
        preReleases: 'not-json',
      },
    ],
    [
      'malformed empty outer array on releases list',
      validDraftEnv(),
      {
        preRef: { ref: `refs/tags/${TAG}`, object: { type: 'commit', sha: COMMIT } },
        preReleases: '[]',
      },
    ],
    [
      'malformed page object on releases list',
      validDraftEnv(),
      {
        preRef: { ref: `refs/tags/${TAG}`, object: { type: 'commit', sha: COMMIT } },
        preReleases: '[{}]',
      },
    ],
    [
      'malformed release entry without string tag_name',
      validDraftEnv(),
      {
        preRef: { ref: `refs/tags/${TAG}`, object: { type: 'commit', sha: COMMIT } },
        preReleases: [[{ tag_name: 123 }]],
      },
    ],
    [
      'failed releases list request',
      validDraftEnv(),
      {
        preRef: { ref: `refs/tags/${TAG}`, object: { type: 'commit', sha: COMMIT } },
        preReleases: () => {
          throw childErr('RAW_PRE_LIST_SECRET_902');
        },
      },
      'RAW_PRE_LIST_SECRET_902',
    ],
    [
      'absent GH_TOKEN',
      (() => {
        const e = validDraftEnv();
        delete e.GH_TOKEN;
        return e;
      })(),
      {
        preRef: { ref: `refs/tags/${TAG}`, object: { type: 'commit', sha: COMMIT } },
        preReleases: [[]],
      },
    ],
    [
      'empty GH_TOKEN',
      validDraftEnv({ GH_TOKEN: '   ' }),
      {
        preRef: { ref: `refs/tags/${TAG}`, object: { type: 'commit', sha: COMMIT } },
        preReleases: [[]],
      },
    ],
  ];

  for (const [label, env, scenario, secretMarker] of preflightFailures) {
    const fsFacade = validDraftFs();
    const gh = createGhMock(scenario, fsFacade);
    let caught;
    try {
      runInlineJs(createDraft, {
        env,
        fsFacade,
        execFileSync: gh.execFileSync,
        filename: 'draft.create_draft.js',
      });
    } catch (err) {
      caught = err;
    }
    assert.ok(caught, `preflight failure must throw: ${label}`);
    assert.deepEqual(gh.violations, [], `${label}: no harness violations`);
    assert.equal(
      gh.calls.filter((c) => c.argv[0] === 'release').length,
      0,
      `${label}: zero mutations on preflight failure`,
    );
    if (secretMarker) {
      assert.ok(
        !String(caught?.message ?? caught).includes(secretMarker),
        `${label}: no raw child output leak`,
      );
    }
    if (label.includes('GH_TOKEN')) {
      assert.equal(gh.calls.length, 0, `${label}: zero gh calls without token`);
    }
  }

  // Create and postflight failures: valid preflight, exactly one create attempt, no retry/edit/delete/publish.
  const validPre = {
    preRef: { ref: `refs/tags/${TAG}`, object: { type: 'commit', sha: COMMIT } },
    preReleases: [[]],
  };

  const postflightFailures = [
    [
      'create error',
      {
        ...validPre,
        onCreate: () => {
          throw childErr('RAW_CREATE_SECRET_903');
        },
      },
      'RAW_CREATE_SECRET_903',
    ],
    [
      'postflight ref API failure',
      {
        ...validPre,
        postRef: () => {
          throw childErr('RAW_POST_REF_SECRET_904');
        },
        postReleases: [[{ tag_name: TAG, draft: true, assets: validDraftAssets() }]],
      },
      'RAW_POST_REF_SECRET_904',
    ],
    [
      'postflight list API failure',
      {
        ...validPre,
        postReleases: () => {
          throw childErr('RAW_POST_LIST_SECRET_905');
        },
      },
      'RAW_POST_LIST_SECRET_905',
    ],
    [
      'postflight moved tag',
      {
        ...validPre,
        postRef: { ref: `refs/tags/${TAG}`, object: { type: 'commit', sha: 'e'.repeat(40) } },
        postReleases: [[{ tag_name: TAG, draft: true, assets: validDraftAssets() }]],
      },
    ],
    [
      'postflight missing matching draft',
      {
        ...validPre,
        postReleases: [[]],
      },
    ],
    [
      'postflight duplicate matching draft',
      {
        ...validPre,
        postReleases: [
          [
            { tag_name: TAG, draft: true, assets: validDraftAssets() },
            { tag_name: TAG, draft: true, assets: validDraftAssets() },
          ],
        ],
      },
    ],
    [
      'postflight already published release',
      {
        ...validPre,
        postReleases: [[{ tag_name: TAG, draft: false, assets: validDraftAssets() }]],
      },
    ],
    [
      'postflight wrong asset name',
      {
        ...validPre,
        postReleases: [
          [
            {
              tag_name: TAG,
              draft: true,
              assets: [
                { ...validDraftAssets()[0], name: 'YAW_1.2.3_x64-wrong.exe' },
                validDraftAssets()[1],
                validDraftAssets()[2],
              ],
            },
          ],
        ],
      },
    ],
    [
      'postflight duplicate asset name',
      {
        ...validPre,
        postReleases: [
          [
            {
              tag_name: TAG,
              draft: true,
              assets: [validDraftAssets()[0], validDraftAssets()[0], validDraftAssets()[1]],
            },
          ],
        ],
      },
    ],
    [
      'postflight extra asset',
      {
        ...validPre,
        postReleases: [
          [
            {
              tag_name: TAG,
              draft: true,
              assets: [
                ...validDraftAssets(),
                { name: 'extra.txt', state: 'uploaded', size: 1, digest: `sha256:${'f'.repeat(64)}` },
              ],
            },
          ],
        ],
      },
    ],
    [
      'postflight missing asset',
      {
        ...validPre,
        postReleases: [[{ tag_name: TAG, draft: true, assets: validDraftAssets().slice(0, 2) }]],
      },
    ],
    [
      'postflight non-uploaded asset state',
      {
        ...validPre,
        postReleases: [
          [
            {
              tag_name: TAG,
              draft: true,
              assets: [
                { ...validDraftAssets()[0], state: 'starter' },
                validDraftAssets()[1],
                validDraftAssets()[2],
              ],
            },
          ],
        ],
      },
    ],
    [
      'postflight wrong asset size',
      {
        ...validPre,
        postReleases: [
          [
            {
              tag_name: TAG,
              draft: true,
              assets: [
                validDraftAssets()[0],
                { ...validDraftAssets()[1], size: ARM64_BYTES.length + 1 },
                validDraftAssets()[2],
              ],
            },
          ],
        ],
      },
    ],
    [
      'postflight absent asset digest',
      {
        ...validPre,
        postReleases: [
          [
            {
              tag_name: TAG,
              draft: true,
              assets: [
                { name: X64_NAME, state: 'uploaded', size: X64_BYTES.length },
                validDraftAssets()[1],
                validDraftAssets()[2],
              ],
            },
          ],
        ],
      },
    ],
    [
      'postflight incorrect asset digest',
      {
        ...validPre,
        postReleases: [
          [
            {
              tag_name: TAG,
              draft: true,
              assets: [
                validDraftAssets()[0],
                validDraftAssets()[1],
                { ...validDraftAssets()[2], digest: `sha256:${'0'.repeat(64)}` },
              ],
            },
          ],
        ],
      },
    ],
    [
      'postflight unprefixed asset digest',
      {
        ...validPre,
        postReleases: [
          [
            {
              tag_name: TAG,
              draft: true,
              assets: [
                { ...validDraftAssets()[0], digest: X64_SHA },
                validDraftAssets()[1],
                validDraftAssets()[2],
              ],
            },
          ],
        ],
      },
    ],
  ];

  for (const [label, scenario, secretMarker] of postflightFailures) {
    const fsFacade = validDraftFs();
    const gh = createGhMock(scenario, fsFacade);
    let caught;
    try {
      runInlineJs(createDraft, {
        env: validDraftEnv(),
        fsFacade,
        execFileSync: gh.execFileSync,
        filename: 'draft.create_draft.js',
      });
    } catch (err) {
      caught = err;
    }
    assert.ok(caught, `postflight failure must throw: ${label}`);
    assert.deepEqual(gh.violations, [], `${label}: no harness violations`);
    const mutations = gh.calls.filter((c) => c.argv[0] === 'release');
    assert.equal(mutations.length, 1, `${label}: exactly one create attempt, no retry/edit/delete/publish`);
    assert.deepEqual(mutations[0].argv, EXPECTED_CREATE_ARGV);
    if (secretMarker) {
      assert.ok(
        !String(caught?.message ?? caught).includes(secretMarker),
        `${label}: no raw child output leak`,
      );
    }
  }
});
