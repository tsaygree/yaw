// The shared settings of a column while no connected display uses them (DESIGN.md §9.5 "Not used now"): the
// displays-all-own fixture, whose Light column is locked and is a picture slideshow, so it has every picture
// control, and how it unlocks when a display that uses the shared Light is connected. The rule (`notUsedNow`) is
// tested in displays-view.test.ts; the lock itself is DOM wiring, which Vitest doesn't render. The fixture and the
// module are imported inside the test.
import { describe, expect, test } from 'vitest';
import type { DisplaySettings } from '../src/contract/generated/DisplaySettings';
import type { DisplayView } from '../src/contract/generated/DisplayView';
import type { Snapshot } from '../src/contract/generated/Snapshot';

describe('shared settings not used now', () => {
  test('displays-all-own locks its Light column until a display that uses it connects', async () => {
    const { default: json } = await import('../src/contract/fixtures/displays-all-own.json');
    const { notUsedNow, showList } = await import('../src/displays/view');
    const snapshot = structuredClone(json) as Snapshot;

    expect(snapshot.displays.map((d) => d.connected)).toStrictEqual([true, true]);
    expect(showList(snapshot)).toBe(true);
    expect(notUsedNow(snapshot, 'light')).toBe(true);
    expect(notUsedNow(snapshot, 'dark')).toBe(false);
    expect(snapshot.config.light.background.source).toBe('picture');
    expect(snapshot.config.light.background.mode).toBe('slideshow');
    expect(snapshot.config.dark.background.source).toBe('color');
    expect(snapshot.config.dark.background.mode).toBe('slideshow');

    // A third display, not connected. A disconnected display is listed only while it has own settings, so C has
    // its own Dark only.
    const c: DisplayView = {
      key: 'C',
      number: 3,
      name: null,
      connected: false,
      size: null,
      light: { current: { kind: 'nothing' }, pictures: null },
      dark: { current: { kind: 'nothing' }, pictures: null },
    };
    const cOwnDark: DisplaySettings = {
      name: null,
      light: null,
      dark: { background: structuredClone(snapshot.config.dark.background) },
    };
    const away = structuredClone(snapshot);
    away.displays.push(c);
    away.config.displays.C = cOwnDark;
    expect(notUsedNow(away, 'light')).toBe(true);
    expect(notUsedNow(away, 'dark')).toBe(false);

    // The same display connected: the Light column is used, so its rows unlock by themselves.
    const back = structuredClone(away);
    back.displays[2] = { ...c, connected: true, size: { width: 1920, height: 1080 } };
    expect(notUsedNow(back, 'light')).toBe(false);
    expect(notUsedNow(back, 'dark')).toBe(false);
  });
});
