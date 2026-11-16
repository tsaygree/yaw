// The schedule timeline's math (DESIGN.md §9.1): SVG percentages across the day, the light period split around
// midnight, ticks every three hours, and a pointer position rounded to five minutes. Pure: no Solid, no DOM.
import { describe, expect, test } from 'vitest';

describe('schedule timeline', () => {
  test('formats SVG timeline percentages', async () => {
    const { percentOf } = await import('../src/schedule/timeline');
    expect(percentOf(0)).toBe('0.000%');
    expect(percentOf(480)).toBe('33.333%');
    expect(percentOf(720)).toBe('50.000%');
    expect(percentOf(1440)).toBe('100.000%');
  });

  test('splits light periods around midnight', async () => {
    const { lightSegments } = await import('../src/schedule/timeline');
    expect(lightSegments(480, 1020)).toStrictEqual([{ from: 480, to: 1020 }]);
    expect(lightSegments(1200, 360)).toStrictEqual([
      { from: 1200, to: 1440 },
      { from: 0, to: 360 },
    ]);
    expect(lightSegments(0, 720)).toStrictEqual([{ from: 0, to: 720 }]);
    expect(lightSegments(720, 0)).toStrictEqual([{ from: 720, to: 1440 }]);
  });

  test('labels every third hour including midnight endpoints', async () => {
    const { TICKS } = await import('../src/schedule/timeline');
    expect(TICKS).toStrictEqual([
      { minutes: 0, label: '00' },
      { minutes: 180, label: '03' },
      { minutes: 360, label: '06' },
      { minutes: 540, label: '09' },
      { minutes: 720, label: '12' },
      { minutes: 900, label: '15' },
      { minutes: 1080, label: '18' },
      { minutes: 1260, label: '21' },
      { minutes: 1440, label: '24' },
    ]);
  });

  test('rounds and clamps pointer positions to five minutes', async () => {
    const { pointerMinutes } = await import('../src/schedule/timeline');
    // One pixel per minute: the bar starts at x=100 and is 1440 pixels wide.
    expect(pointerMinutes(100, 100, 1440)).toBe(0);
    expect(pointerMinutes(1540, 100, 1440)).toBe(1435);
    expect(pointerMinutes(820, 100, 1440)).toBe(720);
    expect(pointerMinutes(107, 100, 1440)).toBe(5);
    expect(pointerMinutes(108, 100, 1440)).toBe(10);
    expect(pointerMinutes(-5000, 100, 1440)).toBe(0);
    expect(pointerMinutes(99999, 100, 1440)).toBe(1435);
    const justLeft = pointerMinutes(99.9, 100, 1440);
    expect(justLeft).toBe(0);
    expect(Object.is(justLeft, -0)).toBe(false);
  });

  test('ignores a bar without finite positive width', async () => {
    const { pointerMinutes } = await import('../src/schedule/timeline');
    for (const width of [0, -1, Number.NaN, Number.POSITIVE_INFINITY]) {
      expect(pointerMinutes(500, 100, width), String(width)).toBeNull();
    }
  });
});
