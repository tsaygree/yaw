// The window pages of the visual check (DESIGN.md §4.7, §9.1): the Reset dialog, About and the bar after a reset,
// each with its browser-mode URL and render check, and the placement check that each problem's text shows inside
// the element of its place. No Edge, Vite, server or files here.
import assert from 'node:assert/strict';
import { test } from 'node:test';

const MARKER = (n) => `${n}: the ${n} page is missing from the rendered page`;
const OPEN = (n) => `${n}: an open dialog is missing from the rendered page`;
const STILL = 'reset-done: a dialog is still open on the rendered page';
const TEXT = (n, t) => `${n}: "${t}" is missing from the rendered page`;

const RESET_TITLE = 'Reset all settings?';
const ABOUT_NAME = 'YAW (Yet Another Wallpaper)';
const DONE = 'All settings are back to their defaults.';

// A rendered page: the root's page marker (or none), then the body markup.
const page = (marker, body) =>
  `<html><body><div id="root"${marker === null ? '' : ` data-page="${marker}"`}>` +
  `<main class="window">${body}</main></div></body></html>`;

const RESET_BODY = '<dialog class="dialog" open=""><div class="dlg-title">Reset all settings?</div></dialog>';
const ABOUT_BUTTON = '<button class="link">About YAW</button>';
const DONE_BAR =
  '<div class="infobar notice" role="status"><span class="grow">All settings are back to their defaults.</span></div>';

const snap = (problems) => ({ status: { text: 'Ready' }, problems });

const w = { text: 'Notice & <b>', at: { kind: 'window' } };
const s = { text: 'Theme failed', at: { kind: 'schedule' } };
const t = { text: 'Start failed', at: { kind: 'startWithWindows' } };
const l = { text: 'Light folder', at: { kind: 'background', theme: 'light', display: null } };
const d = { text: 'Dark folder', at: { kind: 'background', theme: 'dark', display: 'X' } };

test('windowPageUrl selects each window page', async () => {
  const screenshots = await import('../screenshots.mjs');
  const { windowPageUrl, WINDOW_PAGES } = screenshots;
  assert.equal(
    windowPageUrl('http://127.0.0.1:4321', 'reset-done'),
    'http://127.0.0.1:4321/browser.html?page=reset-done',
  );
  assert.deepEqual(WINDOW_PAGES, ['reset', 'about', 'reset-done']);
});

test('windowPageFindings accepts the rendered window pages', async () => {
  const screenshots = await import('../screenshots.mjs');
  const { windowPageFindings } = screenshots;
  assert.deepEqual(windowPageFindings('reset', page('reset', RESET_BODY)), []);
  assert.deepEqual(
    windowPageFindings('about', page('about', `<dialog open><p>${ABOUT_NAME}</p></dialog>${ABOUT_BUTTON}`)),
    [],
  );
  assert.deepEqual(windowPageFindings('reset-done', page('reset-done', DONE_BAR)), []);
  assert.deepEqual(
    windowPageFindings('reset-done', page('reset-done', `${DONE_BAR}<dialog class="dialog"></dialog>`)),
    [],
  );
});

