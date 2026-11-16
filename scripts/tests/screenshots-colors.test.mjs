// The colors pages of the visual check (DESIGN.md §4.7, §9.2): their browser-mode URLs and the render check
// that each page, its palette and (for the picker page) the open picker are there. No Edge, Vite, server or
// files here.
import assert from 'node:assert/strict';
import { test } from 'node:test';

const MARKER = (name) => `${name}: the colors page is missing from the rendered page`;
const PALETTE = (name) => `${name}: the palette is missing from the rendered page`;
const DIALOG = (name) => `${name}: an open color picker is missing from the rendered page`;

// A rendered page: the root's page marker (or none), then the body markup.
const page = (marker, body) =>
  `<html><body><div id="root"${marker === null ? '' : ` data-page="${marker}"`}>` +
  `<main class="window">${body}</main></div></body></html>`;

const PALETTE_MARKUP = '<div class="pal-grid"><button type="button" class="sw"></button></div>';
const OPEN_DIALOG = '<dialog class="picker" open><h2>Custom color</h2></dialog>';

test('colorPageUrl selects each colors page', async () => {
  const screenshots = await import('../screenshots.mjs');
  const { colorPageUrl, COLOR_PAGES } = screenshots;
  assert.equal(
    colorPageUrl('http://127.0.0.1:4321', 'colors'),
    'http://127.0.0.1:4321/browser.html?page=colors',
  );
  assert.equal(
    colorPageUrl('http://127.0.0.1:4321', 'color-picker'),
    'http://127.0.0.1:4321/browser.html?page=color-picker',
  );
  assert.deepEqual(COLOR_PAGES, ['colors', 'color-picker']);
});

test('colorPageFindings accepts rendered colors pages', async () => {
  const screenshots = await import('../screenshots.mjs');
  const { colorPageFindings } = screenshots;
  assert.deepEqual(colorPageFindings('colors', page('colors', PALETTE_MARKUP)), []);
  assert.deepEqual(
    colorPageFindings('colors', page('colors', '<div class="row pal-grid wide"><button></button></div>')),
    [],
  );
  assert.deepEqual(colorPageFindings('color-picker', page('color-picker', PALETTE_MARKUP + OPEN_DIALOG)), []);
  assert.deepEqual(
    colorPageFindings(
      'color-picker',
      page('color-picker', `${PALETTE_MARKUP}<dialog class="picker" open=""><h2>Custom color</h2></dialog>`),
    ),
    [],
  );
});

test('colorPageFindings reports each missing structural part', async () => {
  const screenshots = await import('../screenshots.mjs');
  const { colorPageFindings } = screenshots;

  // Nothing rendered.
  assert.deepEqual(colorPageFindings('colors', ''), [MARKER('colors'), PALETTE('colors')]);
  assert.deepEqual(colorPageFindings('color-picker', ''), [
    MARKER('color-picker'),
    PALETTE('color-picker'),
    DIALOG('color-picker'),
  ]);

  // All but the marker: none, another page's marker, or the words only.
  for (const marker of [null, 'controls', 'color-picker']) {
    assert.deepEqual(
      colorPageFindings('colors', page(marker, PALETTE_MARKUP)),
      [MARKER('colors')],
      `${marker}`,
    );
  }
  for (const marker of [null, 'controls', 'colors']) {
    assert.deepEqual(
      colorPageFindings('color-picker', page(marker, PALETTE_MARKUP + OPEN_DIALOG)),
      [MARKER('color-picker')],
      `${marker}`,
    );
  }
  assert.deepEqual(colorPageFindings('colors', page(null, `<p>data-page colors</p>${PALETTE_MARKUP}`)), [
    MARKER('colors'),
  ]);

  // All but the palette: no grid, or the words only.
  for (const body of ['', '<p>pal-grid</p>', '<div class="palette"></div>']) {
    assert.deepEqual(colorPageFindings('colors', page('colors', body)), [PALETTE('colors')], body);
    assert.deepEqual(
      colorPageFindings('color-picker', page('color-picker', body + OPEN_DIALOG)),
      [PALETTE('color-picker')],
      body,
    );
  }

  // All but the open picker: no dialog, a closed one, or the words only.
  for (const body of ['', '<dialog class="picker"><h2>Custom color</h2></dialog>', '<p>open dialog</p>']) {
    assert.deepEqual(
      colorPageFindings('color-picker', page('color-picker', PALETTE_MARKUP + body)),
      [DIALOG('color-picker')],
      body,
    );
  }
  // The colors page needs no picker.
  assert.deepEqual(
    colorPageFindings('colors', page('colors', `${PALETTE_MARKUP}<dialog class="picker"></dialog>`)),
    [],
  );
});
