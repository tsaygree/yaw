// A theme column's background edits (DESIGN.md §9.2): the path-free settings of a background, the patches each
// control applies, the display copy with the saved paths, and the commands the column sends. No path ever comes
// from the UI. The module is pure (no Solid, no DOM); it is imported inside each test. Inputs are synthetic and
// frozen: no edit may change them.
import { describe, expect, test } from 'vitest';
import type { Background } from '../src/contract/generated/Background';
import type { BackgroundSettings } from '../src/contract/generated/BackgroundSettings';

const deepFreeze = <T>(value: T): T => {
  if (typeof value === 'object' && value !== null) {
    for (const inner of Object.values(value)) deepFreeze(inner);
    Object.freeze(value);
  }
  return value;
};

// Every key of a JSON-like value, at any depth.
const keysOf = (value: unknown): string[] => {
  if (typeof value !== 'object' || value === null) return [];
  return Object.entries(value).flatMap(([key, inner]) => [key, ...keysOf(inner)]);
};

const expectPathFree = (value: unknown, why = '') => {
  for (const banned of ['path', 'folder']) expect(keysOf(value), why).not.toContain(banned);
};

// A synthetic background: both display-only paths set, every other field different from its default.
const background = (): Background =>
  deepFreeze({
    source: 'picture',
    mode: 'slideshow',
    picture: { path: 'C:/Users/you/Pictures/Single/sun.jpg', fit: 'center', fill: '#102030' },
    pictureSlideshow: {
      folder: 'C:/Users/you/Pictures/Day',
      includeSubfolders: true,
      intervalMinutes: 15,
      shuffle: true,
      fit: 'tile',
      fill: '#405060',
    },
    color: { value: '#A1B2C3' },
    colorSlideshow: { colors: ['#0A0B0C', '#123456'], intervalMinutes: 30, shuffle: true },
  });

// Its path-free settings, written out.
const EXPECTED: BackgroundSettings = deepFreeze({
  source: 'picture',
  mode: 'slideshow',
  picture: { fit: 'center', fill: '#102030' },
  pictureSlideshow: {
    includeSubfolders: true,
    intervalMinutes: 15,
    shuffle: true,
    fit: 'tile',
    fill: '#405060',
  },
  color: { value: '#A1B2C3' },
  colorSlideshow: { colors: ['#0A0B0C', '#123456'], intervalMinutes: 30, shuffle: true },
});

// A JSON copy of a value carrying extra keys, cast past the types.
const withExtras = <T>(value: T, add: (copy: Record<string, Record<string, unknown>>) => void): T => {
  const copy = structuredClone(value) as unknown as Record<string, Record<string, unknown>>;
  add(copy);
  return copy as unknown as T;
};

