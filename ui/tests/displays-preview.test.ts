// A display row's preview (DESIGN.md §9.5): a box of the row's height in the display's shape, 16:9 when the
// display's size isn't known. The module is pure (no Solid, no DOM); it is imported inside the test.
import { expect, test } from 'vitest';

test("the row preview takes the display's shape", async () => {
  const { previewBox } = await import('../src/displays/preview');
  expect(previewBox({ width: 2560, height: 1440 })).toStrictEqual({ width: 48, height: 27 });
  expect(previewBox({ width: 1080, height: 1920 })).toStrictEqual({ width: 15, height: 27 });
  expect(previewBox({ width: 1920, height: 1200 })).toStrictEqual({ width: 43, height: 27 });
  expect(previewBox(null)).toStrictEqual({ width: 48, height: 27 });
});
