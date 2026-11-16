// The schedule timeline's label placement and drag gap (DESIGN.md §9.1): the two handle labels stay centered on
// their handles unless they would overlap, then move apart in time order, and at the ends reach no further past the
// bar than a handle; a dragged handle keeps a handle's width from the other one, in whole five-minute steps.
// Pure: no Solid, no DOM.
import { describe, expect, test } from 'vitest';

describe('schedule timeline labels and gap', () => {
  test('converts the handle gap to whole five-minute steps', async () => {
    const { dragGap } = await import('../src/schedule/timeline');
    expect(dragGap(1440)).toBe(35);
    expect(dragGap(975)).toBe(50);
    expect(dragGap(2400)).toBe(20);
    expect(dragGap(4608)).toBe(10);
    expect(dragGap(1_000_000)).toBe(5);
    for (const width of [0, -1, Number.NaN, Number.POSITIVE_INFINITY]) {
      expect(dragGap(width), String(width)).toBe(5);
    }
  });

  test('keeps labels centered when they are apart', async () => {
    const { labelOffsets } = await import('../src/schedule/timeline');
    expect(labelOffsets(480, 1020, 1440)).toStrictEqual({ light: 0, dark: 0 });
    expect(labelOffsets(700, 740, 1440)).toStrictEqual({ light: 0, dark: 0 });
    expect(labelOffsets(1020, 480, 1440)).toStrictEqual({ light: 0, dark: 0 });
  });

  test('moves close labels apart in time order', async () => {
    const { labelOffsets } = await import('../src/schedule/timeline');
    expect(labelOffsets(720, 721, 1440)).toStrictEqual({ light: -19.5, dark: 19.5 });
    expect(labelOffsets(721, 720, 1440)).toStrictEqual({ light: 19.5, dark: -19.5 });
  });

  test("keeps labels at both ends within a handle's reach", async () => {
    const { labelOffsets } = await import('../src/schedule/timeline');
    expect(labelOffsets(1430, 1435, 1440)).toStrictEqual({ light: -33, dark: 2 });
    expect(labelOffsets(1435, 1430, 1440)).toStrictEqual({ light: 2, dark: -33 });
    expect(labelOffsets(0, 5, 1440)).toStrictEqual({ light: 3, dark: 38 });
    expect(labelOffsets(5, 0, 1440)).toStrictEqual({ light: 38, dark: 3 });
    expect(labelOffsets(0, 720, 1440)).toStrictEqual({ light: 3, dark: 0 });
    expect(labelOffsets(720, 1435, 1440)).toStrictEqual({ light: 0, dark: 0 });
  });

  test('centers labels on a bar without finite positive width', async () => {
    const { labelOffsets } = await import('../src/schedule/timeline');
    for (const width of [0, -1, Number.NaN, Number.POSITIVE_INFINITY]) {
      expect(labelOffsets(0, 5, width), String(width)).toStrictEqual({ light: 0, dark: 0 });
    }
  });

  test('never lets the two labels overlap or leave the timeline', async () => {
    const { labelOffsets } = await import('../src/schedule/timeline');
    // Collected and asserted once: one expect per case would make the sweep take seconds.
    const violations: number[][] = [];
    for (const width of [300, 500, 975, 1440, 2400]) {
      for (let light = 0; light <= 1439; light += 7) {
        for (let dark = 0; dark <= 1439; dark += 11) {
          if (light === dark) continue;
          const offsets = labelOffsets(light, dark, width);
          const lightCenter = (light * width) / 1440 + offsets.light;
          const darkCenter = (dark * width) / 1440 + offsets.dark;
          const [earlier, later] = light < dark ? [lightCenter, darkCenter] : [darkCenter, lightCenter];
          const apart = earlier - later <= -40 + 1e-9;
          const inside = [lightCenter, darkCenter].every(
            (center) => center - 17 >= -14 - 1e-9 && center + 17 <= width + 14 + 1e-9,
          );
          const finite = Number.isFinite(offsets.light) && Number.isFinite(offsets.dark);
          if ((!apart || !inside || !finite) && violations.length < 10) violations.push([width, light, dark]);
        }
      }
    }
    expect(violations).toStrictEqual([]);
  });

  test('keeps labels finite and apart on a tiny bar', async () => {
    const { labelOffsets } = await import('../src/schedule/timeline');
    for (const width of [40, 1]) {
      const offsets = labelOffsets(0, 5, width);
      expect(Number.isFinite(offsets.light), String(width)).toBe(true);
      expect(Number.isFinite(offsets.dark), String(width)).toBe(true);
      expect((5 * width) / 1440 + offsets.dark - (0 + offsets.light), String(width)).toBeCloseTo(40, 9);
    }
  });
});
