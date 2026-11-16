// Browser mode's thumbnails (DESIGN.md §4.3, §9.2): the `thumbnails` fixture the core writes for a snapshot
// fixture, delivered only for that fixture, and the normal fixture's Light column previewing its current picture
// from those thumbnails. The new modules are imported inside each test; the snapshot fixture exists on the base.
import { describe, expect, test } from 'vitest';
import normalJson from '../src/contract/fixtures/normal.json';
import type { Snapshot } from '../src/contract/generated/Snapshot';

const normal = (): Snapshot => structuredClone(normalJson) as Snapshot;

describe('theme browser mode', () => {
  test("thumbnail fixtures come only from their own fixture's file", async () => {
    const { thumbnailFixture } = await import('../src/browser/thumbnail-fixtures');
    const folder = normal().config.light.background.pictureSlideshow.folder;
    const first = thumbnailFixture('normal');
    expect(first.length).toBe(1);
    const payload = first[0];
    expect(payload?.theme).toBe('light');
    expect(payload?.folder).toBe(folder);
    expect(payload?.includeSubfolders).toBe(false);
    expect(payload?.pictures.map((picture) => [picture.path, picture.hdr])).toStrictEqual([
      [`${folder}/a.jpg`, false],
      [`${folder}/b.jpg`, false],
      [`${folder}/c.jxr`, true],
    ]);
    for (const picture of payload?.pictures ?? []) {
      expect(picture.image?.startsWith('data:image/png;base64,'), picture.path).toBe(true);
    }
    for (const name of ['paused', 'missing-folder', 'nope'])
      expect(thumbnailFixture(name), name).toStrictEqual([]);

    // Each call is a new copy: changing one result doesn't change the next.
    const second = thumbnailFixture('normal');
    expect(second).not.toBe(first);
    first.length = 0;
    const third = thumbnailFixture('normal');
    expect(third.length).toBe(1);
    expect(third).toStrictEqual(second);
  });

  test('the normal fixture previews its current picture from its thumbnails', async () => {
    const { thumbnailFixture } = await import('../src/browser/thumbnail-fixtures');
    const { matching, strip } = await import('../src/theme/thumbnails');
    const { previewOf } = await import('../src/theme/view');
    const snapshot = normal();
    const payload = thumbnailFixture('normal')[0] ?? null;
    expect(payload).not.toBeNull();
    const matched = matching(payload, snapshot.config.light.background);
    expect(matched).toBe(payload);

    const preview = previewOf(snapshot.light, matched);
    expect(preview.kind).toBe('picture');
    expect(preview.kind === 'picture' ? preview.image?.startsWith('data:image/png;base64,') : false).toBe(
      true,
    );

    const built = strip(matched, snapshot.light.pictures, snapshot.light.current);
    expect(built.items.length).toBe(3);
    expect(built.items[0]?.name).toBe('a.jpg');
    expect(built.items.map((item) => item.current)).toStrictEqual([true, false, false]);
    expect(built.more).toBe(0);
  });
});
