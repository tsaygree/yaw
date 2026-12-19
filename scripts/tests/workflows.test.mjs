import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { checkWorkflow } from '../check-workflows.mjs';
import { ROOT } from '../lib.mjs';

const SHA = 'a'.repeat(40);
const workflow = (body) =>
  `name: CI\non: [pull_request]\npermissions:\n  contents: read\njobs:\n  a:\n    steps:\n${body}`;

test('actions pinned to a full commit hash pass', () => {
  assert.deepEqual(checkWorkflow('ci.yml', workflow(`      - uses: actions/checkout@${SHA} # v7.0.1\n`)), []);
  assert.deepEqual(checkWorkflow('ci.yml', workflow('      - uses: ./.github/actions/setup\n')), []);
});

test('tags, branches and short hashes are not pinned', () => {
  for (const ref of ['actions/checkout@v7', 'actions/checkout@main', 'actions/checkout@3d3c42e']) {
    assert.match(checkWorkflow('ci.yml', workflow(`      - uses: ${ref}\n`))[0], /not pinned/);
  }
});

test('permissions, secrets and pull_request_target', () => {
  assert.match(checkWorkflow('ci.yml', 'on: [push]\njobs: {}\n')[0], /top-level "permissions:"/);
  // biome-ignore lint/suspicious/noTemplateCurlyInString: a GitHub Actions expression, not a template
  assert.match(checkWorkflow('ci.yml', workflow('      - run: echo ${{ secrets.TOKEN }}\n'))[0], /secret/);
  assert.match(
    checkWorkflow('ci.yml', `${workflow('')}\n    permissions:\n      contents: write\n`)[0],
    /write/,
  );
  assert.match(
    checkWorkflow('ci.yml', 'on:\n  pull_request_target:\npermissions: {}\n')[0],
    /pull_request_target/,
  );
});

// The release workflow's rules (DESIGN.md §4.6). A GitHub Actions expression, built without a template string.
const E = (expr) => `$\{{ ${expr} }}`;
const PIN = (action) => `${action}@${SHA} # v1.0.0`;

// A valid release workflow: tags and manual triggers, read-only root, a read-only build job with a checkout,
// and a second read-only job retained as a swap anchor for syntax, cache, secret, and permission tests.
const ON = ['on:', '  push:', '    tags: ["v[0-9]+.[0-9]+.[0-9]+"]', '  workflow_dispatch:'];
const ON_TEXT = `${ON.join('\n')}\n`;
const ROOT_PERMS = '\npermissions:\n  contents: read\n';
const JOB_PERMS = '    permissions:\n      contents: read\n';
const JOB_WRITE = '    permissions:\n      contents: write\n';
const BUILD_RUN = '      - run: node scripts/check.mjs installer\n';
const DOWNLOAD = `      - uses: ${PIN('actions/download-artifact')}\n`;
const DRAFT_RUN = '          gh release create "$TAG" dist/app.exe --draft\n';
const V = [
  'name: Release',
  ...ON,
  'permissions:',
  '  contents: read',
  'jobs:',
  '  build:',
  '    runs-on: windows-2025',
  '    steps:',
  `      - uses: ${PIN('actions/checkout')}`,
  '        with:',
  '          persist-credentials: false',
  '      - run: node scripts/check.mjs installer',
  '  release:',
  '    needs: build',
  '    runs-on: ubuntu-24.04',
  '    permissions:',
  '      contents: read',
  '    steps:',
  `      - uses: ${PIN('actions/download-artifact')}`,
  '        with:',
  '          path: dist',
  '      - name: Draft',
  '        env:',
  `          GH_TOKEN: ${E('github.token')}`,
  '        run: |',
  '          gh release create "$TAG" dist/app.exe --draft',
  '',
].join('\n');

/** `text` with its one occurrence of `from` replaced by `to`. */
function swap(text, from, to) {
  assert.equal(text.split(from).length, 2, `the fixture holds ${JSON.stringify(from)} exactly once`);
  return text.replace(from, () => to);
}

/** Some finding matches `re`. */
function flagged(findings, re, what) {
  assert.ok(
    findings.some((f) => re.test(f)),
    `${what}: expected a finding matching ${re}, got:\n${findings.join('\n')}`,
  );
}

test('no workflow may grant a release job contents write', async () => {
  const { checkWorkflow } = await import('../check-workflows.mjs');
  assert.deepEqual(checkWorkflow('release.yml', V), []);
  const writer = swap(V, JOB_PERMS, JOB_WRITE);
  flagged(checkWorkflow('release.yml', writer), /write/i, 'isolated release writer');
  flagged(checkWorkflow('deploy.yml', writer), /write/i, 'deploy.yml writer');
  flagged(checkWorkflow('ci.yml', writer), /write/i, 'ci.yml writer');
});

