// The Displays list's model (DESIGN.md §9.5): when the list shows, its rows (number order, labels and
// statuses), the summary of a display's own settings, the spread line of the displays that use the settings
// above, "Not used now", Identify displays and the texts. The module is pure (no Solid, no DOM); it is imported
// inside each test. Snapshots are normal.json with synthetic displays and settings.
import { describe, expect, test } from 'vitest';
import normalJson from '../src/contract/fixtures/normal.json';
import type { Background } from '../src/contract/generated/Background';
import type { Current } from '../src/contract/generated/Current';
import type { DisplaySettings } from '../src/contract/generated/DisplaySettings';
import type { DisplayView } from '../src/contract/generated/DisplayView';
import type { Snapshot } from '../src/contract/generated/Snapshot';

const HDR = 'C:/Users/you/Pictures/HDR';

const normal = (): Snapshot => structuredClone(normalJson) as Snapshot;

const nothing: Current = { kind: 'nothing' };

const display = (key: string, number: number, name: string | null, connected: boolean): DisplayView => ({
  key,
  number,
  name,
  connected,
  size: connected ? { width: 2560, height: 1440 } : null,
  light: { current: nothing, pictures: null },
  dark: { current: nothing, pictures: null },
});

const A = display('A', 1, 'IPS 27', true);
const B = display('B', 2, 'OLED 27', true);
const C = display('C', 3, null, false);

// The normal Light background as a one-minute slideshow of HDR with Fill.
const hdrSlideshow = (): Background => {
  const background = structuredClone(normal().config.light.background);
  background.source = 'picture';
  background.mode = 'slideshow';
  background.pictureSlideshow.folder = HDR;
  background.pictureSlideshow.intervalMinutes = 1;
  background.pictureSlideshow.fit = 'fill';
  return background;
};

const own = (
  light: Background | null,
  dark: Background | null = null,
  name: string | null = null,
): DisplaySettings => ({
  name,
  light: light === null ? null : { background: light },
  dark: dark === null ? null : { background: dark },
});

const withDisplays = (displays: DisplayView[], entries: Record<string, DisplaySettings> = {}): Snapshot => {
  const snapshot = normal();
  snapshot.displays = displays;
  snapshot.config.displays = entries;
  return snapshot;
};

// A background from the normal Light one with these changes.
const background = (change: (background: Background) => void): Background => {
  const value = structuredClone(normal().config.light.background);
  change(value);
  return value;
};

