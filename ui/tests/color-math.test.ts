// The color math of the colors controls (DESIGN.md §9.2): six-digit hex parsing and formatting, HSV <-> RGB with
// the mockup's formulas, case-insensitive color comparison and the swatch check mark's ink. The module is pure (no
// Solid, no DOM); it is imported inside each test.
import { describe, expect, test } from 'vitest';

describe('color math', () => {
  test('parses and formats six digit colors', async () => {
    const { parseHex, toHex } = await import('../src/colors/color');
    for (const text of ['#1e3A8a', '1E3A8A', '#1E3A8A', '  #1E3A8A  ', '\t1e3a8a\n']) {
      expect(parseHex(text), text).toEqual([30, 58, 138]);
    }
    expect(toHex([30, 58, 138])).toBe('#1E3A8A');
    expect(toHex([0, 0, 0])).toBe('#000000');
    expect(toHex([255, 255, 255])).toBe('#FFFFFF');
    expect(toHex([1, 2, 10])).toBe('#01020A');
    expect(toHex([0, 15, 160])).toBe('#000FA0');
    expect(parseHex('#000000')).toEqual([0, 0, 0]);
    expect(parseHex('#ffffff')).toEqual([255, 255, 255]);
    expect(parseHex('#01020a')).toEqual([1, 2, 10]);
  });

  test('rejects malformed hex colors', async () => {
    const { parseHex } = await import('../src/colors/color');
    const malformed = [
      '',
      '   ',
      '#',
      '#123',
      '123',
      '#abc',
      '#12345',
      '#1E3A8AFF',
      '1E3A8AFF',
      '#1E3A8G',
      'red',
      '#GGGGGG',
      '##1E3A8A',
      '#1E 3A8A',
      '1E3A 8A',
      '# 1E3A8A',
    ];
    for (const text of malformed) {
      expect(parseHex(text), JSON.stringify(text)).toBeNull();
    }
  });

  test('converts HSV primaries grays and hue endpoint', async () => {
    const { hsvToRgb, rgbToHsv } = await import('../src/colors/color');
    const primaries: [number, [number, number, number]][] = [
      [0, [255, 0, 0]],
      [60, [255, 255, 0]],
      [120, [0, 255, 0]],
      [180, [0, 255, 255]],
      [240, [0, 0, 255]],
      [300, [255, 0, 255]],
      [360, [255, 0, 0]],
    ];
    for (const [h, rgb] of primaries) {
      expect(hsvToRgb({ h, s: 1, v: 1 }), `h ${h}`).toEqual(rgb);
    }
    expect(hsvToRgb({ h: 200, s: 0, v: 0.5 })).toEqual([128, 128, 128]);
    expect(hsvToRgb({ h: 200, s: 0.7, v: 0 })).toEqual([0, 0, 0]);
    expect(hsvToRgb({ h: 0, s: 0, v: 1 })).toEqual([255, 255, 255]);

    const exact: [[number, number, number], { h: number; s: number; v: number }][] = [
      [[255, 0, 0], { h: 0, s: 1, v: 1 }],
      [[0, 255, 0], { h: 120, s: 1, v: 1 }],
      [[0, 0, 255], { h: 240, s: 1, v: 1 }],
      [[0, 0, 0], { h: 0, s: 0, v: 0 }],
      [[255, 255, 255], { h: 0, s: 0, v: 1 }],
    ];
    for (const [rgb, hsv] of exact) {
      const result = rgbToHsv(rgb);
      expect(result.h, `${rgb} h`).toBeCloseTo(hsv.h, 9);
      expect(result.s, `${rgb} s`).toBeCloseTo(hsv.s, 9);
      expect(result.v, `${rgb} v`).toBeCloseTo(hsv.v, 9);
    }
    const gray = rgbToHsv([128, 128, 128]);
    expect(gray.h).toBe(0);
    expect(gray.s).toBe(0);
    expect(gray.v).toBeCloseTo(128 / 255, 9);

    const blue = rgbToHsv([30, 58, 138]);
    expect(blue.h).toBeCloseTo(224.4444444444, 8);
    expect(blue.s).toBeCloseTo(0.7826086957, 8);
    expect(blue.v).toBeCloseTo(138 / 255, 9);
    expect(hsvToRgb({ h: 224.44444444444443, s: 0.7826086956521738, v: 138 / 255 })).toEqual([30, 58, 138]);
  });

  test('round trips every RGB color', { timeout: 30000 }, async () => {
    const { hsvToRgb, rgbToHsv } = await import('../src/colors/color');
    let mismatch: string | null = null;
    for (let r = 0; r < 256 && mismatch === null; r++) {
      for (let g = 0; g < 256 && mismatch === null; g++) {
        for (let b = 0; b < 256; b++) {
          const back = hsvToRgb(rgbToHsv([r, g, b]));
          if (back[0] !== r || back[1] !== g || back[2] !== b) {
            mismatch = `[${r}, ${g}, ${b}] -> [${back.join(', ')}]`;
            break;
          }
        }
      }
    }
    expect(mismatch).toBeNull();
  });

  test('compares colors without case sensitivity', async () => {
    const { sameColor } = await import('../src/colors/color');
    const lower = '#1e3a8a';
    const upper = '#1E3A8A';
    const mixed = '#1e3A8a';
    expect(sameColor(lower, upper)).toBe(true);
    expect(sameColor(mixed, upper)).toBe(true);
    expect(sameColor(upper, upper)).toBe(true);
    expect(sameColor(upper, '#1E3A8B')).toBe(false);
    expect(sameColor('#FFFFFF', '#000000')).toBe(false);
    expect([lower, upper, mixed]).toEqual(['#1e3a8a', '#1E3A8A', '#1e3A8a']);
  });

  test('chooses readable swatch check ink', async () => {
    const { inkFor } = await import('../src/colors/color');
    expect(inkFor('#000000')).toBe('#FFFFFF');
    expect(inkFor('#999999')).toBe('#FFFFFF');
    expect(inkFor('#9A9A9A')).toBe('#000000');
    expect(inkFor('#FFFFFF')).toBe('#000000');
    expect(inkFor('#ffffff')).toBe('#000000');
    // Weighted, not a plain average: green is light (0.7152), magenta dark (0.2848).
    expect(inkFor('#00FF00')).toBe('#000000');
    expect(inkFor('#FF00FF')).toBe('#FFFFFF');
    // #FFB900: (0.2126 * 255 + 0.7152 * 185) / 255 = 0.73 -> black; #00B294: 0.54 -> white.
    expect(inkFor('#FFB900')).toBe('#000000');
    expect(inkFor('#00B294')).toBe('#FFFFFF');
  });
});