test('release workflows keep root permissions read-only and reject secrets', async () => {
  const { checkWorkflow } = await import('../check-workflows.mjs');
  assert.deepEqual(checkWorkflow('release.yml', V), []);
  for (const root of [
    '\npermissions:\n  contents: write\n',
    '\npermissions: write-all\n',
    '\npermissions: { contents: write }\n',
  ]) {
    flagged(
      checkWorkflow('release.yml', swap(V, ROOT_PERMS, root)),
      /^(?=.*top-level)(?=.*write)/i,
      `root ${JSON.stringify(root)}`,
    );
  }
  for (const expr of ['secrets.CANARY_TOKEN', "secrets['CANARY_TOKEN']"]) {
    const findings = checkWorkflow(
      'release.yml',
      swap(V, BUILD_RUN, `      - run: echo ${E(expr)}\n${BUILD_RUN}`),
    );
    flagged(findings, /secret/i, expr);
    assert.ok(!findings.join('\n').includes('CANARY'), `a finding repeats the secret's name: ${findings}`);
  }
});

test('release triggers require filtered tags or a manual dispatch', async () => {
  const { checkWorkflow } = await import('../check-workflows.mjs');
  assert.deepEqual(checkWorkflow('release.yml', V), []);
  assert.deepEqual(checkWorkflow('release.yml', swap(V, ON_TEXT, 'on:\n  workflow_dispatch:\n')), []);
  const tagged = (filter) => [
    'on:',
    '  push:',
    '    tags: ["v[0-9]+.[0-9]+.[0-9]+"]',
    filter,
    '  workflow_dispatch:',
  ];
  const triggers = [
    [...ON, '  pull_request:'],
    [...ON, '  schedule:', '    - cron: "0 3 * * 1"'],
    [...ON, '  workflow_run:', '    workflows: [CI]', '    types: [completed]'],
    [...ON, '  pull_request_target:'],
    ['on:', '  push:', '    branches: [main]', '  workflow_dispatch:'],
    ['on:', '  push:', '  workflow_dispatch:'],
    ['on: push'],
    ['on: [push, workflow_dispatch]'],
    ['on:', '  push:', '    tags: []', '  workflow_dispatch:'],
    ['on:', '  push:', '    tags:', '  workflow_dispatch:'],
    tagged('    paths: ["src/**"]'),
    tagged('    branches: [main]'),
    tagged('    tags-ignore: ["v0.*"]'),
  ];
  for (const on of triggers) {
    flagged(checkWorkflow('release.yml', swap(V, ON_TEXT, `${on.join('\n')}\n`)), /trigger/i, on.join(' / '));
  }
  flagged(checkWorkflow('release.yml', swap(V, ON_TEXT, '')), /trigger/i, 'no on: key');
});

