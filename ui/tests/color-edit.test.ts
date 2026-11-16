// The colors controls' edits (DESIGN.md §9.2): the 24 presets, choosing a swatch or a custom color for a single
// color or a color slideshow, removing and reordering list entries, and the path-free commands built from a
// theme's background. The module is pure (no Solid, no DOM); it is imported inside each test. Inputs are frozen:
// no edit may change them.
import { describe, expect, test } from 'vitest';
import type { Background } from '../src/contract/generated/Background';
import type { Current } from '../src/contract/generated/Current';

const A = '#A1B2C3';
const B = '#0A0B0C';
const C = '#123456';
const D = '#FEDCBA';

const deepFreeze = <T>(value: T): T => {
  if (typeof value === 'object' && value !== null) {
    for (const inner of Object.values(value)) deepFreeze(inner);
    Object.freeze(value);
  }
  return value;
};

const part = (value: string, colors: string[]) => deepFreeze({ value, colors });

// A synthetic background: both display-only paths set, every other field different from its default, and an
// unknown key at the top and inside a nested object.
const background = (): Background =>
  deepFreeze({
    source: 'color',
    mode: 'slideshow',
    picture: { path: 'C:\\Users\\you\\Pictures\\Single\\sun.jpg', fit: 'center', fill: '#102030' },
    pictureSlideshow: {
      folder: 'C:\\Users\\you\\Pictures\\Day',
      includeSubfolders: true,
      intervalMinutes: 15,
      shuffle: true,
      fit: 'tile',
      fill: '#405060',
    },
    color: { value: '#708090' },
    colorSlideshow: { colors: [A, B], intervalMinutes: 30, shuffle: true, unknownInner: 1 },
    unknownTop: 'extra',
  } as Background);

// What settingsOf must give for background() with the part's colors.
const expectedSettings = (value: string, colors: string[]) => ({
  source: 'color',
  mode: 'slideshow',
  picture: { fit: 'center', fill: '#102030' },
  pictureSlideshow: {
    includeSubfolders: true,
    intervalMinutes: 15,
    shuffle: true,
    fit: 'tile',
    fill: '#405060',
  },
  color: { value },
  colorSlideshow: { colors, intervalMinutes: 30, shuffle: true },
});

// Every key of a JSON-like value, at any depth.
const keysOf = (value: unknown): string[] => {
  if (typeof value !== 'object' || value === null) return [];
  return Object.entries(value).flatMap(([key, inner]) => [key, ...keysOf(inner)]);
};

