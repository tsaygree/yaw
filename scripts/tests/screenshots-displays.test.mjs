// The Displays list pages of the visual check (DESIGN.md §4.7, §9.5): the open display row and the bar after "Use
// the settings above again", each with its browser-mode URL and render check. No Edge, Vite, server or files here.
import assert from 'node:assert/strict';
import { test } from 'node:test';

const MARKER = (n) => `${n}: the ${n} page is missing from the rendered page`;
const EXPANDED = 'displays-open: an expanded display row is missing from the rendered page';
const USE_AGAIN = 'displays-open: "Use the settings above again" is missing from the rendered page';
const USED_SHARED =
  'displays-undo: "Display 2 uses the shared Light settings again." is missing from the rendered page';
const UNDO = 'displays-undo: the Undo button is missing from the rendered page';

// A rendered page: the root's page marker (or none), then the body markup.
const page = (marker, body) =>
  `<html><body><div id="root"${marker === null ? '' : ` data-page="${marker}"`}>` +
  `<main class="window">${body}</main></div></body></html>`;

const OPEN_ROW =
  '<div class="drow"><button class="drow-head" aria-expanded="true" data-display="light:2">2 · OLED 27</button>' +
  '<button class="link">Use the settings above again</button></div>';
const UNDO_BAR =
  '<div class="infobar notice" role="status"><span class="grow">Display 2 uses the shared Light settings again.</span>' +
  '<button class="btn">Undo</button></div>';

test('displayPageUrl selects each display page', async () => {
  const screenshots = await import('../screenshots.mjs');
  const { displayPageUrl, DISPLAY_PAGES } = screenshots;
  assert.equal(
    displayPageUrl('http://127.0.0.1:4321', 'displays-open'),
    'http://127.0.0.1:4321/browser.html?page=displays-open',
  );
  assert.deepEqual(DISPLAY_PAGES, ['displays-open', 'displays-undo']);
});

test('displayPageFindings accepts the rendered display pages', async () => {
  const screenshots = await import('../screenshots.mjs');
  const { displayPageFindings } = screenshots;
  assert.deepEqual(displayPageFindings('displays-open', page('displays-open', OPEN_ROW)), []);
  assert.deepEqual(displayPageFindings('displays-undo', page('displays-undo', UNDO_BAR)), []);
});

test('displayPageFindings reports each missing part in order', async () => {
  const screenshots = await import('../screenshots.mjs');
  const { displayPageFindings } = screenshots;
  assert.deepEqual(displayPageFindings('displays-open', ''), [MARKER('displays-open'), EXPANDED, USE_AGAIN]);
  assert.deepEqual(displayPageFindings('displays-undo', ''), [MARKER('displays-undo'), USED_SHARED, UNDO]);
  assert.deepEqual(
    displayPageFindings(
      'displays-open',
      page('displays-open', OPEN_ROW.replace('aria-expanded="true"', 'aria-expanded="false"')),
    ),
    [EXPANDED],
  );
  assert.deepEqual(
    displayPageFindings('displays-undo', page('displays-undo', UNDO_BAR.replace('>Undo<', '>Undo all<'))),
    [UNDO],
  );
});