test('release rejects inline quoted and mixed write grants', async () => {
  const { checkWorkflow } = await import('../check-workflows.mjs');
  assert.deepEqual(checkWorkflow('release.yml', V), []);
  assert.deepEqual(
    checkWorkflow('release.yml', swap(V, JOB_PERMS, '    permissions: { contents: read }\n')),
    [],
    'inline read-only control',
  );
  assert.deepEqual(
    checkWorkflow('release.yml', swap(V, JOB_PERMS, '    permissions: read-all\n')),
    [],
    'read-all control',
  );
  assert.deepEqual(
    checkWorkflow('release.yml', swap(V, JOB_PERMS, '    permissions: {}\n')),
    [],
    'empty map control',
  );

  flagged(
    checkWorkflow('release.yml', swap(V, JOB_PERMS, '    permissions: { contents: write }\n')),
    /write/i,
    'inline contents write',
  );

  const grants = [
    ['single-quoted block write', "    permissions:\n      contents: 'write'\n"],
    ['single-quoted inline write', "    permissions: { contents: 'write' }\n"],
    ['double-quoted block write', '    permissions:\n      contents: "write"\n'],
    ['double-quoted inline write', '    permissions: { contents: "write" }\n'],
    ['YAML-escaped block write', '    permissions:\n      contents: "\\u0077rite"\n'],
    ['YAML-escaped inline write', '    permissions: { contents: "\\u0077rite" }\n'],
    ['mixed read then write (block)', '    permissions:\n      contents: read\n      packages: write\n'],
    ['mixed write then read (block)', '    permissions:\n      packages: write\n      contents: read\n'],
    ['mixed read then write (inline)', '    permissions: { contents: read, packages: write }\n'],
    ['mixed write then read (inline)', '    permissions: { packages: write, contents: read }\n'],
    [
      'mixed actions read and contents write',
      '    permissions:\n      actions: read\n      contents: write\n',
    ],
    [
      'mixed contents write and actions read',
      '    permissions:\n      contents: write\n      actions: read\n',
    ],
    ['id-token write (block)', '    permissions:\n      id-token: write\n'],
    ['id-token write (inline)', '    permissions: { id-token: write }\n'],
    ['packages write', '    permissions:\n      packages: write\n'],
    ['combined block grants', '    permissions:\n      contents: write\n      packages: write\n'],
    ['combined quoted block grants', '    permissions:\n      contents: write\n      packages: "write"\n'],
    ['combined inline grants', '    permissions: { contents: write, packages: write }\n'],
    ['plain write-all', '    permissions: write-all\n'],
    ['single-quoted write-all', "    permissions: 'write-all'\n"],
    ['double-quoted write-all', '    permissions: "write-all"\n'],
  ];
  for (const [label, grant] of grants) {
    flagged(checkWorkflow('release.yml', swap(V, JOB_PERMS, grant)), /write/i, label);
  }

  const onStep = swap(
    swap(V, JOB_PERMS, ''),
    '      - name: Draft\n',
    '      - name: Draft\n        permissions:\n          contents: write\n',
  );
  flagged(checkWorkflow('release.yml', onStep), /write/i, 'a write grant under a step');

  flagged(
    checkWorkflow('release.yml', swap(V, JOB_PERMS, '    Permissions:\n      contents: write\n')),
    /unsupported|write/i,
    'differently cased Permissions job key (block)',
  );
  flagged(
    checkWorkflow('release.yml', swap(V, JOB_PERMS, '    Permissions: { contents: write }\n')),
    /unsupported|write/i,
    'differently cased Permissions job key (inline)',
  );
});

test('checkout never substitutes for rejecting the write grant', async () => {
  const { checkWorkflow } = await import('../check-workflows.mjs');
  for (const action of ['actions/checkout', 'Actions/Checkout']) {
    const checkout = `      - uses: ${PIN(action)}\n        with:\n          persist-credentials: false\n`;
    const withCheckout = swap(V, DOWNLOAD, `${checkout}${DOWNLOAD}`);
    assert.deepEqual(checkWorkflow('release.yml', withCheckout), [], `${action} in a read-only job`);
    flagged(
      checkWorkflow('release.yml', swap(withCheckout, JOB_PERMS, JOB_WRITE)),
      /write/i,
      `write grant with checkout (${action}, block)`,
    );
    flagged(
      checkWorkflow('release.yml', swap(withCheckout, JOB_PERMS, '    permissions: { contents: write }\n')),
      /write/i,
      `write grant with checkout (${action}, inline)`,
    );
  }
});

test('release builds reject caches in any job', async () => {
  const { checkWorkflow } = await import('../check-workflows.mjs');
  assert.deepEqual(checkWorkflow('release.yml', V), []);
  const caches = [
    `      - uses: ${PIN('actions/cache')}\n        with:\n          path: target\n          key: k\n`,
    `      - uses: ${PIN('actions/cache/restore')}\n        with:\n          path: target\n          key: k\n`,
    `      - uses: ${PIN('Swatinem/rust-cache')}\n`,
    `      - uses: ${PIN('swatinem/Rust-Cache')}\n`,
    `      - uses: ${PIN('actions/setup-node')}\n        with:\n          node-version: "24"\n          cache: npm\n`,
  ];
  for (const cache of caches) {
    flagged(
      checkWorkflow('release.yml', swap(V, BUILD_RUN, `${cache}${BUILD_RUN}`)),
      /cache/i,
      `build job: ${cache}`,
    );
    flagged(
      checkWorkflow('release.yml', swap(V, DOWNLOAD, `${cache}${DOWNLOAD}`)),
      /cache/i,
      `writing job: ${cache}`,
    );
  }
});