test('windowPageFindings reports each missing part in order', async () => {
  const screenshots = await import('../screenshots.mjs');
  const { windowPageFindings } = screenshots;

  // Nothing rendered.
  assert.deepEqual(windowPageFindings('reset', ''), [
    MARKER('reset'),
    OPEN('reset'),
    TEXT('reset', RESET_TITLE),
  ]);

  // All but the marker: another page's marker, or none.
  for (const marker of ['about', null]) {
    assert.deepEqual(windowPageFindings('reset', page(marker, RESET_BODY)), [MARKER('reset')], `${marker}`);
  }

  // All but the open dialog: a closed dialog, or the words only.
  assert.deepEqual(
    windowPageFindings(
      'reset',
      page('reset', `<dialog class="dialog"><div class="dlg-title">${RESET_TITLE}</div></dialog>`),
    ),
    [OPEN('reset')],
  );
  assert.deepEqual(
    windowPageFindings(
      'reset',
      page('reset', `<p>dialog open</p><div class="dlg-title">${RESET_TITLE}</div>`),
    ),
    [OPEN('reset')],
  );

  // All but the title.
  assert.deepEqual(windowPageFindings('reset', page('reset', '<dialog class="dialog" open=""></dialog>')), [
    TEXT('reset', RESET_TITLE),
  ]);

  // About without its name, and with nothing rendered.
  assert.deepEqual(windowPageFindings('about', page('about', `<dialog open></dialog>${ABOUT_BUTTON}`)), [
    TEXT('about', ABOUT_NAME),
  ]);
  assert.deepEqual(windowPageFindings('about', ''), [
    MARKER('about'),
    OPEN('about'),
    TEXT('about', ABOUT_NAME),
  ]);

  // The bar after a reset: nothing rendered, or a dialog still open.
  assert.deepEqual(windowPageFindings('reset-done', ''), [MARKER('reset-done'), TEXT('reset-done', DONE)]);
  assert.deepEqual(
    windowPageFindings('reset-done', page('reset-done', `${DONE_BAR}<dialog open></dialog>`)),
    [STILL],
  );
});

test('problemPlace names the place of each problem', async () => {
  const screenshots = await import('../screenshots.mjs');
  const { problemPlace } = screenshots;
  assert.equal(problemPlace({ at: { kind: 'background', theme: 'light', display: null } }), 'light');
  assert.equal(problemPlace({ at: { kind: 'background', theme: 'dark', display: 'DISPLAY-1' } }), 'dark');
  for (const kind of ['schedule', 'startWithWindows', 'window']) {
    assert.equal(problemPlace({ at: { kind } }), kind);
  }
});

test('placementFindings accepts problems at their places', async () => {
  const screenshots = await import('../screenshots.mjs');
  const { placementFindings } = screenshots;
  const dom =
    '<div class="infobar window-problem" data-problem-at="window"><svg></svg><span class="grow">Notice &amp; ' +
    '&lt;b&gt;</span></div>' +
    '<ul class="problems"><li class="warn" data-problem-at="schedule"><span>Theme failed</span></li></ul>' +
    '<li data-problem-at=startWithWindows class="warn"><span>Start failed</span><button class="btn sm">Open ' +
    'Settings</button></li>' +
    "<LI DATA-PROBLEM-AT='light'><span>Light folder</span></LI>" +
    '<li class="warn" data-problem-at="dark">Dark folder</li>';
  assert.deepEqual(placementFindings('problems', snap([w, s, t, l, d]), dom), []);
  assert.deepEqual(placementFindings('normal', snap([]), ''), []);
});

test('placementFindings reports each problem not at its place', async () => {
  const screenshots = await import('../screenshots.mjs');
  const { placementFindings } = screenshots;
  const SCHEDULED = '<li data-problem-at="schedule">Theme failed</li>';
  const LIGHT_MISSING = ['x: problem 2 is not shown at light'];

  // Light's text nowhere, in Dark's element, outside any place, or after its element's close.
  assert.deepEqual(placementFindings('x', snap([s, l]), SCHEDULED), LIGHT_MISSING);
  assert.deepEqual(
    placementFindings('x', snap([s, l]), `${SCHEDULED}<li data-problem-at="dark">Light folder</li>`),
    LIGHT_MISSING,
  );
  assert.deepEqual(placementFindings('x', snap([s, l]), `${SCHEDULED}<p>Light folder</p>`), LIGHT_MISSING);
  assert.deepEqual(
    placementFindings('x', snap([s, l]), `${SCHEDULED}<li data-problem-at="light"></li><p>Light folder</p>`),
    LIGHT_MISSING,
  );

  // Both texts missing.
  assert.deepEqual(placementFindings('x', snap([s, l]), ''), [
    'x: problem 1 is not shown at schedule',
    'x: problem 2 is not shown at light',
  ]);

  // The text unescaped: not what the page would show.
  assert.deepEqual(placementFindings('x', snap([w]), '<div data-problem-at="window">Notice & <b></div>'), [
    'x: problem 1 is not shown at window',
  ]);
});