describe('displays list model', () => {
  test('the list shows with two displays or with own settings', async () => {
    const { showList } = await import('../src/displays/view');
    expect(showList(withDisplays([]))).toBe(false);
    expect(showList(withDisplays([A]))).toBe(false);
    expect(showList(withDisplays([A, B]))).toBe(true);
    expect(showList(withDisplays([A], { A: own(null, hdrSlideshow()) }))).toBe(true);
    expect(showList(withDisplays([{ ...C, number: 1 }], { C: own(hdrSlideshow()) }))).toBe(true);
  });

  test('rows are in number order with labels and statuses', async () => {
    const { rows } = await import('../src/displays/view');
    const snapshot = withDisplays([A, B, C], { B: own(hdrSlideshow()) });
    expect(rows(snapshot, 'light')).toStrictEqual([
      {
        key: 'A',
        number: 1,
        label: '1 · IPS 27',
        status: 'Uses the settings above',
        own: false,
        connected: true,
      },
      {
        key: 'B',
        number: 2,
        label: '2 · OLED 27',
        status: 'Own: HDR folder, every 1 min, Fill',
        own: true,
        connected: true,
      },
      {
        key: 'C',
        number: 3,
        label: 'Display 3',
        status: 'Uses the settings above · not connected',
        own: false,
        connected: false,
      },
    ]);
  });

  test('summaries describe each own setting', async () => {
    const { summary } = await import('../src/displays/view');
    const cases: [Background, string][] = [
      [
        background((b) => {
          b.source = 'none';
        }),
        "Own: don't change",
      ],
      [
        background((b) => {
          b.source = 'picture';
          b.mode = 'single';
          b.picture.path = 'C:/Users/you/Pictures/Single/sun.jpg';
          b.picture.fit = 'fill';
        }),
        'Own: sun.jpg, Fill',
      ],
      [
        background((b) => {
          b.source = 'picture';
          b.mode = 'single';
          b.picture.path = null;
          b.picture.fit = 'fit';
        }),
        'Own: no picture, Fit',
      ],
      [
        background((b) => {
          b.source = 'picture';
          b.mode = 'slideshow';
          b.pictureSlideshow.folder = 'C:\\Users\\you\\Pictures\\HDR';
          b.pictureSlideshow.intervalMinutes = 1;
          b.pictureSlideshow.fit = 'fill';
        }),
        'Own: HDR folder, every 1 min, Fill',
      ],
      [
        background((b) => {
          b.source = 'picture';
          b.mode = 'slideshow';
          b.pictureSlideshow.folder = null;
          b.pictureSlideshow.intervalMinutes = 5;
          b.pictureSlideshow.fit = 'center';
        }),
        'Own: no folder, every 5 min, Center',
      ],
      [
        background((b) => {
          b.source = 'color';
          b.mode = 'single';
          b.color.value = '#1E3A8A';
        }),
        'Own: color #1E3A8A',
      ],
      [
        background((b) => {
          b.source = 'color';
          b.mode = 'slideshow';
          b.colorSlideshow.colors = ['#1E3A8A', '#4C4A48', '#000000', '#5C4033'];
          b.colorSlideshow.intervalMinutes = 2;
        }),
        'Own: 4 colors, every 2 min',
      ],
      [
        background((b) => {
          b.source = 'color';
          b.mode = 'slideshow';
          b.colorSlideshow.colors = ['#1E3A8A'];
          b.colorSlideshow.intervalMinutes = 2;
        }),
        'Own: 1 color, every 2 min',
      ],
    ];
    for (const [value, text] of cases) expect(summary(value), text).toBe(text);
  });

  test('the spread line needs two connected followers of a shared slideshow', async () => {
    const { spreadLine } = await import('../src/displays/view');
    const pictures = withDisplays([A, B]);
    expect(spreadLine(pictures, 'light')).toStrictEqual({
      count: 2,
      kind: 'picture',
      spread: pictures.config.light.spread.pictureSlideshow,
      text: 'The 2 displays that use the settings above show',
      choices: [
        { value: 'same', label: 'The same picture' },
        { value: 'different', label: 'Different pictures' },
      ],
      reason: null,
    });

    const colors = withDisplays([A, B, display('D', 3, null, true)]);
    expect(spreadLine(colors, 'dark')).toStrictEqual({
      count: 3,
      kind: 'color',
      spread: colors.config.dark.spread.colorSlideshow,
      text: 'The 3 displays that use the settings above show',
      choices: [
        { value: 'same', label: 'The same color' },
        { value: 'different', label: 'Different colors' },
      ],
      reason: null,
    });

    expect(spreadLine(withDisplays([A, C]), 'light')).toBeNull();
    const single = withDisplays([A, B]);
    single.config.light.background.mode = 'single';
    expect(spreadLine(single, 'light')).toBeNull();
  });

  test('not used now when no connected display follows', async () => {
    const { notUsedNow, notUsedText } = await import('../src/displays/view');
    const ownDark = withDisplays([A], { A: own(null, hdrSlideshow()) });
    expect(notUsedNow(ownDark, 'dark')).toBe(true);
    expect(notUsedNow(ownDark, 'light')).toBe(false);
    expect(notUsedText('dark')).toBe(
      'Every display has its own Dark settings below. These apply to displays you connect later.',
    );
    expect(notUsedText('light')).toBe(
      'Every display has its own Light settings below. These apply to displays you connect later.',
    );
    const noList = withDisplays([]);
    expect(notUsedNow(noList, 'light')).toBe(false);
    expect(notUsedNow(noList, 'dark')).toBe(false);
  });

  test('identify shows with two or more listed displays', async () => {
    const { identifyVisible } = await import('../src/displays/view');
    expect(identifyVisible(withDisplays([]))).toBe(false);
    expect(identifyVisible(withDisplays([A]))).toBe(false);
    expect(identifyVisible(withDisplays([A, B]))).toBe(true);
    expect(identifyVisible(withDisplays([A, B, C]))).toBe(true);
  });

  test('texts', async () => {
    const { customizeTitle, resetExtra, usedSharedText } = await import('../src/displays/view');
    expect(customizeTitle(2, 'light')).toBe(
      'Give display 2 its own Light settings, starting from the settings above',
    );
    expect(usedSharedText(2, 'light')).toBe('Display 2 uses the shared Light settings again.');
    expect(resetExtra(withDisplays([A, B], { B: own(hdrSlideshow()) }))).toBe(
      ' Displays lose their own settings.',
    );
    expect(resetExtra(withDisplays([A, B], { B: own(null, null, 'OLED 27') }))).toBe('');
    expect(resetExtra(withDisplays([A, B]))).toBe('');
  });
});