test('release policy rejects ambiguous security syntax without reading shell bodies as YAML', async () => {
  const { checkWorkflow } = await import('../check-workflows.mjs');
  // Lines of shell scripts that look like YAML are data, not keys, actions or inputs.
  const literal = swap(
    V,
    DRAFT_RUN,
    [
      DRAFT_RUN,
      '          permissions: write-all\n',
      '          contents: write\n',
      `          uses: ${PIN('actions/checkout')}\n`,
      `          - uses: ${PIN('actions/cache')}\n`,
      '          cache: npm\n',
    ].join(''),
  );
  assert.deepEqual(checkWorkflow('release.yml', literal), []);
  const folded = swap(
    V,
    BUILD_RUN,
    [
      '      - run: >\n',
      '          node scripts/check.mjs installer\n',
      '          permissions: write-all\n',
      `          uses: ${PIN('Actions/Checkout')}\n`,
      '          cache: npm\n',
    ].join(''),
  );
  assert.deepEqual(checkWorkflow('release.yml', folded), []);

  const anchored = swap(V, ROOT_PERMS, '\npermissions: &perms\n  contents: read\n');
  const checkout = `      - uses: ${PIN('actions/checkout')}\n`;
  const cases = [
    // anchors, aliases and merge keys
    [anchored, /unsupported/i],
    [swap(anchored, JOB_PERMS, '    permissions: *perms\n'), /unsupported/i],
    [
      swap(anchored, JOB_PERMS, '    permissions:\n      <<: *perms\n      contents: write\n'),
      /unsupported/i,
    ],
    // a flow mapping over several lines
    [
      swap(V, JOB_PERMS, '    permissions: {\n      contents: write,\n      packages: write\n    }\n'),
      /unsupported|write/i,
    ],
    // duplicate keys
    [
      swap(V, JOB_PERMS, `${JOB_PERMS}    permissions:\n      packages: write\n`),
      /unsupported|duplicate|write/i,
    ],
    [swap(V, ROOT_PERMS, `${ROOT_PERMS}permissions:\n  contents: write\n`), /unsupported|duplicate|write/i],
    [swap(V, ON_TEXT, `${ON_TEXT}  push:\n    branches: [main]\n`), /unsupported|duplicate|trigger/i],
    [swap(V, ON_TEXT, `${ON_TEXT}on:\n  pull_request:\n`), /unsupported|duplicate|trigger/i],
    [
      `${V}  release:\n    runs-on: ubuntu-24.04\n${JOB_PERMS}    steps:\n${checkout}`,
      /unsupported|duplicate|checkout/i,
    ],
    // permissions from an expression
    [
      swap(
        V,
        JOB_PERMS,
        `    permissions: ${E("github.event_name == 'push' && 'write-all' || 'read-all'")}\n`,
      ),
      /unsupported|write/i,
    ],
    [swap(V, JOB_PERMS, `    permissions:\n      contents: ${E("'write'")}\n`), /unsupported|write/i],
    // quoted keys
    [swap(V, JOB_PERMS, `${JOB_PERMS}      "packages": write\n`), /unsupported|write/i],
    [swap(V, ROOT_PERMS, "\npermissions:\n  'contents': write\n"), /unsupported|top-level|write/i],
    [swap(V, JOB_PERMS, '    "permissions":\n      packages: write\n'), /unsupported|write/i],
    [swap(V, ON_TEXT, `${ON_TEXT}  "pull_request":\n`), /unsupported|trigger/i],
    [swap(V, DOWNLOAD, `      - "uses": ${PIN('actions/checkout')}\n${DOWNLOAD}`), /unsupported|checkout/i],
    [
      swap(
        V,
        BUILD_RUN,
        `      - uses: ${PIN('actions/setup-node')}\n        with:\n          'cache': npm\n${BUILD_RUN}`,
      ),
      /unsupported|cache/i,
    ],
  ];
  for (const [text, re] of cases) {
    const findings = checkWorkflow('release.yml', text);
    assert.ok(findings.length > 0, `no finding for:\n${text}`);
    flagged(findings, re, text);
  }
});

test('nonrelease workflows reject inline and quoted write grants', async () => {
  const { checkWorkflow } = await import('../check-workflows.mjs');
  const readOnly = workflow('      - run: echo hello\n');
  assert.deepEqual(checkWorkflow('ci.yml', readOnly), []);
  for (const grant of ['permissions: { contents: write }', 'permissions: { contents: "write" }']) {
    flagged(
      checkWorkflow(
        'ci.yml',
        readOnly.replace('permissions:\n  contents: read', () => grant),
      ),
      /write/i,
      grant,
    );
  }
});

