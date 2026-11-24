// Browser-mode capture tool. Temporary builds and profiles belong only to this invocation.
import { spawn, spawnSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import { copyFile, mkdir, mkdtemp, readdir, readFile, rm, stat } from 'node:fs/promises';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { CSP } from './check-webview.mjs';
import { isMain, ROOT, report } from './lib.mjs';

const USAGE = 'Usage: node scripts/screenshots.mjs --out <folder> [--fixture <name>]... [--browser <path>]';
const below = (root, file) => {
  const relative = path.relative(root, file);
  return (
    relative !== '' &&
    relative !== '..' &&
    !relative.startsWith(`..${path.sep}`) &&
    !path.isAbsolute(relative)
  );
};

export function parseArgs(argv, root) {
  let out = null;
  let browser = null;
  const fixtures = [];
  const invalid = (message) => {
    throw new Error(`${message}\n${USAGE}`);
  };
  for (let i = 0; i < argv.length; i += 2) {
    const flag = argv[i];
    if (!['--out', '--fixture', '--browser'].includes(flag)) invalid(`Unknown argument: ${flag}`);
    const value = argv[i + 1];
    if (!value || value.startsWith('--')) invalid(`Missing value for ${flag}`);
    if (flag === '--fixture') fixtures.push(value);
    else if (flag === '--out') {
      if (out !== null) invalid('Duplicate --out');
      out = path.resolve(value);
    } else {
      if (browser !== null) invalid('Duplicate --browser');
      browser = value;
    }
  }
  if (out === null) invalid('Missing --out');
  if (path.relative(path.resolve(root), out) === '' || below(path.resolve(root), out))
    invalid('--out must be outside the repository');
  return { out, fixtures, browser };
}

export function edgeCandidates(env) {
  return ['ProgramFiles(x86)', 'ProgramFiles', 'LOCALAPPDATA'].flatMap((key) =>
    env[key] ? [path.win32.join(env[key], 'Microsoft', 'Edge', 'Application', 'msedge.exe')] : [],
  );
}

export function edgeArgs({ profile, url, scheme, screenshot }) {
  return [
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
    `--blink-settings=preferredColorScheme=${scheme === 'light' ? 1 : 0}`,
    screenshot ? `--screenshot=${screenshot}` : '--dump-dom',
    url,
  ];
}

export function pageUrl(origin, name) {
  return `${origin}/browser.html?fixture=${encodeURIComponent(name)}`;
}

export function controlsUrl(origin) {
  return `${origin}/browser.html?page=controls`;
}

export function controlsFindings(dom) {
  return dom.includes('data-page="controls"')
    ? []
    : ['controls: the controls page is missing from the rendered page'];
}

export const COLOR_PAGES = ['colors', 'color-picker'];
export function colorPageUrl(origin, name) {
  return origin + '/browser.html?page=' + encodeURIComponent(name);
}
export function colorPageFindings(name, dom) {
  const tags = [...dom.matchAll(/<([a-z][\w-]*)\b([^<>]*)>/gi)].map((match) => {
    const attributes = new Map();
    for (const attr of match[2].matchAll(/([^\s=/>]+)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+)))?/g))
      attributes.set(attr[1].toLowerCase(), attr[2] ?? attr[3] ?? attr[4] ?? '');
    return { name: match[1].toLowerCase(), attributes };
  });
  const findings = [];
  if (!tags.some((tag) => tag.attributes.get('data-page') === name))
    findings.push(name + ': the colors page is missing from the rendered page');
  if (!tags.some((tag) => (tag.attributes.get('class') ?? '').split(/\s+/).includes('pal-grid')))
    findings.push(name + ': the palette is missing from the rendered page');
  if (name === 'color-picker' && !tags.some((tag) => tag.name === 'dialog' && tag.attributes.has('open')))
    findings.push(name + ': an open color picker is missing from the rendered page');
  return findings;
}

// The tags of a rendered page, each with its lowercased name, its attributes and where it ends.
function tagsOf(dom) {
  return [...dom.matchAll(/<([a-z][\w-]*)\b([^<>]*)>/gi)].map((match) => {
    const attributes = new Map();
    for (const attr of match[2].matchAll(/([^\s=/>]+)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+)))?/g))
      attributes.set(attr[1].toLowerCase(), attr[2] ?? attr[3] ?? attr[4] ?? '');
    return { name: match[1].toLowerCase(), attributes, end: match.index + match[0].length };
  });
}

