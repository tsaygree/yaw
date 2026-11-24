// A display's own editors (DESIGN.md §9.5): the column's background and color editors take an optional target and
// send every edit to it, so a display's own editor changes only that display's settings; without a target they
// keep the shared target. The modules are pure (no Solid, no DOM); they are imported inside each test. The writes
// below are a small recording double: each queued command is built at once. Inputs are synthetic.
import { describe, expect, test } from 'vitest';
import type { Background } from '../src/contract/generated/Background';
import type { Command } from '../src/contract/generated/Command';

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

// The same background as a color slideshow.
const colorBackground = (): Background => ({ ...pictureBackground(), source: 'color', mode: 'slideshow' });

// Writes that build each queued command at once and record it.
const recording = () => {
  const queued: Command[] = [];
  return {
    queued,
    writes: {
      push: (build: () => Command) => {
        queued.push(build());
      },
      busy: () => false,
      onBusy: () => () => {},
    },
  };
};

const DISPLAY_B = { kind: 'display', key: 'B' } as const;

describe('display editors', () => {
  test('a display editor sends its edits to the display', async () => {
    const { createBackgroundEditor } = await import('../src/theme/editor');
    const { setFit, settingsFrom } = await import('../src/theme/edit');
    const background = pictureBackground();
    const { queued, writes } = recording();
    const editor = createBackgroundEditor({
      theme: 'light',
      background: () => background,
      writes,
      onChange: () => {},
      target: DISPLAY_B,
    });
    editor.edit(setFit('pictureSlideshow', 'fit'));
    expect(queued).toStrictEqual([
      {
        type: 'setBackground',
        target: { kind: 'display', key: 'B' },
        theme: 'light',
        settings: setFit('pictureSlideshow', 'fit')(settingsFrom(background)),
      },
    ]);
    editor.dispose();
  });

  test('a display color editor sends its edits to the display', async () => {
    const { createColorEditor } = await import('../src/colors/editor');
    const { settingsOf } = await import('../src/colors/edit');
    const background = colorBackground();
    const { queued, writes } = recording();
    const editor = createColorEditor({
      theme: 'light',
      background: () => background,
      writes,
      onChange: () => {},
      target: DISPLAY_B,
    });
    const part = { value: '#A1B2C3', colors: ['#0A0B0C', '#123456', '#ABCDEF'] };
    editor.edit(() => part);
    expect(queued).toStrictEqual([
      {
        type: 'setBackground',
        target: { kind: 'display', key: 'B' },
        theme: 'light',
        settings: settingsOf(background, part),
      },
    ]);
    editor.dispose();
  });

  test('editors without a target keep the shared target', async () => {
    const { createBackgroundEditor } = await import('../src/theme/editor');
    const { createColorEditor } = await import('../src/colors/editor');
    const { setFit } = await import('../src/theme/edit');
    const pictures = recording();
    const backgroundEditor = createBackgroundEditor({
      theme: 'light',
      background: pictureBackground,
      writes: pictures.writes,
      onChange: () => {},
    });
    backgroundEditor.edit(setFit('pictureSlideshow', 'fit'));
    const colors = recording();
    const colorEditor = createColorEditor({
      theme: 'dark',
      background: colorBackground,
      writes: colors.writes,
      onChange: () => {},
    });
    colorEditor.edit(() => ({ value: '#A1B2C3', colors: ['#ABCDEF'] }));
    for (const command of [...pictures.queued, ...colors.queued]) {
      expect(command.type === 'setBackground' ? command.target : null).toStrictEqual({ kind: 'shared' });
    }
    expect(pictures.queued.length + colors.queued.length).toBe(2);
    backgroundEditor.dispose();
    colorEditor.dispose();
  });
});
