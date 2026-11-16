// The custom color picker's state (DESIGN.md §9.2): HSV from and to a color, the spectrum and brightness inputs
// (pointer fractions and keys, clamped), RGB and hex edits that keep the thumbs still for grays and black, and the
// values the picker draws. The module is pure (no Solid, no DOM); it is imported inside each test. Expected values
// are known colors, never computed with the module under test.
import { describe, expect, test } from 'vitest';

interface State {
  h: number;
  s: number;
  v: number;
}

const expectState = (actual: Readonly<State> | null, expected: State, label = '') => {
  expect(actual, label).not.toBeNull();
  if (actual === null) return;
  expect(actual.h, `${label} h`).toBeCloseTo(expected.h, 9);
  expect(actual.s, `${label} s`).toBeCloseTo(expected.s, 9);
  expect(actual.v, `${label} v`).toBeCloseTo(expected.v, 9);
};

describe('color picker state', () => {
  test('initializes and serializes picker colors', async () => {
    const { pickerFrom, pickerColor } = await import('../src/colors/picker');
    const blue = pickerFrom('#1E3A8A');
    expectState(blue, { h: 224.4444444444, s: 0.7826086957, v: 138 / 255 }, '#1E3A8A');
    expect(pickerColor(blue)).toBe('#1E3A8A');
    expect(pickerColor(pickerFrom('#1e3a8a'))).toBe('#1E3A8A');
    expect(pickerColor({ h: 224.44444444444443, s: 0.7826086956521738, v: 138 / 255 })).toBe('#1E3A8A');

    const black = pickerFrom('#000000');
    expectState(black, { h: 0, s: 0, v: 0 }, 'black');
    expect(pickerColor(black)).toBe('#000000');
    const white = pickerFrom('#FFFFFF');
    expectState(white, { h: 0, s: 0, v: 1 }, 'white');
    expect(pickerColor(white)).toBe('#FFFFFF');
    expect(pickerColor({ h: 0, s: 1, v: 1 })).toBe('#FF0000');
    expect(pickerColor({ h: 360, s: 1, v: 1 })).toBe('#FF0000');
  });

  test('maps and clamps spectrum and brightness positions', async () => {
    const { atSpectrum, atBrightness } = await import('../src/colors/picker');
    const state = Object.freeze({ h: 120, s: 0.5, v: 0.75 });
    expectState(atSpectrum(state, 0.5, 0.25), { h: 180, s: 0.75, v: 0.75 }, 'middle');
    expectState(atSpectrum(state, 0, 0), { h: 0, s: 1, v: 0.75 }, 'top left');
    expectState(atSpectrum(state, 1, 1), { h: 360, s: 0, v: 0.75 }, 'bottom right');
    expectState(atSpectrum(state, -0.3, -2), { h: 0, s: 1, v: 0.75 }, 'before both edges');
    expectState(atSpectrum(state, 1.4, 3), { h: 360, s: 0, v: 0.75 }, 'past both edges');

    expectState(atBrightness(state, 0.3), { h: 120, s: 0.5, v: 0.3 }, 'brightness');
    expectState(atBrightness(state, -0.5), { h: 120, s: 0.5, v: 0 }, 'brightness below');
    expectState(atBrightness(state, 1.5), { h: 120, s: 0.5, v: 1 }, 'brightness above');
    expect(state).toEqual({ h: 120, s: 0.5, v: 0.75 });
  });

  test('computes safe pointer fractions', async () => {
    const { fraction } = await import('../src/colors/picker');
    expect(fraction(75, 25, 100)).toBeCloseTo(0.5, 9);
    expect(fraction(25, 25, 100)).toBe(0);
    expect(fraction(125, 25, 100)).toBe(1);
    expect(fraction(10, 25, 100)).toBe(0);
    expect(fraction(400, 25, 100)).toBe(1);
    expect(fraction(50, 25, 0)).toBe(0);
    expect(fraction(50, 25, -100)).toBe(0);
  });

  test('preserves hue for gray and hue plus saturation for black', async () => {
    const { withRgb } = await import('../src/colors/picker');
    const state = Object.freeze({ h: 220, s: 0.8, v: 0.6 });
    expectState(withRgb(state, [128, 128, 128]), { h: 220, s: 0, v: 128 / 255 }, 'gray');
    expectState(withRgb(state, [255, 255, 255]), { h: 220, s: 0, v: 1 }, 'white');
    expectState(withRgb(state, [0, 0, 0]), { h: 220, s: 0.8, v: 0 }, 'black');
    expectState(withRgb(state, [30, 58, 138]), { h: 224.4444444444, s: 0.7826086957, v: 138 / 255 }, 'blue');
    expectState(withRgb(state, [255, 0, 0]), { h: 0, s: 1, v: 1 }, 'red');
    expect(state).toEqual({ h: 220, s: 0.8, v: 0.6 });
  });

  test('edits channels and hex through RGB conversion', async () => {
    const { pickerFrom, pickerColor, withChannel, withHex } = await import('../src/colors/picker');
    const blue = Object.freeze(pickerFrom('#1E3A8A'));
    expect(pickerColor(withChannel(blue, 0, 255))).toBe('#FF3A8A');
    expect(pickerColor(withChannel(blue, 0, 0))).toBe('#003A8A');
    expect(pickerColor(withChannel(blue, 1, 255))).toBe('#1EFF8A');
    expect(pickerColor(withChannel(blue, 1, 0))).toBe('#1E008A');
    expect(pickerColor(withChannel(blue, 2, 255))).toBe('#1E3AFF');
    expect(pickerColor(withChannel(blue, 2, 0))).toBe('#1E3A00');
    expect(pickerColor(blue)).toBe('#1E3A8A');

    const fromHex = withHex(blue, '  #ff3A8a ');
    expect(fromHex).not.toBeNull();
    if (fromHex !== null) expect(pickerColor(fromHex)).toBe('#FF3A8A');
    const bare = withHex(blue, '00ff00');
    expect(bare).not.toBeNull();
    if (bare !== null) expect(pickerColor(bare)).toBe('#00FF00');
    for (const text of ['', '#12345', '#1E3A8AFF', 'blue', '#GG0000', '#1E 3A8A']) {
      expect(withHex(blue, text), JSON.stringify(text)).toBeNull();
    }

    // Grays and black keep the thumbs where they are, through hex and channels alike.
    const state = Object.freeze({ h: 220, s: 0.8, v: 0.6 });
    expectState(withHex(state, '#808080'), { h: 220, s: 0, v: 128 / 255 }, 'hex gray');
    expectState(withHex(state, '#000000'), { h: 220, s: 0.8, v: 0 }, 'hex black');
    const dark = Object.freeze({ h: 220, s: 0.8, v: 0 });
    expectState(withChannel(dark, 0, 0), { h: 220, s: 0.8, v: 0 }, 'channel black');
    const grayish = Object.freeze(pickerFrom('#808000'));
    expectState(withChannel(grayish, 2, 128), { h: 60, s: 0, v: 128 / 255 }, 'channel gray');
    expect(state).toEqual({ h: 220, s: 0.8, v: 0.6 });
  });

  test('handles spectrum keys and clamps at edges', async () => {
    const { spectrumKey } = await import('../src/colors/picker');
    const state = Object.freeze({ h: 180, s: 0.5, v: 0.7 });
    expectState(spectrumKey(state, 'ArrowLeft'), { h: 176.4, s: 0.5, v: 0.7 }, 'left');
    expectState(spectrumKey(state, 'ArrowRight'), { h: 183.6, s: 0.5, v: 0.7 }, 'right');
    expectState(spectrumKey(state, 'ArrowUp'), { h: 180, s: 0.51, v: 0.7 }, 'up');
    expectState(spectrumKey(state, 'ArrowDown'), { h: 180, s: 0.49, v: 0.7 }, 'down');

    expectState(spectrumKey({ h: 0, s: 0.5, v: 0.7 }, 'ArrowLeft'), { h: 0, s: 0.5, v: 0.7 }, 'hue 0 left');
    expectState(spectrumKey({ h: 2, s: 0.5, v: 0.7 }, 'ArrowLeft'), { h: 0, s: 0.5, v: 0.7 }, 'hue 2 left');
    expectState(
      spectrumKey({ h: 359, s: 0.5, v: 0.7 }, 'ArrowRight'),
      { h: 360, s: 0.5, v: 0.7 },
      'hue 359 right',
    );
    expectState(spectrumKey({ h: 360, s: 0.5, v: 0.7 }, 'ArrowRight'), { h: 360, s: 0.5, v: 0.7 }, 'hue 360');
    expectState(spectrumKey({ h: 90, s: 1, v: 0.7 }, 'ArrowUp'), { h: 90, s: 1, v: 0.7 }, 's 1 up');
    expectState(spectrumKey({ h: 90, s: 0.995, v: 0.7 }, 'ArrowUp'), { h: 90, s: 1, v: 0.7 }, 's .995 up');
    expectState(spectrumKey({ h: 90, s: 0, v: 0.7 }, 'ArrowDown'), { h: 90, s: 0, v: 0.7 }, 's 0 down');
    expectState(
      spectrumKey({ h: 90, s: 0.005, v: 0.7 }, 'ArrowDown'),
      { h: 90, s: 0, v: 0.7 },
      's .005 down',
    );

    for (const key of ['Enter', 'Tab', ' ', 'a', 'Home', 'PageUp']) {
      expect(spectrumKey(state, key), JSON.stringify(key)).toBeNull();
    }
    expect(state).toEqual({ h: 180, s: 0.5, v: 0.7 });
  });

  test('handles brightness keys and drawing helpers', async () => {
    const { brightnessKey, thumbAt, dimOpacity, trackEnd } = await import('../src/colors/picker');
    const state = Object.freeze({ h: 180, s: 0.25, v: 0.5 });
    const steps: [string, number][] = [
      ['ArrowLeft', 0.49],
      ['ArrowDown', 0.49],
      ['ArrowRight', 0.51],
      ['ArrowUp', 0.51],
      ['PageDown', 0.4],
      ['PageUp', 0.6],
      ['Home', 0],
      ['End', 1],
    ];
    for (const [key, v] of steps) {
      expectState(brightnessKey(state, key), { h: 180, s: 0.25, v }, key);
    }
    const low = (v: number) => ({ h: 180, s: 0.25, v });
    expectState(brightnessKey(low(0.005), 'ArrowDown'), low(0), 'down at .005');
    expectState(brightnessKey(low(0), 'ArrowLeft'), low(0), 'left at 0');
    expectState(brightnessKey(low(0.05), 'PageDown'), low(0), 'page down at .05');
    expectState(brightnessKey(low(0.995), 'ArrowUp'), low(1), 'up at .995');
    expectState(brightnessKey(low(1), 'ArrowRight'), low(1), 'right at 1');
    expectState(brightnessKey(low(0.95), 'PageUp'), low(1), 'page up at .95');
    for (const key of ['Enter', 'Tab', ' ', 'a']) {
      expect(brightnessKey(state, key), JSON.stringify(key)).toBeNull();
    }
    expect(state).toEqual({ h: 180, s: 0.25, v: 0.5 });

    const drawn = Object.freeze({ h: 180, s: 0.25, v: 0.4 });
    const thumb = thumbAt(drawn);
    expect(thumb.x).toBeCloseTo(0.5, 9);
    expect(thumb.y).toBeCloseTo(0.75, 9);
    expect(dimOpacity(drawn)).toBeCloseTo(0.6, 9);
    expect(trackEnd(drawn)).toBe('#BFFFFF');
    expect(trackEnd({ h: 0, s: 1, v: 0 })).toBe('#FF0000');
  });
});