// Cycle 2: the closed YAML subset, every secrets-context reference, and what a writing job may hold.
// Fixtures are built per job, so each change lands in the job it names.
const C2_HEAD = `name: Release\n${ON_TEXT}permissions:\n  contents: read\njobs:\n`;
const C2_BUILD_STEPS = [
  `      - uses: ${PIN('actions/checkout')}\n`,
  '        with:\n',
  '          persist-credentials: false\n',
  '      - run: node scripts/check.mjs installer\n',
].join('');
const C2_DRAFT = '      - run: |\n          gh release create "$TAG" dist/app.exe --draft\n';
const C2_WRITER_STEPS = `${DOWNLOAD}${C2_DRAFT}`;
/** The read-only build job; `extra` goes before its steps. */
const c2Build = ({ steps = C2_BUILD_STEPS, extra = '', body } = {}) =>
  `  build:\n${body ?? `    runs-on: windows-2025\n${extra}    steps:\n${steps}`}`;
/** The second job (read-only by default): `before` goes before its permissions, `extra` after them; `body` replaces all of it. */
const c2Writer = ({ steps = C2_WRITER_STEPS, before = '', extra = '', perms = JOB_PERMS, body } = {}) =>
  `  release:\n${
    body ?? `    needs: build\n${before}    runs-on: ubuntu-24.04\n${perms}${extra}    steps:\n${steps}`
  }`;
const c2 = ({ head = C2_HEAD, build = c2Build(), writer = c2Writer() } = {}) => `${head}${build}${writer}`;

/** Job `id` of a fixture: from its key line to the next job or the end. */
function jobText(text, id) {
  const lines = text.split('\n');
  const start = lines.indexOf(`  ${id}:`);
  assert.ok(start >= 0, `the fixture has job ${id}`);
  const end = lines.findIndex((line, i) => i > start && /^ {0,2}[^\s]/.test(line));
  return lines.slice(start, end < 0 ? undefined : end).join('\n');
}
/** `text`, after confirming that `snippet` sits in job `id`. */
function placed(text, id, snippet) {
  assert.ok(jobText(text, id).includes(snippet), `${JSON.stringify(snippet)} is in job ${id}`);
  return text;
}

/** A read-only nonrelease workflow with jobs a and b, and job c that needs both. */
const c2Ci = ({ on = 'on: [pull_request]\n', steps = '      - run: echo a\n', extra = '' } = {}) =>
  [
    'name: CI\n',
    on,
    'permissions:\n  contents: read\n',
    'jobs:\n',
    `  a:\n    runs-on: ubuntu-24.04\n    steps:\n${steps}`,
    '  b:\n    runs-on: ubuntu-24.04\n    steps:\n      - run: echo b\n',
    `  c:\n    needs: [a, b]\n    runs-on: ubuntu-24.04\n${extra}    steps:\n      - run: echo c\n`,
  ].join('');

/** The findings for `text`: computed without throwing, nonempty, one matching `re`. */
function rejected(checkWorkflow, name, text, re, what) {
  let findings;
  assert.doesNotThrow(() => {
    findings = checkWorkflow(name, text);
  }, what);
  assert.ok(findings.length > 0, `${what}: no finding`);
  flagged(findings, re, what);
  return findings;
}

/** No finding repeats an expression or a secret's member name. */
function quiet(findings, what) {
  for (const f of findings) {
    assert.ok(
      !f.includes('CANARY') && !f.includes(E('').slice(0, 3)),
      `${what}: a finding repeats the expression: ${f}`,
    );
  }
}

