// The pure parts of the screenshot script (DESIGN.md §4.7 visual check): arguments, Edge's command line, page
// URLs, the render check and the static file server's paths and headers. No Edge, Vite, server or files here.
import assert from 'node:assert/strict';
import path from 'node:path';
import { test } from 'node:test';
import { CSP } from '../check-webview.mjs';

const USAGE = 'Usage: node scripts/screenshots.mjs --out <folder> [--fixture <name>]... [--browser <path>]';

// Synthetic absolute folders, built with the native path functions so the tests run on any platform.
const root = path.resolve(path.sep, 'synthetic', 'yaw');
const outside = path.resolve(path.sep, 'synthetic', 'shots');
const site = path.resolve(path.sep, 'synthetic', 'temp', 'site');

const isUsageError = (error) => error instanceof Error && error.message.includes(USAGE);

const COMMON = (profile) => [
  '--headless',
  '--disable-gpu',
  '--hide-scrollbars',
  '--no-first-run',
  '--no-default-browser-check',
  '--disable-extensions',
  '--disable-sync',
  '--disable-background-networking',
  '--disable-component-update',
  `--user-data-dir=${profile}`,
  '--window-size=1080,800',
  '--virtual-time-budget=5000',
];

test('arguments require an external output and preserve selections', async () => {
  const { parseArgs } = await import('../screenshots.mjs');
  assert.deepEqual(parseArgs(['--out', outside], root), { out: outside, fixtures: [], browser: null });

  const browser = path.win32.join('C:\\', 'Program Files', 'Edge Test', 'msedge.exe');
  assert.deepEqual(
    parseArgs(['--fixture', 'paused', '--out', outside, '--fixture', 'normal', '--browser', browser], root),
    { out: outside, fixtures: ['paused', 'normal'], browser },
  );

  const spaced = path.resolve(path.sep, 'synthetic', 'my shots', 'run 1');
  assert.deepEqual(parseArgs(['--out', spaced, '--fixture', 'manual-switch'], root), {
    out: spaced,
    fixtures: ['manual-switch'],
    browser: null,
  });

  const relative = parseArgs(['--out', 'relative shots'], root);
  assert.ok(path.isAbsolute(relative.out));
  assert.equal(relative.out, path.resolve('relative shots'));
});

test('invalid arguments fail with usage before work', async () => {
  const { parseArgs } = await import('../screenshots.mjs');
  const browser = path.resolve(path.sep, 'synthetic', 'msedge.exe');
  const cases = [
    [],
    ['--fixture', 'paused'],
    ['--browser', browser],
    ['--out'],
    ['--out', outside, '--fixture'],
    ['--out', outside, '--browser'],
    ['--fixture', '--out', outside],
    ['--browser', '--out', outside],
    ['--out', ''],
    ['--out', outside, '--fixture', ''],
    ['--out', outside, '--browser', ''],
    ['--out', '--fixture', 'paused'],
    ['--out', outside, '--fixture', '--browser', browser],
    ['--out', outside, '--browser', '--fixture', 'paused'],
    ['--out', outside, '--verbose'],
    ['--out', outside, 'paused'],
    ['paused', '--out', outside],
    ['--out', outside, '--out', path.resolve(path.sep, 'synthetic', 'other')],
    ['--out', outside, '--browser', browser, '--browser', browser],
  ];
  for (const args of cases) {
    assert.throws(() => parseArgs(args, root), isUsageError, JSON.stringify(args));
  }
});

test('output containment rejects root and descendants but accepts siblings', async () => {
  const { parseArgs } = await import('../screenshots.mjs');
  const inside = [
    root,
    `${root}${path.sep}`,
    path.join(root, 'child'),
    [root, 'child', '..', 'shots'].join(path.sep),
  ];
  for (const out of inside) {
    assert.throws(() => parseArgs(['--out', out], root), isUsageError, out);
  }

  const sibling = `${root}-shots`;
  assert.deepEqual(parseArgs(['--out', sibling], root), { out: sibling, fixtures: [], browser: null });

  const escaped = [root, '..', 'outside'].join(path.sep);
  assert.deepEqual(parseArgs(['--out', escaped], root), {
    out: path.resolve(escaped),
    fixtures: [],
    browser: null,
  });
  assert.equal(path.resolve(escaped), path.resolve(path.sep, 'synthetic', 'outside'));
});

