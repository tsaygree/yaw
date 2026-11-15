// The controls page of the visual check (DESIGN.md §4.7, §9.6): its browser-mode URL and the render check that
// the page is there. No Edge, Vite, server or files here.
import assert from 'node:assert/strict';
import { test } from 'node:test';

const MISSING = ['controls: the controls page is missing from the rendered page'];

test('controlsUrl selects the controls page', async () => {
  const screenshots = await import('../screenshots.mjs');
  const { controlsUrl } = screenshots;
  assert.equal(controlsUrl('http://127.0.0.1:4321'), 'http://127.0.0.1:4321/browser.html?page=controls');
});

test('controlsFindings accepts the rendered controls marker', async () => {
  const screenshots = await import('../screenshots.mjs');
  const { controlsFindings } = screenshots;
  const dom =
    '<html><body><div id="root"><main class="window" data-page="controls"></main></div></body></html>';
  assert.deepEqual(controlsFindings(dom), []);
});

test('controlsFindings reports a missing controls page', async () => {
  const screenshots = await import('../screenshots.mjs');
  const { controlsFindings } = screenshots;
  assert.deepEqual(controlsFindings(''), MISSING);
  const fixture =
    '<html><body><div id="root"><main class="window"><div class="content"></div></main></div></body></html>';
  assert.deepEqual(controlsFindings(fixture), MISSING);
});