describe('color edits', () => {
  test('exposes the mockup palette and fallback', async () => {
    const { PALETTE, FALLBACK_START } = await import('../src/colors/edit');
    expect([...PALETTE]).toEqual([
      '#FFFFFF',
      '#F3F3F3',
      '#E3E8EF',
      '#FDE2E4',
      '#FFF1C1',
      '#DFF5E1',
      '#D6ECFF',
      '#E8DEFF',
      '#0063B1',
      '#2D7D9A',
      '#00B294',
      '#498205',
      '#FFB900',
      '#E74856',
      '#8764B8',
      '#7A7574',
      '#000000',
      '#1F1F1F',
      '#4C4A48',
      '#5C4033',
      '#1E3A8A',
      '#0B3D2E',
      '#4A154B',
      '#2B2B40',
    ]);
    expect(new Set(PALETTE).size).toBe(24);
    expect(FALLBACK_START).toBe('#3A6EA5');
  });

  test('selects a single swatch without touching slideshow colors', async () => {
    const { pickSwatch, pickCustom } = await import('../src/colors/edit');
    for (const pick of [pickSwatch, pickCustom]) {
      const input = part(A, [B, C]);
      expect(pick('single', input, D)).toEqual({ value: D, colors: [B, C] });
      expect(pick('single', input, B)).toEqual({ value: B, colors: [B, C] });
      expect(pick('single', input, A)).toBeNull();
      expect(pick('single', input, A.toLowerCase())).toBeNull();
      expect(pick('single', part(A.toLowerCase(), []), A)).toBeNull();
      expect(input).toEqual({ value: A, colors: [B, C] });
    }
  });

  test('toggles slideshow swatches and only appends custom colors', async () => {
    const { pickSwatch, pickCustom } = await import('../src/colors/edit');
    const input = part(D, [A, B, A]);
    // A swatch toggles: a listed color loses every copy, another is appended.
    expect(pickSwatch('slideshow', input, A)).toEqual({ value: D, colors: [B] });
    expect(pickSwatch('slideshow', input, A.toLowerCase())).toEqual({ value: D, colors: [B] });
    expect(pickSwatch('slideshow', input, B)).toEqual({ value: D, colors: [A, A] });
    expect(pickSwatch('slideshow', input, C)).toEqual({ value: D, colors: [A, B, A, C] });
    expect(pickSwatch('slideshow', part(D, []), C)).toEqual({ value: D, colors: [C] });
    // A custom color is only ever added.
    expect(pickCustom('slideshow', input, A)).toBeNull();
    expect(pickCustom('slideshow', input, B.toLowerCase())).toBeNull();
    expect(pickCustom('slideshow', input, C)).toEqual({ value: D, colors: [A, B, A, C] });
    expect(pickCustom('slideshow', part(D, []), C)).toEqual({ value: D, colors: [C] });
    expect(input).toEqual({ value: D, colors: [A, B, A] });
  });

  test('removes an occurrence and reorders by final index', async () => {
    const { removeAt, moveColor } = await import('../src/colors/edit');
    const input = part(D, [A, B, C]);
    expect(removeAt(input, 1)).toEqual({ value: D, colors: [A, C] });
    expect(removeAt(input, 0)).toEqual({ value: D, colors: [B, C] });
    expect(removeAt(input, 2)).toEqual({ value: D, colors: [A, B] });
    expect(moveColor(input, 0, 2)).toEqual({ value: D, colors: [B, C, A] });
    expect(moveColor(input, 2, 0)).toEqual({ value: D, colors: [C, A, B] });
    expect(moveColor(input, 0, 1)).toEqual({ value: D, colors: [B, A, C] });
    expect(moveColor(input, 2, 1)).toEqual({ value: D, colors: [A, C, B] });

    // Only the addressed occurrence of a duplicate.
    const twice = part(D, [A, B, A]);
    expect(removeAt(twice, 2)).toEqual({ value: D, colors: [A, B] });
    expect(removeAt(twice, 0)).toEqual({ value: D, colors: [B, A] });
    expect(moveColor(twice, 2, 1)).toEqual({ value: D, colors: [A, A, B] });

    for (const index of [-1, 3, 1.5, Number.NaN]) {
      expect(removeAt(input, index), `remove ${index}`).toBeNull();
    }
    for (const [from, to] of [
      [1, 1],
      [-1, 0],
      [0, -1],
      [3, 0],
      [0, 3],
      [0.5, 2],
      [0, 1.5],
      [Number.NaN, 1],
    ] as const) {
      expect(moveColor(input, from, to), `move ${from} -> ${to}`).toBeNull();
    }
    expect(input).toEqual({ value: D, colors: [A, B, C] });
    expect(twice).toEqual({ value: D, colors: [A, B, A] });
  });

  test('builds explicit complete path free settings', async () => {
    const { settingsOf } = await import('../src/colors/edit');
    const source = background();
    const settings = settingsOf(source, part(C, [D, A]));
    expect(settings).toStrictEqual(expectedSettings(C, [D, A]));
    const keys = keysOf(settings);
    for (const banned of ['path', 'folder', 'unknownTop', 'unknownInner']) {
      expect(keys, banned).not.toContain(banned);
    }
    // The settings own their list: it is not the part's or the background's array.
    const colors = [D, A];
    const own = settingsOf(source, { value: C, colors });
    expect(own.colorSlideshow.colors).toEqual(colors);
    expect(own.colorSlideshow.colors).not.toBe(colors);
    expect(own.colorSlideshow.colors).not.toBe(source.colorSlideshow.colors);
    expect(source.picture.path).toBe('C:\\Users\\you\\Pictures\\Single\\sun.jpg');
    expect(source.colorSlideshow.colors).toEqual([A, B]);
  });

  test('builds shared background and recent commands', async () => {
    const { setBackgroundCommand, addRecentColorCommand, partOf } = await import('../src/colors/edit');
    const source = background();
    expect(partOf(source)).toEqual({ value: '#708090', colors: [A, B] });
    for (const theme of ['light', 'dark'] as const) {
      const command = setBackgroundCommand(theme, source, part(B, [C]));
      expect(command).toStrictEqual({
        type: 'setBackground',
        target: { kind: 'shared' },
        theme,
        settings: expectedSettings(B, [C]),
      });
      for (const banned of ['path', 'folder', 'unknownTop', 'unknownInner']) {
        expect(keysOf(command), `${theme} ${banned}`).not.toContain(banned);
      }
    }
    expect(addRecentColorCommand('#1E3A8A')).toStrictEqual({ type: 'addRecentColor', color: '#1E3A8A' });
  });

  test('chooses picker starts and current marks', async () => {
    const { pickerStart, isOnScreen, FALLBACK_START } = await import('../src/colors/edit');
    const single: Background = { ...background(), mode: 'single' };
    const slideshow = background();
    const onScreen: Current = { kind: 'color', value: '#1e3a8a' };
    const others: Current[] = [
      { kind: 'own' },
      { kind: 'picture', path: 'C:\\Users\\you\\Pictures\\Single\\sun.jpg', fit: 'fill', fill: '#1E3A8A' },
      { kind: 'nothing' },
    ];

    expect(pickerStart(single, onScreen)).toBe('#708090');
    for (const current of others) expect(pickerStart(single, current), current.kind).toBe('#708090');
    expect(pickerStart(slideshow, onScreen).toUpperCase()).toBe('#1E3A8A');
    for (const current of others) expect(pickerStart(slideshow, current), current.kind).toBe(FALLBACK_START);

    expect(isOnScreen(onScreen, '#1E3A8A')).toBe(true);
    expect(isOnScreen(onScreen, '#1e3a8a')).toBe(true);
    expect(isOnScreen(onScreen, '#1E3A8B')).toBe(false);
    for (const current of others) expect(isOnScreen(current, '#1E3A8A'), current.kind).toBe(false);
  });
});