test('Edge candidates use Windows paths and skip unset roots', async () => {
  const { edgeCandidates } = await import('../screenshots.mjs');
  assert.deepEqual(
    edgeCandidates({ 'ProgramFiles(x86)': 'X:\\', ProgramFiles: 'Y:\\', LOCALAPPDATA: 'Z:\\' }),
    [
      'X:\\Microsoft\\Edge\\Application\\msedge.exe',
      'Y:\\Microsoft\\Edge\\Application\\msedge.exe',
      'Z:\\Microsoft\\Edge\\Application\\msedge.exe',
    ],
  );
  assert.deepEqual(edgeCandidates({}), []);
  assert.deepEqual(edgeCandidates({ ProgramFiles: 'Y:\\' }), [
    'Y:\\Microsoft\\Edge\\Application\\msedge.exe',
  ]);
  assert.deepEqual(edgeCandidates({ 'ProgramFiles(x86)': '', ProgramFiles: 'Y:\\', LOCALAPPDATA: '' }), [
    'Y:\\Microsoft\\Edge\\Application\\msedge.exe',
  ]);
});

test('Edge arguments force a separate headless light DOM run', async () => {
  const { edgeArgs } = await import('../screenshots.mjs');
  const profile = path.resolve(path.sep, 'synthetic', 'temp dir', 'profile 1');
  const url = 'http://127.0.0.1:4321/browser.html?fixture=normal';
  const expected = [...COMMON(profile), '--blink-settings=preferredColorScheme=1', '--dump-dom', url];
  assert.deepEqual(edgeArgs({ profile, url, scheme: 'light' }), expected);
  assert.deepEqual(edgeArgs({ profile, url, scheme: 'light', screenshot: null }), expected);
  const args = edgeArgs({ profile, url, scheme: 'light' });
  assert.equal(args.filter((a) => a.startsWith('--user-data-dir=')).length, 1);
  assert.equal(args.at(-1), url);
});

test('Edge arguments capture the requested scheme and file', async () => {
  const { edgeArgs } = await import('../screenshots.mjs');
  const profile = path.resolve(path.sep, 'synthetic', 'temp dir', 'profile 2');
  const url = 'http://127.0.0.1:4321/browser.html?fixture=paused';
  const dark = path.resolve(path.sep, 'synthetic', 'temp dir', 'paused dark.png');
  const darkArgs = edgeArgs({ profile, url, scheme: 'dark', screenshot: dark });
  assert.deepEqual(darkArgs, [
    ...COMMON(profile),
    '--blink-settings=preferredColorScheme=0',
    `--screenshot=${dark}`,
    url,
  ]);
  assert.ok(!darkArgs.includes('--dump-dom'));

  const light = path.resolve(path.sep, 'synthetic', 'temp dir', 'paused light.png');
  assert.deepEqual(edgeArgs({ profile, url, scheme: 'light', screenshot: light }), [
    ...COMMON(profile),
    '--blink-settings=preferredColorScheme=1',
    `--screenshot=${light}`,
    url,
  ]);
});

test('page URLs encode fixture names', async () => {
  const { pageUrl } = await import('../screenshots.mjs');
  const origin = 'http://127.0.0.1:4321';
  assert.equal(pageUrl(origin, 'paused'), 'http://127.0.0.1:4321/browser.html?fixture=paused');

  const name = 'a b/?#&';
  const url = pageUrl(origin, name);
  assert.equal(url, `http://127.0.0.1:4321/browser.html?fixture=${encodeURIComponent(name)}`);
  const parsed = new URL(url);
  assert.equal(parsed.pathname, '/browser.html');
  assert.equal(parsed.hash, '');
  assert.deepEqual([...parsed.searchParams.keys()], ['fixture']);
  assert.equal(parsed.searchParams.get('fixture'), name);
});