// A text as it appears in a serialized page.
const escapeText = (text) => text.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;');

export const THEME_PAGE = 'theme';
export function themePageUrl(origin) {
  return origin + '/browser.html?page=theme';
}
export function themePageFindings(dom) {
  const tags = tagsOf(dom);
  const hasClass = (name) =>
    tags.some((tag) => (tag.attributes.get('class') ?? '').split(/\s+/).includes(name));
  const findings = [];
  if (!tags.some((tag) => tag.attributes.get('data-page') === THEME_PAGE))
    findings.push('theme: the theme page is missing from the rendered page');
  if (!hasClass('pv')) findings.push('theme: the preview is missing from the rendered page');
  if (!hasClass('path')) findings.push('theme: the picture field is missing from the rendered page');
  return findings;
}

// The window pages of DESIGN.md §9.1, each with the text it must show.
const WINDOW_PAGE_TEXT = {
  reset: 'Reset all settings?',
  about: 'YAW (Yet Another Wallpaper)',
  'reset-done': 'All settings are back to their defaults.',
};
export const WINDOW_PAGES = ['reset', 'about', 'reset-done'];
export function windowPageUrl(origin, name) {
  return `${origin}/browser.html?page=${encodeURIComponent(name)}`;
}
export function windowPageFindings(name, dom) {
  const tags = tagsOf(dom);
  const openDialog = tags.some((tag) => tag.name === 'dialog' && tag.attributes.has('open'));
  const text = WINDOW_PAGE_TEXT[name];
  const findings = [];
  if (!tags.some((tag) => tag.attributes.get('data-page') === name))
    findings.push(`${name}: the ${name} page is missing from the rendered page`);
  if (name === 'reset-done') {
    if (openDialog) findings.push('reset-done: a dialog is still open on the rendered page');
  } else if (!openDialog) findings.push(`${name}: an open dialog is missing from the rendered page`);
  if (!dom.includes(escapeText(text))) findings.push(`${name}: "${text}" is missing from the rendered page`);
  return findings;
}

export const DISPLAY_PAGES = ['displays-open', 'displays-undo'];
export function displayPageUrl(origin, name) {
  return `${origin}/browser.html?page=${encodeURIComponent(name)}`;
}
const USE_AGAIN_TEXT = 'Use the settings above again';
const USED_SHARED_TEXT = 'Display 2 uses the shared Light settings again.';
export function displayPageFindings(name, dom) {
  const tags = tagsOf(dom);
  const findings = [];
  if (!tags.some((tag) => tag.attributes.get('data-page') === name))
    findings.push(`${name}: the ${name} page is missing from the rendered page`);
  if (name === 'displays-open') {
    if (!tags.some((tag) => tag.attributes.get('aria-expanded') === 'true'))
      findings.push('displays-open: an expanded display row is missing from the rendered page');
    if (!dom.includes(escapeText(USE_AGAIN_TEXT)))
      findings.push(`displays-open: "${USE_AGAIN_TEXT}" is missing from the rendered page`);
  }
  if (name === 'displays-undo') {
    if (!dom.includes(escapeText(USED_SHARED_TEXT)))
      findings.push(`displays-undo: "${USED_SHARED_TEXT}" is missing from the rendered page`);
    const buttons = [...dom.matchAll(/<button\b[^>]*>([\s\S]*?)<\/button>/g)].map((match) => match[1].trim());
    if (!buttons.includes('Undo'))
      findings.push('displays-undo: the Undo button is missing from the rendered page');
  }
  return findings;
}

export function renderFindings(name, snapshot, dom) {
  const findings = [];
  if (!dom.includes(escapeText(snapshot.status.text)))
    findings.push(`${name}: status text is missing from the rendered page`);
  snapshot.problems.forEach((problem, index) => {
    if (!dom.includes(escapeText(problem.text)))
      findings.push(`${name}: problem ${index + 1} text is missing from the rendered page`);
  });
  return findings;
}

export function problemPlace(problem) {
  return problem.at.kind === 'background' ? problem.at.theme : problem.at.kind;
}

