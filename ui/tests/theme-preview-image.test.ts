// The preview image of a theme's current picture (DESIGN.md §4.3, §9.2): the newest `preview` payload kept per
// theme, and the preview drawing a picture from its own preview image when that is of the current path and has
// an image, else from its folder thumbnail, else nothing. The modules are pure (no Solid, no DOM); they are
// imported inside each test. Inputs are synthetic and frozen: nothing may change them.
import { expect, test } from 'vitest';
import type { Current } from '../src/contract/generated/Current';
import type { PreviewImage } from '../src/contract/generated/PreviewImage';
import type { ThemeView } from '../src/contract/generated/ThemeView';
import type { Thumbnails } from '../src/contract/generated/Thumbnails';

const DAY = 'C:/Users/you/Pictures/Day';
const P = `${DAY}/a.jpg`;
const X = 'data:image/png;base64,XXXX';
const T = 'data:image/png;base64,TTTT';
const FILL = '#D6ECFF';

const deepFreeze = <T>(value: T): T => {
  if (typeof value === 'object' && value !== null) {
    for (const inner of Object.values(value)) deepFreeze(inner);
    Object.freeze(value);
  }
  return value;
};

const preview = (theme: PreviewImage['theme'], path: string, image: string | null): PreviewImage =>
  deepFreeze({ theme, path, image });

const view = (current: Current): ThemeView => deepFreeze({ current, pictures: null });

const thumbs: Thumbnails = deepFreeze({
  theme: 'light',
  folder: DAY,
  includeSubfolders: false,
  pictures: [{ path: P, hdr: false, image: T }],
});

test('keepPreview keeps the newest preview image per theme', async () => {
  const { keepPreview, NO_PREVIEWS } = await import('../src/theme/thumbnails');
  expect(NO_PREVIEWS).toEqual({ light: null, dark: null });
  expect(Object.isFrozen(NO_PREVIEWS)).toBe(true);

  const light1 = preview('light', P, X);
  const dark1 = preview('dark', `${DAY}/night.jpg`, null);
  const light2 = preview('light', `${DAY}/b.jpg`, T);

  const first = keepPreview(NO_PREVIEWS, light1);
  expect(first).toEqual({ light: light1, dark: null });
  const both = keepPreview(first, dark1);
  expect(both).toEqual({ light: light1, dark: dark1 });
  const newer = keepPreview(both, light2);
  expect(newer).toEqual({ light: light2, dark: dark1 });

  // The inputs are unchanged.
  expect(NO_PREVIEWS).toEqual({ light: null, dark: null });
  expect(first).toEqual({ light: light1, dark: null });
});

test("previewOf shows the current picture's preview image, else its folder thumbnail", async () => {
  const { previewOf } = await import('../src/theme/view');
  const current = view({ kind: 'picture', path: P, fit: 'fit', fill: FILL });
  const picture = (image: string | null) => ({ kind: 'picture', fit: 'fit', fill: FILL, image });
  const own = preview('light', P, X);

  // 1. The preview image alone.
  expect(previewOf(current, null, own)).toEqual(picture(X));
  // 2. The preview image wins over the folder thumbnail.
  const won = previewOf(current, thumbs, own);
  expect(won.kind === 'picture' ? won.image : undefined).toBe(X);
  // 3. A preview with no image: the folder thumbnail.
  expect(previewOf(current, thumbs, preview('light', P, null))).toEqual(picture(T));
  // 4. A preview of another path: the folder thumbnail, else nothing.
  const other = preview('light', `${DAY}/other.jpg`, X);
  expect(previewOf(current, thumbs, other)).toEqual(picture(T));
  expect(previewOf(current, null, other)).toEqual(picture(null));
  // 5. The path match is exact and case-sensitive.
  expect(previewOf(current, null, preview('light', `c:${P.slice(2)}`, X))).toEqual(picture(null));
  // 6. Without a preview, as before.
  expect(previewOf(current, thumbs)).toEqual(picture(T));
  expect(previewOf(current, thumbs, null)).toEqual(picture(T));
  // 7. Own, color and nothing are unchanged.
  expect(previewOf(view({ kind: 'own' }), thumbs, own)).toEqual({ kind: 'own' });
  expect(previewOf(view({ kind: 'color', value: '#1E3A8A' }), thumbs, own)).toEqual({
    kind: 'color',
    value: '#1E3A8A',
  });
  expect(previewOf(view({ kind: 'nothing' }), thumbs, own)).toEqual({ kind: 'nothing' });
});
