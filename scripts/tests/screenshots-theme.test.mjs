// The theme page of the visual check (DESIGN.md §4.7, §9.2): its browser-mode URL and the render check that the
// page, its preview and its picture field are there. No Edge, Vite, server or files here.
import assert from 'node:assert/strict';
import { test } from 'node:test';

const MARKER = 'theme: the theme page is missing from the rendered page';
const PREVIEW = 'theme: the preview is missing from the rendered page';
const FIELD = 'theme: the picture field is missing from the rendered page';

// A rendered page: the root's page marker (or none), then the body markup.
const page = (marker, body) =>
  `<html><body><div id="root"${marker === null ? '' : ` data-page="${marker}"`}>` +
  `<main class="window">${body}</main></div></body></html>`;

const PREVIEW_MARKUP = '<div class="pv"><svg class="bg"></svg></div>';
const FIELD_MARKUP = '<div class="path"><span class="path-text">x</span></div>';

test('themePageUrl selects the theme page', async () => {
  const screenshots = await import('../screenshots.mjs');
  const { themePageUrl, THEME_PAGE } = screenshots;
  assert.equal(themePageUrl('http://127.0.0.1:4321'), 'http://127.0.0.1:4321/browser.html?page=theme');
  assert.equal(THEME_PAGE, 'theme');
});

test('themePageFindings accepts a rendered theme page', async () => {
  const screenshots = await import('../screenshots.mjs');
  const { themePageFindings } = screenshots;
  assert.deepEqual(themePageFindings(page('theme', PREVIEW_MARKUP + FIELD_MARKUP)), []);
  assert.deepEqual(
    themePageFindings(page('theme', `<div class="card pv wide"></div><div class='row path'></div>`)),
    [],
  );
  assert.deepEqual(
    themePageFindings(
      `<html><body><div id="root" data-page=theme><main class="window">${PREVIEW_MARKUP}${FIELD_MARKUP}` +
        '</main></div></body></html>',
    ),
    [],
  );
});

test('themePageFindings reports each missing part in order', async () => {
  const screenshots = await import('../screenshots.mjs');
  const { themePageFindings } = screenshots;

  // Nothing rendered.
  assert.deepEqual(themePageFindings(''), [MARKER, PREVIEW, FIELD]);

  // All but the marker: none, another page's marker, or the words only.
  for (const marker of [null, 'colors', 'controls']) {
    assert.deepEqual(themePageFindings(page(marker, PREVIEW_MARKUP + FIELD_MARKUP)), [MARKER], `${marker}`);
  }
  assert.deepEqual(themePageFindings(page(null, `<p>data-page theme</p>${PREVIEW_MARKUP}${FIELD_MARKUP}`)), [
    MARKER,
  ]);

  // All but the preview: none, the word only, or the caption only.
  for (const body of ['', '<p>pv</p>', '<div class="pv-cap"></div>']) {
    assert.deepEqual(themePageFindings(page('theme', body + FIELD_MARKUP)), [PREVIEW], body);
  }

  // All but the picture field: none, the word only, or the path text only.
  for (const body of ['', '<p>path</p>', '<span class="path-text">x</span>']) {
    assert.deepEqual(themePageFindings(page('theme', PREVIEW_MARKUP + body)), [FIELD], body);
  }
});