test("workflows accept only the repository's YAML subset", async () => {
  const { checkWorkflow } = await import('../check-workflows.mjs');
  const ok = (name, text, what) => assert.deepEqual(checkWorkflow(name, text), [], what);

  ok('release.yml', c2(), 'the valid release fixture');
  for (const file of ['ci.yml', 'release.yml']) {
    ok(file, readFileSync(join(ROOT, '.github', 'workflows', file), 'utf8'), `the repository's ${file}`);
  }
  ok('ci.yml', c2Ci(), 'on: [pull_request] and needs: [a, b]');
  ok(
    'ci.yml',
    c2Ci({ on: 'on:\n  push:\n    branches: [main]\n    paths-ignore: []\n' }),
    'push branches [main] and an empty list',
  );
  ok('ci.yml', c2Ci({ steps: `      - uses: ${PIN('actions/setup-node')}\n        with: {}\n` }), 'with: {}');
  const scalars = [
    '      - name: "Build [x64] {fast}"\n        run: echo a\n',
    '      - name: "Step #1"\n        run: echo a\n',
    '      - name: "say \\"hi\\""\n        run: echo a\n',
    "      - name: 'it''s fine'\n        run: echo a\n",
  ].join('');
  ok('release.yml', c2({ build: c2Build({ steps: `${C2_BUILD_STEPS}${scalars}` }) }), 'quoted scalars');
  ok(
    'release.yml',
    c2({
      head: swap(
        C2_HEAD,
        '    tags: ["v[0-9]+.[0-9]+.[0-9]+"]\n',
        '    tags:\n      - "v[0-9]+.[0-9]+.[0-9]+"\n',
      ),
    }),
    'a block list of tags',
  );
  const bodies = [
    '      - run: |\n',
    '          echo build\n',
    '          permissions: write-all\n',
    `          uses: ${PIN('actions/checkout')}\n`,
    '        env:\n',
    '          MODE: fast\n',
    '      - run: >\n',
    '          node scripts/check.mjs installer\n',
    '          cache: npm\n',
  ].join('');
  const withBodies = c2({ build: c2Build({ steps: `${C2_BUILD_STEPS}${bodies}` }) });
  ok('release.yml', withBodies, 'literal and folded bodies, and an env sibling after a run block');
  // The structure after a run block and its env sibling is read again.
  const cacheAfter = c2({
    build: c2Build({ steps: `${C2_BUILD_STEPS}${bodies}      - uses: ${PIN('actions/cache')}\n` }),
  });
  flagged(checkWorkflow('release.yml', cacheAfter), /cache/i, 'a cache step after a run block and env');

  const SUBSET = /unsupported|checkout|cache|pinned/i;
  const writerSteps = (steps) => c2({ writer: c2Writer({ steps }) });
  const flowCheckout = `      - { uses: "actions/checkout@${SHA}" }\n`;
  const cases = [
    [
      'a flow checkout step in the writer',
      placed(writerSteps(`${flowCheckout}${C2_WRITER_STEPS}`), 'release', flowCheckout),
    ],
    [
      'a flow checkout step, single quotes, no space',
      writerSteps(`      - {uses: 'actions/checkout@${SHA}'}\n${C2_WRITER_STEPS}`),
    ],
    [
      'writer steps as a one-line flow sequence',
      c2({
        writer: c2Writer({
          body: `    needs: build\n    runs-on: ubuntu-24.04\n${JOB_PERMS}    steps: [{ uses: "actions/checkout@${SHA}" }]\n`,
        }),
      }),
    ],
    [
      'writer steps as a multi-line flow sequence',
      c2({
        writer: c2Writer({
          body: `    needs: build\n    runs-on: ubuntu-24.04\n${JOB_PERMS}    steps: [\n      { uses: "actions/checkout@${SHA}" }\n    ]\n`,
        }),
      }),
    ],
    [
      'a flow cache step with a flow with map in the build',
      c2({
        build: c2Build({
          steps: `      - { uses: "actions/cache@${SHA}", with: { path: x, key: k } }\n${C2_BUILD_STEPS}`,
        }),
      }),
    ],
    [
      'a flow map line below with',
      c2({
        build: c2Build({
          steps: `      - uses: ${PIN('actions/setup-node')}\n        with:\n          { cache: npm }\n${C2_BUILD_STEPS}`,
        }),
      }),
    ],
    [
      'a build checkout anchor aliased as a writer step',
      c2({
        build: c2Build({
          steps: `      - &checkout\n        uses: actions/checkout@${SHA}\n      - run: node scripts/check.mjs installer\n`,
        }),
        writer: c2Writer({ steps: `      - *checkout\n${C2_WRITER_STEPS}` }),
      }),
    ],
    [
      'an anchored flow checkout step and its alias in the writer',
      writerSteps(
        `      - &checkout { uses: actions/checkout@${SHA} }\n      - *checkout\n${C2_WRITER_STEPS}`,
      ),
    ],
    [
      'an explicit mapping key in the writer',
      writerSteps(`      - ? uses\n        : actions/checkout@${SHA}\n${C2_WRITER_STEPS}`),
    ],
    [
      'an indentless build steps list with a cache input',
      c2({
        build: c2Build({
          body: `    runs-on: windows-2025\n    steps:\n    - uses: actions/setup-node@${SHA}\n      with:\n        cache: npm\n`,
        }),
      }),
    ],
    [
      'a tagged sequence item',
      writerSteps(`      - !!map { uses: "actions/checkout@${SHA}" }\n${C2_WRITER_STEPS}`),
    ],
    [
      'needs split over two lines',
      c2({
        writer: c2Writer({
          body: `    needs: [\n      build]\n    runs-on: ubuntu-24.04\n${JOB_PERMS}    steps:\n${C2_WRITER_STEPS}`,
        }),
      }),
    ],
    [
      'a nested collection in needs',
      c2({
        writer: c2Writer({
          body: `    needs: [build, [x]]\n    runs-on: ubuntu-24.04\n${JOB_PERMS}    steps:\n${C2_WRITER_STEPS}`,
        }),
      }),
    ],
    [
      'a quoted job key',
      c2({
        writer: c2Writer({
          body: `    needs: build\n    "runs-on": ubuntu-24.04\n${JOB_PERMS}    steps:\n${C2_WRITER_STEPS}`,
        }),
      }),
    ],
    [
      'a tab in the indentation',
      c2({
        writer: c2Writer({
          body: `    needs: build\n\truns-on: ubuntu-24.04\n${JOB_PERMS}    steps:\n${C2_WRITER_STEPS}`,
        }),
      }),
    ],
    ['a standalone alias item', writerSteps(`      - *download\n${C2_WRITER_STEPS}`)],
    [
      'an anchored mapping value',
      writerSteps(
        `      - uses: ${PIN('actions/download-artifact')}\n        with: &w\n          path: dist\n${C2_DRAFT}`,
      ),
    ],
    ['a document marker', `---\n${c2()}`],
    ['a directive', `%YAML 1.2\n---\n${c2()}`],
    [
      'a plain-scalar continuation line',
      c2({ build: c2Build({ steps: `      - name: Build the\n          installer\n${C2_BUILD_STEPS}` }) }),
    ],
    [
      'an unclosed quoted scalar',
      c2({ build: c2Build({ steps: `      - name: "unclosed\n${C2_BUILD_STEPS}` }) }),
    ],
  ];
  for (const [what, text] of cases) rejected(checkWorkflow, 'release.yml', text, SUBSET, what);
  rejected(
    checkWorkflow,
    'ci.yml',
    c2Ci({ steps: '      - { uses: actions/checkout@v4 }\n' }),
    SUBSET,
    'an unpinned flow checkout step in a nonrelease workflow',
  );
});

