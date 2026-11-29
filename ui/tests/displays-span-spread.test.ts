// The spread line while Span works (DESIGN.md §5.3, §6.7, §9.5): Span shows one picture across all displays, so
// the line of the displays that use the column's settings stays, grayed out with its choices disabled and a short
// reason, and keeps the saved choice; it is enabled again when Span stops. The module is pure (no Solid, no DOM);
// it is imported inside each test. Snapshots are normal.json with synthetic displays and settings, and the real
// engine's displays-span-spread fixture.
import { describe, expect, test } from 'vitest';
import normalJson from '../src/contract/fixtures/normal.json';
import type { Background } from '../src/contract/generated/Background';
import type { Current } from '../src/contract/generated/Current';
import type { DisplaySettings } from '../src/contract/generated/DisplaySettings';
import type { DisplayView } from '../src/contract/generated/DisplayView';
import type { Snapshot } from '../src/contract/generated/Snapshot';
import type { Spread } from '../src/contract/generated/Spread';

const REASON = 'Span shows one picture across all displays.';

const normal = (): Snapshot => structuredClone(normalJson) as Snapshot;

const nothing: Current = { kind: 'nothing' };

const display = (key: string, number: number, connected: boolean): DisplayView => ({
  key,
  number,
  name: null,
  connected,
  size: connected ? { width: 2560, height: 1440 } : null,
  light: { current: nothing, pictures: null },
  dark: { current: nothing, pictures: null },
});

const A = display('A', 1, true);
const B = display('B', 2, true);
const C = display('C', 3, false);
const D = display('D', 3, true);

// A copy of the normal Light background, as a display's own settings.
const copy = (): Background => structuredClone(normal().config.light.background);

const own = (light: Background | null, dark: Background | null = null): DisplaySettings => ({
  name: null,
  light: light === null ? null : { background: light },
  dark: dark === null ? null : { background: dark },
});

// normal.json with these displays and entries, and the shared Light picture and slideshow on Span.
const spanned = (displays: DisplayView[], entries: Record<string, DisplaySettings> = {}): Snapshot => {
  const snapshot = normal();
  snapshot.displays = displays;
  snapshot.config.displays = entries;
  snapshot.config.light.background.picture.fit = 'span';
  snapshot.config.light.background.pictureSlideshow.fit = 'span';
  return snapshot;
};

const pictureLine = (count: number, spread: Spread, grayed: boolean) => ({
  count,
  kind: 'picture',
  spread,
  text: `The ${count} displays that use the settings above show`,
  choices: grayed
    ? [
        { value: 'same', label: 'The same picture', disabled: true },
        { value: 'different', label: 'Different pictures', disabled: true },
      ]
    : [
        { value: 'same', label: 'The same picture' },
        { value: 'different', label: 'Different pictures' },
      ],
  reason: grayed ? REASON : null,
});

describe('the spread line under Span', () => {
  test('it grays out while Span works', async () => {
    const { spreadLine } = await import('../src/displays/view');
    expect(spreadLine(spanned([A, B]), 'light')).toStrictEqual(pictureLine(2, 'different', true));
  });

  test('the grayed line keeps the saved choice', async () => {
    const { spreadLine } = await import('../src/displays/view');
    for (const spread of ['same', 'different'] as const) {
      const snapshot = spanned([A, B]);
      snapshot.config.light.spread.pictureSlideshow = spread;
      expect(spreadLine(snapshot, 'light'), spread).toStrictEqual(pictureLine(2, spread, true));
    }
  });

  test("a display that isn't connected, or own settings of the other theme, don't stop Span", async () => {
    const { spreadLine } = await import('../src/displays/view');
    expect(spreadLine(spanned([A, B, C], { C: own(copy()) }), 'light')).toStrictEqual(
      pictureLine(2, 'different', true),
    );
    expect(spreadLine(spanned([A, B], { B: own(null, copy()) }), 'light')).toStrictEqual(
      pictureLine(2, 'different', true),
    );
  });

  test('a connected display with its own settings stops Span', async () => {
    const { spreadLine } = await import('../src/displays/view');
    expect(spreadLine(spanned([A, B, D], { D: own(copy()) }), 'light')).toStrictEqual(
      pictureLine(2, 'different', false),
    );
  });

  test('another fit or a color slideshow keeps the line enabled; a single picture has none', async () => {
    const { spreadLine } = await import('../src/displays/view');
    const fit = spanned([A, B]);
    fit.config.light.background.pictureSlideshow.fit = 'fit';
    expect(spreadLine(fit, 'light')).toStrictEqual(pictureLine(2, 'different', false));

    const colors = spanned([A, B]);
    colors.config.light.background.source = 'color';
    expect(spreadLine(colors, 'light')).toStrictEqual({
      count: 2,
      kind: 'color',
      spread: colors.config.light.spread.colorSlideshow,
      text: 'The 2 displays that use the settings above show',
      choices: [
        { value: 'same', label: 'The same color' },
        { value: 'different', label: 'Different colors' },
      ],
      reason: null,
    });

    const single = spanned([A, B]);
    single.config.light.background.mode = 'single';
    expect(spreadLine(single, 'light')).toBeNull();
  });

  test("the real engine's Span on both displays grays the Light line only", async () => {
    const { spreadLine } = await import('../src/displays/view');
    const { default: json } = await import('../src/contract/fixtures/displays-span-spread.json');
    const fixture = json as Snapshot;
    expect(spreadLine(fixture, 'light')).toStrictEqual(pictureLine(2, 'different', true));
    const dark = spreadLine(fixture, 'dark');
    expect(dark?.kind).toBe('color');
    expect(dark?.reason).toBeNull();
    expect(dark?.choices.map((choice) => choice.disabled)).toStrictEqual([undefined, undefined]);
  });
});