describe('theme edit', () => {
  test('settings from a background are complete and path free', async () => {
    const { settingsFrom } = await import('../src/theme/edit');
    const bg = background();
    const before = structuredClone(bg);
    const settings = settingsFrom(bg);
    expect(settings).toStrictEqual(EXPECTED);
    expectPathFree(settings);
    expect(settings.colorSlideshow.colors).not.toBe(bg.colorSlideshow.colors);
    expect(bg).toStrictEqual(before);

    const extra = withExtras(bg, (copy) => {
      copy.extra = { injected: true };
      const picture = copy.picture;
      if (picture) picture.extra = 'injected';
    });
    expect(settingsFrom(deepFreeze(extra))).toStrictEqual(EXPECTED);
  });

  test('each patch sets only its own field and is idempotent', async () => {
    const edit = await import('../src/theme/edit');
    const base = deepFreeze(edit.settingsFrom(background()));
    const before = structuredClone(base);
    const cases: [string, (settings: BackgroundSettings) => BackgroundSettings, BackgroundSettings][] = [
      ['source', edit.setSource('color'), { ...EXPECTED, source: 'color' }],
      ['mode', edit.setMode('single'), { ...EXPECTED, mode: 'single' }],
      [
        'picture fit',
        edit.setFit('picture', 'fill'),
        { ...EXPECTED, picture: { fit: 'fill', fill: '#102030' } },
      ],
      [
        'slideshow fit',
        edit.setFit('pictureSlideshow', 'span'),
        { ...EXPECTED, pictureSlideshow: { ...EXPECTED.pictureSlideshow, fit: 'span' } },
      ],
      [
        'picture fill',
        edit.setFill('picture', '#ABCDEF'),
        { ...EXPECTED, picture: { fit: 'center', fill: '#ABCDEF' } },
      ],
      [
        'slideshow fill',
        edit.setFill('pictureSlideshow', '#FEDCBA'),
        { ...EXPECTED, pictureSlideshow: { ...EXPECTED.pictureSlideshow, fill: '#FEDCBA' } },
      ],
      [
        'picture interval',
        edit.setIntervalMinutes('pictureSlideshow', 45),
        { ...EXPECTED, pictureSlideshow: { ...EXPECTED.pictureSlideshow, intervalMinutes: 45 } },
      ],
      [
        'color interval',
        edit.setIntervalMinutes('colorSlideshow', 90),
        { ...EXPECTED, colorSlideshow: { ...EXPECTED.colorSlideshow, intervalMinutes: 90 } },
      ],
      [
        'picture shuffle',
        edit.setShuffle('pictureSlideshow', false),
        { ...EXPECTED, pictureSlideshow: { ...EXPECTED.pictureSlideshow, shuffle: false } },
      ],
      [
        'color shuffle',
        edit.setShuffle('colorSlideshow', false),
        { ...EXPECTED, colorSlideshow: { ...EXPECTED.colorSlideshow, shuffle: false } },
      ],
      [
        'subfolders',
        edit.setSubfolders(false),
        { ...EXPECTED, pictureSlideshow: { ...EXPECTED.pictureSlideshow, includeSubfolders: false } },
      ],
    ];
    for (const [why, patch, expected] of cases) {
      const once = patch(base);
      expect(once, why).toStrictEqual(expected);
      expect(patch(deepFreeze(structuredClone(once))), why).toStrictEqual(once);
      expect(once, why).not.toBe(base);
      expectPathFree(once, why);
      expect(base, why).toStrictEqual(before);
    }
    expect(edit.setFit('picture', 'center')(base)).toStrictEqual(base);
  });

  test('background with settings keeps the display paths', async () => {
    const { setFit, settingsFrom, withSettings } = await import('../src/theme/edit');
    const bg = background();
    const before = structuredClone(bg);
    const settings = deepFreeze(setFit('picture', 'stretch')(settingsFrom(bg)));
    const settingsBefore = structuredClone(settings);
    expect(withSettings(bg, settings)).toStrictEqual({
      ...before,
      picture: { ...before.picture, fit: 'stretch' },
    });

    const pathless: Background = deepFreeze({
      ...structuredClone(bg),
      picture: { ...bg.picture, path: null },
      pictureSlideshow: { ...bg.pictureSlideshow, folder: null },
    });
    const shown = withSettings(pathless, settings);
    expect(shown.picture.path).toBeNull();
    expect(shown.pictureSlideshow.folder).toBeNull();
    expect(shown.picture.fit).toBe('stretch');

    expect(bg).toStrictEqual(before);
    expect(settings).toStrictEqual(settingsBefore);
  });

  test('commands are shared and path free', async () => {
    const { backgroundCommand, chooseCommand, settingsFrom, switchCommand } = await import(
      '../src/theme/edit'
    );
    const settings = settingsFrom(background());
    const light = backgroundCommand('light', settings);
    const dark = backgroundCommand('dark', settings);
    expect(light).toStrictEqual({
      type: 'setBackground',
      target: { kind: 'shared' },
      theme: 'light',
      settings: EXPECTED,
    });
    expect(dark).toStrictEqual({
      type: 'setBackground',
      target: { kind: 'shared' },
      theme: 'dark',
      settings: EXPECTED,
    });

    const injected = withExtras(settings, (copy) => {
      (copy as Record<string, unknown>).path = 'C:/Users/you/Pictures/top.jpg';
      (copy as Record<string, unknown>).extra = 'injected';
      const picture = copy.picture;
      if (picture) {
        picture.path = 'C:/Users/you/Pictures/sun.jpg';
        picture.extra = 'injected';
      }
      const slideshow = copy.pictureSlideshow;
      if (slideshow) slideshow.folder = 'C:/Users/you/Pictures/Day';
    });
    const cleaned = backgroundCommand('light', deepFreeze(injected));
    expect(cleaned).toStrictEqual({
      type: 'setBackground',
      target: { kind: 'shared' },
      theme: 'light',
      settings: EXPECTED,
    });

    const picture = chooseCommand('light', 'picture');
    const folder = chooseCommand('dark', 'folder');
    const switchNow = switchCommand('switch', 'dark');
    const back = switchCommand('back', 'light');
    expect(picture).toStrictEqual({ type: 'choosePicture', target: { kind: 'shared' }, theme: 'light' });
    expect(folder).toStrictEqual({ type: 'chooseFolder', target: { kind: 'shared' }, theme: 'dark' });
    expect(switchNow).toStrictEqual({ type: 'switchNow', theme: 'dark' });
    expect(back).toStrictEqual({ type: 'backToSchedule' });
    for (const command of [light, dark, cleaned, picture, folder, switchNow, back]) {
      expectPathFree(command, command.type);
    }
  });
});