test('every secrets-context reference is rejected', async () => {
  const { checkWorkflow } = await import('../check-workflows.mjs');
  assert.deepEqual(checkWorkflow('release.yml', c2()), []);
  const SECRET = /secret|unsupported/i;
  const run = (body) => c2({ writer: c2Writer({ steps: `${C2_WRITER_STEPS}${body}` }) });
  const echo = (expr) => run(`      - run: echo '${E(expr)}'\n`);
  const check = (name, text, what) => quiet(rejected(checkWorkflow, name, text, SECRET, what), what);

  check('release.yml', echo('toJSON(secrets)'), 'toJSON(secrets) in a run body');
  check('release.yml', echo('secrets'), 'the bare context');
  check('release.yml', echo('toJSON(SeCrEtS)'), 'mixed case');
  check('release.yml', echo("format('}} {0}', toJSON(secrets))"), 'after a quoted }}');
  check('release.yml', echo("format('it''s }} {0}', secrets.CANARY)"), "after an escaped '' and a quoted }}");
  check(
    'release.yml',
    run(`      - run: echo "${E("format('it''s }} {0}', github.ref)")} and ${E('toJSON(secrets)')}"\n`),
    'in the expression after one with a quoted }}',
  );
  check(
    'release.yml',
    run(`      - run: |\n          echo "$\{{ format('{0}',\n            toJSON(secrets)) }}"\n`),
    'an expression split over lines of a run block',
  );
  check(
    'release.yml',
    run("      - if: contains(toJSON(secrets), 'x')\n        run: echo a\n"),
    'a plain if',
  );
  check(
    'release.yml',
    run(`      - if: "contains(toJSON(secrets), 'x')"\n        run: echo a\n`),
    'a quoted if',
  );
  check(
    'release.yml',
    run("      - if: >-\n          contains(toJSON(secrets), 'x')\n        run: echo a\n"),
    'a folded if',
  );
  check(
    'release.yml',
    run("      - if: |\n          toJSON(secrets) != ''\n        run: echo a\n"),
    'a literal if',
  );
  for (const key of ['    secrets: inherit\n', '    Secrets: inherit\n', '    secrets:\n      token: x\n']) {
    check('release.yml', c2({ build: c2Build({ extra: key }) }), `job key ${JSON.stringify(key)}`);
  }
  check(
    'release.yml',
    run('      - run: |\n          echo a\n        env:\n          secrets: plain\n'),
    'a secrets key in the env sibling of a run block',
  );
  check('release.yml', run(`      - run: echo '$\{{ secrets.CANARY'\n`), 'an unterminated expression');
  check(
    'ci.yml',
    c2Ci({ steps: `      - run: echo '${E('toJSON(secrets)')}'\n` }),
    'toJSON(secrets) in a nonrelease workflow',
  );
  check(
    'release.yml',
    run(`      - run: "echo '${E('toJSON(\\u0073ecrets)')}'"\n`),
    'a YAML-escaped identifier',
  );
  check(
    'release.yml',
    run(`      - if: "contains(toJSON(\\u0073ecrets), 'x')"\n        run: echo a\n`),
    'a YAML-escaped identifier in a quoted if',
  );
  check('release.yml', run(`      - uses: ${E('secrets.CANARY')}\n`), 'an expression as the action');

  // Not references: the plain word, comments, and string literals.
  const build = (steps) => c2({ build: c2Build({ steps: `${C2_BUILD_STEPS}${steps}` }) });
  const fine = [
    '      - run: >-\n          node scripts/check.mjs npm-audit secrets clean-tree\n',
    '      # no secrets here\n      - name: check that no secrets leak\n        run: echo a\n',
    `      - run: echo "${E("format('{0}', 'secrets')")}"\n`,
    `      - run: echo "${E("format('{0}', 'secrets.CANARY')")}"\n`,
    "      - if: contains('secrets', 'x')\n        run: echo a\n",
    `      - run: echo "${E("format('it''s }} {0}', github.ref)")} and ${E('github.sha')}"\n`,
  ];
  for (const steps of fine) assert.deepEqual(checkWorkflow('release.yml', build(steps)), [], steps);
});

