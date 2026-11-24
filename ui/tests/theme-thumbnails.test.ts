// The thumbnails a theme column shows (DESIGN.md §9.2): the newest payload kept per folder identity, a payload
// used only while it matches the saved folder and subfolder choice, and the strip built from it. The modules are
// pure (no Solid, no DOM); they are imported inside each test. Inputs are synthetic and frozen: nothing may change them.
import { describe, expect, test } from 'vitest';
import type { Background } from '../src/contract/generated/Background';
import type { Current } from '../src/contract/generated/Current';
import type { Mode } from '../src/contract/generated/Mode';
import type { Source } from '../src/contract/generated/Source';
import type { Theme } from '../src/contract/generated/Theme';
import type { Thumbnails } from '../src/contract/generated/Thumbnails';

const DAY = 'C:/Users/you/Pictures/Day';
const A_JPG = `${DAY}/a.jpg`;
const C_JXR = `${DAY}/c.jxr`;
const B_JPG = 'C:\\Users\\you\\Pictures\\Day\\b.jpg';
const IMAGE_A = 'data:image/png;base64,AAAA';
const IMAGE_B = 'data:image/png;base64,BBBB';

const deepFreeze = <T>(value: T): T => {
  if (typeof value === 'object' && value !== null) {
    for (const inner of Object.values(value)) deepFreeze(inner);
    Object.freeze(value);
  }
  return value;
};

const payload = (theme: Theme, folder = DAY, includeSubfolders = false): Thumbnails =>
  deepFreeze({
    theme,
    folder,
    includeSubfolders,
    pictures: [
      { path: A_JPG, hdr: false, image: IMAGE_A },
      { path: C_JXR, hdr: true, image: null },
      { path: B_JPG, hdr: false, image: IMAGE_B },
    ],
  });

const saved = (source: Source, mode: Mode, folder: string | null, includeSubfolders = false): Background =>
  deepFreeze({
    source,
    mode,
    picture: { path: null, fit: 'fill', fill: '#000000' },
    pictureSlideshow: {
      folder,
      includeSubfolders,
      intervalMinutes: 15,
      shuffle: false,
      fit: 'fill',
      fill: '#000000',
    },
    color: { value: '#A1B2C3' },
    colorSlideshow: { colors: [], intervalMinutes: 30, shuffle: false },
  });

const picture = (path: string): Current => ({ kind: 'picture', path, fit: 'fill', fill: '#000000' });

describe('theme thumbnails', () => {
  test("keeps each folder's newest payload by its identity", async () => {
    const { emptyCache, folderId, lookup, receive, show } = await import('../src/theme/cache');
    const day = folderId(DAY, false);
    const night = folderId(`${DAY}/Night`, false);
    const sub = folderId(DAY, true);
    expect(new Set([day, night, sub]).size).toBe(3);
    const a = payload('light');
    const b = payload('light', `${DAY}/Night`);
    const c = payload('light', DAY, true);
    const snapshots = [a, b, c].map((value) => structuredClone(value));

    let cache = show(emptyCache<Thumbnails>(), [day, night, sub]);
    cache = receive(cache, day, a);
    cache = receive(cache, night, b);
    cache = receive(cache, sub, c);
    expect(lookup(cache, day)).toBe(a);
    expect(lookup(cache, night)).toBe(b);
    expect(lookup(cache, sub)).toBe(c);

    const a2 = payload('light');
    const newer = receive(cache, day, a2);
    expect(lookup(newer, day)).toBe(a2);
    expect(lookup(newer, night)).toBe(b);
    expect(lookup(newer, sub)).toBe(c);
    expect(lookup(cache, day)).toBe(a);

    expect([a, b, c]).toStrictEqual(snapshots);
  });

  test('matches a payload only to the saved folder and subfolder choice', async () => {
    const { matching } = await import('../src/theme/thumbnails');
    const day = payload('light');
    expect(matching(day, saved('picture', 'slideshow', DAY))).toBe(day);
    const misses: [Thumbnails | null, Background, string][] = [
      [day, saved('picture', 'slideshow', 'C:/Users/you/Pictures/Night'), 'other folder'],
      [day, saved('picture', 'slideshow', 'c:/users/you/pictures/day'), 'folder case'],
      [day, saved('picture', 'slideshow', DAY, true), 'subfolders'],
      [day, saved('picture', 'slideshow', null), 'no folder'],
      [day, saved('color', 'slideshow', DAY), 'color'],
      [day, saved('none', 'slideshow', DAY), 'none'],
      [day, saved('picture', 'single', DAY), 'single'],
      [null, saved('picture', 'slideshow', DAY), 'no payload'],
    ];
    for (const [value, background, why] of misses) expect(matching(value, background), why).toBeNull();
  });

  test('builds the strip in payload order with the current picture', async () => {
    const { strip } = await import('../src/theme/thumbnails');
    const day = payload('light');
    const count = { pictures: 9, hdr: 1 };
    expect(strip(day, count, picture(B_JPG))).toStrictEqual({
      items: [
        { path: A_JPG, name: 'a.jpg', hdr: false, image: IMAGE_A, current: false },
        { path: C_JXR, name: 'c.jxr', hdr: true, image: null, current: false },
        { path: B_JPG, name: 'b.jpg', hdr: false, image: IMAGE_B, current: true },
      ],
      more: 6,
    });
    expect(strip(day, null, picture(B_JPG)).more).toBe(0);
    expect(strip(day, { pictures: 2, hdr: 0 }, picture(B_JPG)).more).toBe(0);
    expect(strip(day, { pictures: 3, hdr: 1 }, picture(B_JPG)).more).toBe(0);
    const others: Current[] = [
      { kind: 'own' },
      { kind: 'color', value: '#1E3A8A' },
      { kind: 'nothing' },
      picture(`${DAY}/d.jpg`),
    ];
    for (const current of others) {
      expect(
        strip(day, count, current).items.map((item) => item.current),
        current.kind,
      ).toStrictEqual([false, false, false]);
    }
    expect(strip(null, count, picture(B_JPG))).toStrictEqual({ items: [], more: 0 });
  });
});
