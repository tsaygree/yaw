// The Displays list's commands (DESIGN.md §4.3, §9.5): Customize, Use the settings above again, Undo, the spread
// and Identify displays carry a display key and a theme, never a path; the column's commands take an optional
// target, so a display's own editor sends them to that display. The modules are pure (no Solid, no DOM); they are
// imported inside each test. Inputs are synthetic.
import { describe, expect, test } from 'vitest';
import type { Background } from '../src/contract/generated/Background';

// A picture slideshow with both display-only paths set.
const pictureBackground = (): Background => ({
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

describe('display commands', () => {
  test('display commands carry a key and a theme, never a path', async () => {
    const { customizeCommand, identifyCommand, spreadCommand, undoUseSharedCommand, useSharedCommand } =
      await import('../src/displays/commands');
    const cases: [() => unknown, unknown][] = [
      [() => customizeCommand('B', 'light'), { type: 'customizeDisplay', key: 'B', theme: 'light' }],
      [() => useSharedCommand('B', 'dark'), { type: 'useSharedSettings', key: 'B', theme: 'dark' }],
      [() => undoUseSharedCommand('B', 'light'), { type: 'undoUseSharedSettings', key: 'B', theme: 'light' }],
      [
        () => spreadCommand('light', 'picture', 'same'),
        { type: 'setSpread', theme: 'light', slideshow: 'picture', spread: 'same' },
      ],
      [
        () => spreadCommand('dark', 'color', 'different'),
        { type: 'setSpread', theme: 'dark', slideshow: 'color', spread: 'different' },
      ],
      [() => identifyCommand(), { type: 'identifyDisplays' }],
    ];
    for (const [build, expected] of cases) {
      const first = build();
      expect(first).toStrictEqual(expected);
      expect(build(), 'a new object per call').not.toBe(first);
      const text = JSON.stringify(first);
      expect(text).not.toContain('"path"');
      expect(text).not.toContain('"folder"');
    }
  });

  test('column commands take an optional target', async () => {
    const { backgroundCommand, chooseCommand, settingsFrom } = await import('../src/theme/edit');
    const { partOf, setBackgroundCommand } = await import('../src/colors/edit');
    const display = { kind: 'display', key: 'B' } as const;
    const background = pictureBackground();
    const settings = settingsFrom(background);

    expect(backgroundCommand('light', settings).target).toStrictEqual({ kind: 'shared' });
    expect(backgroundCommand('light', settings, display)).toStrictEqual({
      type: 'setBackground',
      target: { kind: 'display', key: 'B' },
      theme: 'light',
      settings,
    });
    expect(chooseCommand('dark', 'folder', display)).toStrictEqual({
      type: 'chooseFolder',
      target: { kind: 'display', key: 'B' },
      theme: 'dark',
    });
    const command = setBackgroundCommand('light', background, partOf(background), display);
    expect(command.type === 'setBackground' ? command.target : null).toStrictEqual({
      kind: 'display',
      key: 'B',
    });
  });
});