test('release rejects writes regardless of job shape or key order', async () => {
  const { checkWorkflow } = await import('../check-workflows.mjs');
  assert.deepEqual(checkWorkflow('release.yml', c2()), []);
  const afterSteps = c2({
    writer: c2Writer({
      body: `    needs: build\n    runs-on: ubuntu-24.04\n    steps:\n${C2_WRITER_STEPS}${JOB_WRITE}`,
    }),
  });
  rejected(checkWorkflow, 'release.yml', afterSteps, /write/i, 'permissions after steps');
  assert.deepEqual(
    checkWorkflow('release.yml', c2({ build: c2Build({ extra: '    container: node:24\n' }) })),
    [],
    'a read-only build job may run in a container',
  );
  const caller = (uses) =>
    c2({ writer: c2Writer({ body: `    needs: build\n${JOB_WRITE}    uses: ${uses}\n` }) });
  const cases = [
    ['a local reusable-workflow caller', placed(caller('./.github/workflows/x.yml'), 'release', 'uses: ./')],
    ['a remote reusable-workflow caller', caller(`owner/repo/.github/workflows/x.yml@${SHA}`)],
    ['a container', c2({ writer: c2Writer({ perms: JOB_WRITE, extra: '    container: node:24\n' }) })],
    [
      'services',
      c2({
        writer: c2Writer({
          perms: JOB_WRITE,
          extra: '    services:\n      db:\n        image: example/db:1\n',
        }),
      }),
    ],
    [
      'a strategy',
      c2({
        writer: c2Writer({
          perms: JOB_WRITE,
          extra: '    strategy:\n      fail-fast: false\n      max-parallel: 1\n',
        }),
      }),
    ],
    ['with', c2({ writer: c2Writer({ perms: JOB_WRITE, extra: '    with:\n      mode: draft\n' }) })],
    [
      'defaults',
      c2({
        writer: c2Writer({ perms: JOB_WRITE, extra: '    defaults:\n      run:\n        shell: bash\n' }),
      }),
    ],
    ['outputs', c2({ writer: c2Writer({ perms: JOB_WRITE, extra: '    outputs:\n      id: x\n' }) })],
    [
      'a local action step',
      c2({
        writer: c2Writer({
          perms: JOB_WRITE,
          steps: `      - uses: ./.github/actions/x\n${C2_WRITER_STEPS}`,
        }),
      }),
    ],
    [
      'a container before the permissions',
      c2({ writer: c2Writer({ perms: JOB_WRITE, before: '    container: node:24\n' }) }),
    ],
  ];
  for (const [what, text] of cases) {
    rejected(checkWorkflow, 'release.yml', text, /write/i, `write grant with ${what}`);
  }

  const secretAndWrite = c2({
    writer: c2Writer({
      perms: JOB_WRITE,
      steps: `${C2_WRITER_STEPS}      - run: echo '${E('secrets.CANARY_SIGN_KEY')}'\n`,
    }),
  });
  const combined = rejected(checkWorkflow, 'release.yml', secretAndWrite, /write/i, 'secret and write grant');
  flagged(combined, /secret/i, 'secret and write grant (secret)');
  quiet(combined, 'secret and write grant');
});
