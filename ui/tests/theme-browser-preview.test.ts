// Browser mode's preview images (DESIGN.md §4.3, §9.2): the `preview` fixture the core writes for a snapshot
// fixture, delivered only for that fixture, and the normal fixture's Light column previewing its current picture
// from its preview image alone. The new modules are imported inside each test; the snapshot fixture exists on the
// base.
import { describe, expect, test } from 'vitest';
import normalJson from '../src/contract/fixtures/normal.json';
import type { Snapshot } from '../src/contract/generated/Snapshot';

const normal = (): Snapshot => structuredClone(normalJson) as Snapshot;

describe('theme browser mode previews', () => {
  test("preview fixtures come only from their own fixture's file", async () => {
    const { previewFixture } = await import('../src/browser/preview-fixtures');
    const { thumbnailFixture } = await import('../src/browser/thumbnail-fixtures');
    const folder = normal().config.light.background.pictureSlideshow.folder;
    const first = previewFixture('normal');
    expect(first.length).toBe(1);
    const payload = first[0];
    expect(payload?.theme).toBe('light');
    expect(payload?.path).toBe(`${folder}/a.jpg`);
    expect(payload?.image?.startsWith('data:image/png;base64,')).toBe(true);
    // The same synthetic picture as a.jpg's folder thumbnail.
    expect(payload?.image).toBe(thumbnailFixture('normal')[0]?.pictures[0]?.image);
    for (const name of ['paused', 'missing-folder', 'nope'])
      expect(previewFixture(name), name).toStrictEqual([]);

    // Each call is a new copy: changing one result doesn't change the next.
    const second = previewFixture('normal');
    expect(second).not.toBe(first);
    first.length = 0;
    const third = previewFixture('normal');
    expect(third.length).toBe(1);
    expect(third).toStrictEqual(second);
  });

  test('the normal fixture previews its current picture from its preview image alone', async () => {
    const { previewFixture } = await import('../src/browser/preview-fixtures');
    const { previewOf } = await import('../src/theme/view');
    const snapshot = normal();
    const payload = previewFixture('normal')[0] ?? null;
    expect(payload).not.toBeNull();

    const model = previewOf(snapshot.light, null, payload);
    expect(model.kind).toBe('picture');
    expect(model.kind === 'picture' ? model.image : null).toBe(payload?.image);
    expect(model.kind === 'picture' ? model.image?.startsWith('data:image/png;base64,') : false).toBe(true);
  });
});
