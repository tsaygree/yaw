// The window's preview caches (DESIGN.md §4.3, §9.5): per theme and kind, the payloads the shown snapshot asks for
// (its demand: the column's entry, then each listed display's) are used; a payload that arrives before the
// snapshot that asks for it waits in a small pool of early payloads (the newest EARLY_KEPT), and an identity that
// leaves the demand is dropped. The module is pure (no Solid, no DOM); it is imported inside each test. Inputs are
// synthetic; payload objects are compared by identity.
import { describe, expect, test } from 'vitest';
import normalJson from '../src/contract/fixtures/normal.json';
import type { Current } from '../src/contract/generated/Current';
import type { DisplayView } from '../src/contract/generated/DisplayView';
import type { PreviewImage } from '../src/contract/generated/PreviewImage';
import type { Snapshot } from '../src/contract/generated/Snapshot';
import type { Thumbnails } from '../src/contract/generated/Thumbnails';

const DAY = 'C:/Users/you/Pictures/Day';
const HDR = 'C:/Users/you/Pictures/HDR';
const A_JPG = `${DAY}/a.jpg`;
const B_JPG = `${DAY}/b.jpg`;
const AURORA = `${HDR}/aurora.jxr`;

interface Payload {
  readonly name: string;
}

const payload = (name: string): Payload => ({ name });

const earlyIds = <P>(cache: { readonly early: readonly (readonly [string, P])[] }): string[] =>
  cache.early.map(([id]) => id);

const picture = (path: string): Current => ({ kind: 'picture', path, fit: 'fill', fill: '#FFFFFF' });

const display = (
  key: string,
  number: number,
  connected: boolean,
  light: Current,
  dark: Current,
): DisplayView => ({
  key,
  number,
  name: null,
  connected,
  size: connected ? { width: 2560, height: 1440 } : null,
  light: { current: light, pictures: null },
  dark: { current: dark, pictures: null },
});

// normal.json (Light a slideshow of Day showing a.jpg, Dark a color slideshow) with A following, B on its own
// slideshow of HDR and C, not connected, on its own slideshow of Day.
const listedSnapshot = (): Snapshot => {
  const snapshot = structuredClone(normalJson) as Snapshot;
  const dark = snapshot.dark.current;
  const own = (folder: string) => {
    const background = structuredClone(snapshot.config.light.background);
    background.pictureSlideshow.folder = folder;
    return { background };
  };
  snapshot.config.displays = {
    B: { name: null, light: own(HDR), dark: null },
    C: { name: null, light: own(DAY), dark: null },
  };
  snapshot.displays = [
    display('A', 1, true, picture(A_JPG), dark),
    display('B', 2, true, picture(AURORA), dark),
    display('C', 3, false, picture(B_JPG), dark),
  ];
  return snapshot;
};