test('render check requires status and every problem in order', async () => {
  const { renderFindings } = await import('../screenshots.mjs');
  const snapshot = { status: { text: 'Ready' }, problems: [{ text: 'First' }, { text: 'Second' }] };
  const page = (...texts) => `<main>${texts.map((t) => `<p>${t}</p>`).join('')}</main>`;
  const status = 'normal: status text is missing from the rendered page';
  const problem = (n) => `normal: problem ${n} text is missing from the rendered page`;

  assert.deepEqual(renderFindings('normal', snapshot, page('Ready', 'First', 'Second')), []);
  assert.deepEqual(renderFindings('normal', snapshot, page('First', 'Second')), [status]);
  assert.deepEqual(renderFindings('normal', snapshot, page('Ready', 'Second')), [problem(1)]);
  assert.deepEqual(renderFindings('normal', snapshot, page('Ready', 'First')), [problem(2)]);
  assert.deepEqual(renderFindings('normal', snapshot, page()), [status, problem(1), problem(2)]);

  const quiet = { status: { text: 'Ready' }, problems: [] };
  assert.deepEqual(renderFindings('paused', quiet, page('Ready')), []);
  assert.deepEqual(renderFindings('paused', quiet, page('Other')), [
    'paused: status text is missing from the rendered page',
  ]);
});

test('render check matches HTML-escaped text', async () => {
  const { renderFindings } = await import('../screenshots.mjs');
  const snapshot = { status: { text: 'A & B < C > D' }, problems: [{ text: 'x<y & z>w' }] };
  const statusHtml = '<p class="status">A &amp; B &lt; C &gt; D</p>';
  const problemHtml = '<ul class="problems"><li>x&lt;y &amp; z&gt;w</li></ul>';

  assert.deepEqual(renderFindings('broken-config', snapshot, `<main>${statusHtml}${problemHtml}</main>`), []);
  assert.deepEqual(renderFindings('broken-config', snapshot, `<main>${problemHtml}</main>`), [
    'broken-config: status text is missing from the rendered page',
  ]);
  assert.deepEqual(renderFindings('broken-config', snapshot, `<main>${statusHtml}</main>`), [
    'broken-config: problem 1 text is missing from the rendered page',
  ]);
});

test('site paths stay inside the build', async () => {
  const { siteFile } = await import('../screenshots.mjs');
  assert.equal(siteFile(site, '/browser.html'), path.join(site, 'browser.html'));
  assert.equal(siteFile(site, '/assets/app.js'), path.join(site, 'assets', 'app.js'));
  assert.equal(siteFile(site, '/assets/app%20one.js'), path.join(site, 'assets', 'app one.js'));
  assert.equal(siteFile(site, '/nested/../app.js'), path.join(site, 'app.js'));

  const refused = [
    '/',
    '/.',
    'browser.html',
    'assets/app.js',
    '/../outside',
    '/%2e%2e/outside',
    '/..%2foutside',
    `/../${path.basename(site)}-other/app.js`,
    '/%',
    '/%E0%A4%A',
    '/%00',
  ];
  if (process.platform === 'win32') refused.push('/..%5coutside', '/assets%5c..%5c..%5coutside');
  for (const urlPath of refused) {
    assert.equal(siteFile(site, urlPath), null, urlPath);
  }
});

test('responses use the app CSP and static-file MIME types', async () => {
  const { responseHeaders } = await import('../screenshots.mjs');
  const cases = [
    ['browser.html', 'text/html; charset=utf-8'],
    ['app.js', 'text/javascript; charset=utf-8'],
    ['app.JS', 'text/javascript; charset=utf-8'],
    ['styles.css', 'text/css; charset=utf-8'],
    ['icon.svg', 'image/svg+xml'],
    ['icon.png', 'image/png'],
    ['data.json', 'application/json; charset=utf-8'],
    ['font.woff2', 'font/woff2'],
    ['blob.bin', 'application/octet-stream'],
  ];
  for (const [name, type] of cases) {
    const headers = responseHeaders(path.join(site, 'assets', name));
    assert.equal(headers['content-type'], type, name);
    assert.equal(headers['content-security-policy'], CSP, name);
  }
});