// Each problem must show inside an element marked with its place (DESIGN.md §9.1).
export function placementFindings(name, snapshot, dom) {
  const tags = tagsOf(dom);
  const findings = [];
  snapshot.problems.forEach((problem, index) => {
    const place = problemPlace(problem);
    const text = escapeText(problem.text);
    const shown = tags.some((tag) => {
      if (tag.attributes.get('data-problem-at') !== place) return false;
      const rest = dom.slice(tag.end);
      const close = rest.search(new RegExp(`</${tag.name}\\s*>`, 'i'));
      return close !== -1 && rest.slice(0, close).includes(text);
    });
    if (!shown) findings.push(`${name}: problem ${index + 1} is not shown at ${place}`);
  });
  return findings;
}

export function siteFile(site, urlPath) {
  if (!urlPath.startsWith('/')) return null;
  try {
    const decoded = decodeURIComponent(urlPath);
    if (decoded.includes('\0')) return null;
    const file = path.resolve(site, `.${decoded}`);
    return below(path.resolve(site), file) ? file : null;
  } catch {
    return null;
  }
}

export function responseHeaders(file) {
  const types = {
    '.html': 'text/html; charset=utf-8',
    '.js': 'text/javascript; charset=utf-8',
    '.css': 'text/css; charset=utf-8',
    '.svg': 'image/svg+xml',
    '.png': 'image/png',
    '.json': 'application/json; charset=utf-8',
    '.woff2': 'font/woff2',
  };
  return {
    'content-type': types[path.extname(file).toLowerCase()] ?? 'application/octet-stream',
    'content-security-policy': CSP,
  };
}

function runEdge(browser, args, label) {
  return new Promise((resolve, reject) => {
    const child = spawn(browser, args, {
      shell: false,
      windowsHide: true,
      stdio: ['ignore', 'pipe', 'pipe'],
    });
    let stdout = '';
    let stderr = '';
    let timedOut = false;
    const timer = setTimeout(() => {
      timedOut = true;
      child.kill();
    }, 60_000);
    child.stdout.setEncoding('utf8').on('data', (chunk) => {
      stdout += chunk;
    });
    child.stderr.setEncoding('utf8').on('data', (chunk) => {
      stderr += chunk;
    });
    child.on('error', (error) => {
      clearTimeout(timer);
      reject(new Error(`${label}: ${error.message}`));
    });
    child.on('close', (code, signal) => {
      clearTimeout(timer);
      if (timedOut) reject(new Error(`${label}: Edge timed out after 60 seconds`));
      else if (code !== 0) reject(new Error(`${label}: Edge failed (${signal ?? code}): ${stderr}`));
      else resolve(stdout);
    });
  });
}

function serve(site, findings) {
  const server = createServer(async (request, response) => {
    try {
      if (!['GET', 'HEAD'].includes(request.method)) {
        response.writeHead(405, { allow: 'GET, HEAD' }).end();
        return;
      }
      const file = siteFile(site, new URL(request.url, 'http://127.0.0.1').pathname);
      if (!file || !(await stat(file)).isFile()) {
        response.writeHead(404).end();
        return;
      }
      const data = await readFile(file);
      response.writeHead(200, responseHeaders(file));
      response.end(request.method === 'HEAD' ? undefined : data);
    } catch {
      response.writeHead(404).end();
    }
  });
  server.on('clientError', (_error, socket) => {
    socket.end('HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\n');
  });
  server.on('error', (error) => {
    findings.push(`server: ${error.message}`);
  });
  return server;
}