describe('preview caches', () => {
  test('an empty cache holds nothing', async () => {
    const { EARLY_KEPT, emptyCache } = await import('../src/theme/cache');
    const cache = emptyCache<Payload>();
    expect(cache.demand).toStrictEqual([]);
    expect(cache.used.size).toBe(0);
    expect(cache.early).toStrictEqual([]);
    expect(EARLY_KEPT).toBe(8);
  });

  test('simultaneous identities are each kept', async () => {
    const { emptyCache, lookup, receive, show } = await import('../src/theme/cache');
    const [ps, p1, p2] = [payload('s'), payload('d1'), payload('d2')];
    let cache = show(emptyCache<Payload>(), ['s', 'd1', 'd2']);
    cache = receive(cache, 's', ps);
    cache = receive(cache, 'd1', p1);
    cache = receive(cache, 'd2', p2);
    expect(lookup(cache, 's')).toBe(ps);
    expect(lookup(cache, 'd1')).toBe(p1);
    expect(lookup(cache, 'd2')).toBe(p2);
    expect(cache.early).toStrictEqual([]);
  });

  test('a newer payload replaces only its own identity', async () => {
    const { emptyCache, lookup, receive, show } = await import('../src/theme/cache');
    const [pa, pb, pa2] = [payload('a'), payload('b'), payload('a2')];
    let cache = show(emptyCache<Payload>(), ['a', 'b']);
    cache = receive(cache, 'a', pa);
    cache = receive(cache, 'b', pb);
    const newer = receive(cache, 'a', pa2);
    expect(lookup(newer, 'a')).toBe(pa2);
    expect(lookup(newer, 'b')).toBe(pb);
    expect(lookup(cache, 'a')).toBe(pa);
  });

  test('an identity that leaves the demand is dropped', async () => {
    const { emptyCache, lookup, receive, show } = await import('../src/theme/cache');
    const [pa, pb] = [payload('a'), payload('b')];
    let cache = show(emptyCache<Payload>(), ['A', 'B']);
    cache = receive(cache, 'A', pa);
    cache = receive(cache, 'B', pb);
    const next = show(cache, ['A']);
    expect(lookup(next, 'B')).toBeNull();
    expect(earlyIds(next)).not.toContain('B');
    expect(lookup(next, 'A')).toBe(pa);
  });

  test('an early payload waits across an unrelated snapshot', async () => {
    const { emptyCache, lookup, receive, show } = await import('../src/theme/cache');
    const [pa, pb] = [payload('a'), payload('b')];
    let cache = show(emptyCache<Payload>(), ['A']);
    cache = receive(cache, 'A', pa);
    cache = receive(cache, 'B', pb);
    expect(earlyIds(cache)).toStrictEqual(['B']);

    cache = show(cache, ['A']);
    expect(lookup(cache, 'B')).toBeNull();
    expect(earlyIds(cache)).toStrictEqual(['B']);

    cache = show(cache, ['B']);
    expect(lookup(cache, 'B')).toBe(pb);
    expect(cache.early).toStrictEqual([]);
    expect(lookup(cache, 'A')).toBeNull();
  });

  test('the early pool keeps the eight newest', async () => {
    const { emptyCache, receive, show } = await import('../src/theme/cache');
    let cache = show(emptyCache<Payload>(), ['X']);
    for (let i = 1; i <= 9; i++) cache = receive(cache, `e${i}`, payload(`e${i}`));
    expect(earlyIds(cache)).toStrictEqual(['e9', 'e8', 'e7', 'e6', 'e5', 'e4', 'e3', 'e2']);

    const again = payload('e5 again');
    cache = receive(cache, 'e5', again);
    expect(earlyIds(cache)).toStrictEqual(['e5', 'e9', 'e8', 'e7', 'e6', 'e4', 'e3', 'e2']);
    expect(cache.early[0]?.[1]).toBe(again);
  });

  test('a late obsolete payload takes a pool place and is never used', async () => {
    const { emptyCache, lookup, receive, show } = await import('../src/theme/cache');
    let cache = show(emptyCache<Payload>(), ['A']);
    cache = receive(cache, 'A', payload('a'));
    cache = show(cache, ['B']);
    cache = receive(cache, 'A', payload('a late'));
    expect(lookup(cache, 'A')).toBeNull();
    expect(earlyIds(cache)).toStrictEqual(['A']);
  });

  test('repeated slideshow steps stay bounded', async () => {
    const { EARLY_KEPT, emptyCache, lookup, receive, show } = await import('../src/theme/cache');
    let cache = emptyCache<Payload>();
    for (let i = 0; i < 21; i++) {
      const id = `p${i}`;
      const value = payload(id);
      cache = receive(show(cache, [id]), id, value);
      expect(cache.used.size, `show then receive ${i}`).toBeLessThanOrEqual(1);
      expect(cache.early.length, `show then receive ${i}`).toBeLessThanOrEqual(EARLY_KEPT);
      expect(lookup(cache, id), `show then receive ${i}`).toBe(value);
    }
    for (let i = 0; i < 21; i++) {
      const id = `q${i}`;
      const value = payload(id);
      cache = show(receive(cache, id, value), [id]);
      expect(cache.used.size, `receive then show ${i}`).toBeLessThanOrEqual(1);
      expect(cache.early.length, `receive then show ${i}`).toBeLessThanOrEqual(EARLY_KEPT);
      expect(lookup(cache, id), `receive then show ${i}`).toBe(value);
    }
  });

  test('demand comes from the column and the listed displays', async () => {
    const { folderId, previewDemand, thumbnailDemand } = await import('../src/theme/cache');
    const snapshot = listedSnapshot();
    expect(thumbnailDemand(snapshot, 'light')).toStrictEqual([folderId(DAY, false), folderId(HDR, false)]);
    expect(previewDemand(snapshot, 'light')).toStrictEqual([A_JPG, AURORA, B_JPG]);
    expect(thumbnailDemand(snapshot, 'dark')).toStrictEqual([]);
    expect(previewDemand(snapshot, 'dark')).toStrictEqual([]);
  });

  test('snapshot caches keep both kinds per theme', async () => {
    const { NO_CACHES, previewFor, receivePreview, receiveThumbnails, showSnapshot, thumbnailsFor } =
      await import('../src/theme/cache');
    const day: Thumbnails = { theme: 'light', folder: DAY, includeSubfolders: false, pictures: [] };
    const darkDay: Thumbnails = { theme: 'dark', folder: DAY, includeSubfolders: false, pictures: [] };
    const aurora: PreviewImage = { theme: 'light', path: AURORA, image: null };

    const early = receiveThumbnails(NO_CACHES, day);
    expect(thumbnailsFor(early, 'light', DAY, false)).toBeNull();

    const shown = showSnapshot(early, listedSnapshot());
    expect(thumbnailsFor(shown, 'light', DAY, false)).toBe(day);

    const withPreview = receivePreview(shown, aurora);
    expect(previewFor(withPreview, 'light', AURORA)).toBe(aurora);

    const withDark = receiveThumbnails(withPreview, darkDay);
    expect(thumbnailsFor(withDark, 'light', DAY, false)).toBe(day);
    expect(thumbnailsFor(withDark, 'dark', DAY, false)).toBeNull();
    expect(previewFor(withDark, 'light', AURORA)).toBe(aurora);
  });
});