async function main() {
  let options;
  let fixtures;
  let selected;
  try {
    options = parseArgs(process.argv.slice(2), ROOT);
  } catch (error) {
    console.error(error.message);
    process.exitCode = 2;
    return;
  }
  try {
    const folder = path.join(ROOT, 'ui', 'src', 'contract', 'fixtures');
    const files = (await readdir(folder)).filter((name) => name.endsWith('.json')).sort();
    fixtures = new Map(
      await Promise.all(
        files.map(async (file) => [
          file.slice(0, -5),
          JSON.parse(await readFile(path.join(folder, file), 'utf8')),
        ]),
      ),
    );
    selected = options.fixtures.length ? [...new Set(options.fixtures)] : [...fixtures.keys()];
    const unknown = selected.filter((name) => !fixtures.has(name));
    if (unknown.length) {
      console.error(
        `Unknown fixture: ${unknown.join(', ')}. Known fixtures: ${[...fixtures.keys()].join(', ')}`,
      );
      process.exitCode = 2;
      return;
    }
  } catch (error) {
    report('screenshots', [error.message]);
    return;
  }
  const findings = [];
  let temp;
  let server;
  try {
    const browser = options.browser ?? edgeCandidates(process.env).find((file) => existsSync(file));
    if (!browser) throw new Error('Edge not found; supply --browser <path>');
    const manifest = path.join(ROOT, 'ui', 'node_modules', 'vite', 'package.json');
    if (!existsSync(manifest)) throw new Error('Vite not found; run: node scripts/check.mjs ui-install');
    const bins = JSON.parse(await readFile(manifest, 'utf8')).bin;
    const entry = typeof bins === 'string' ? bins : bins?.vite;
    if (!entry) throw new Error('Vite launcher not found; run: node scripts/check.mjs ui-install');
    temp = await mkdtemp(path.join(tmpdir(), 'yaw-screenshots-'));
    const site = path.join(temp, 'site');
    const build = spawnSync(
      process.execPath,
      [
        path.join(path.dirname(manifest), entry),
        'build',
        '--mode',
        'browser',
        '--outDir',
        site,
        '--emptyOutDir',
        '--logLevel',
        'warn',
      ],
      { cwd: path.join(ROOT, 'ui'), encoding: 'utf8', windowsHide: true },
    );
    if (build.error || build.status !== 0)
      throw new Error(`browser build failed: ${build.error?.message ?? build.stderr ?? build.stdout}`);
    server = serve(site, findings);
    await new Promise((resolve, reject) => {
      server.once('error', reject);
      server.listen(0, '127.0.0.1', resolve);
    });
    const origin = `http://127.0.0.1:${server.address().port}`;
    // Every fixture asked for, then (in a run without --fixture) the controls page of §9.6, the colors pages, the
    // theme page, the window pages and the display pages. The names "controls", "colors", "color-picker", "theme",
    // "reset", "about", "reset-done", "displays-open" and "displays-undo" are reserved for those pages' output files.
    const pages = selected.map((name) => ({
      name,
      url: pageUrl(origin, name),
      check: (dom) => [
        ...renderFindings(name, fixtures.get(name), dom),
        ...placementFindings(name, fixtures.get(name), dom),
      ],
    }));
    if (options.fixtures.length === 0) {
      pages.push({ name: 'controls', url: controlsUrl(origin), check: controlsFindings });
      for (const name of COLOR_PAGES)
        pages.push({ name, url: colorPageUrl(origin, name), check: (dom) => colorPageFindings(name, dom) });
      pages.push({ name: THEME_PAGE, url: themePageUrl(origin), check: themePageFindings });
      for (const name of WINDOW_PAGES)
        pages.push({ name, url: windowPageUrl(origin, name), check: (dom) => windowPageFindings(name, dom) });
      for (const name of DISPLAY_PAGES)
        pages.push({
          name,
          url: displayPageUrl(origin, name),
          check: (dom) => displayPageFindings(name, dom),
        });
    }
    let run = 0;
    for (const { name, url, check } of pages) {
      for (const kind of ['dom', 'light', 'dark']) {
        const scheme = kind === 'dark' ? 'dark' : 'light';
        const label = `${name}/${scheme}/${kind}`;
        try {
          const profile = path.join(temp, `profile-${run++}`);
          const screenshot = kind === 'dom' ? null : path.join(temp, `${name}-${scheme}.png`);
          const dom = await runEdge(browser, edgeArgs({ profile, url, scheme, screenshot }), label);
          if (kind === 'dom') findings.push(...check(dom));
          else {
            if (!(await stat(screenshot)).isFile() || (await stat(screenshot)).size === 0)
              throw new Error('fresh screenshot is missing or empty');
            await mkdir(options.out, { recursive: true });
            const output = path.join(options.out, `${name}-${scheme}.png`);
            await copyFile(screenshot, output);
            console.log(output);
          }
        } catch (error) {
          findings.push(`${label}: ${error.message}`);
        }
      }
    }
  } catch (error) {
    findings.push(error.message);
  } finally {
    if (server?.listening) await new Promise((resolve) => server.close(resolve));
    if (temp) {
      try {
        await rm(temp, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
      } catch (error) {
        findings.push(`temporary cleanup: ${error.message}`);
      }
    }
  }
  report('screenshots', findings);
}

if (isMain(import.meta.url)) await main();
