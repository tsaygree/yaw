// Span and HDR with displays that have their own settings (DESIGN.md §5.3, §9.5): the column offers Span only while
// no connected display has its own settings for the theme, a display's own fit never offers it, a saved Span that
// shows as Fill gets a note, and a display's own HDR pictures get a note. The module is pure (no Solid, no DOM);
// it is imported inside each test. Snapshots are normal.json with synthetic displays and settings.
import { describe, expect, test } from 'vitest';
import normalJson from '../src/contract/fixtures/normal.json';
import type { Background } from '../src/contract/generated/Background';
import type { Current } from '../src/contract/generated/Current';
import type { DisplayView } from '../src/contract/generated/DisplayView';
import type { Snapshot } from '../src/contract/generated/Snapshot';

const HDR_NOTE =
  "HDR pictures (.jxr) stay HDR, so YAW can't draw this display's own fit or empty-space color into them. " +
  "They're shown with the fit and color Windows shares across displays. Other pictures use this display's settings.";
const COLUMN_SPAN = {
  value: 'span',
  label: 'Span',
  hint: 'Needs every connected display to use these settings',
  disabled: true,
};
const OWN_SPAN = {
  value: 'span',
  label: 'Span',
  hint: "A display with its own settings can't span",
  disabled: true,
};

const nothing: Current = { kind: 'nothing' };

const display = (key: string, number: number, connected: boolean): DisplayView => ({
  key,
  number,
  name: null,
  connected,
  size: connected ? { width: 1920, height: 1080 } : null,
  light: { current: nothing, pictures: null },
  dark: { current: nothing, pictures: null },
});

const lightBackground = (): Background => structuredClone((normalJson as Snapshot).config.light.background);

// A, B connected and C not; `owners` have their own Light settings.
const snapshotWith = (owners: string[]): Snapshot => {
  const snapshot = structuredClone(normalJson) as Snapshot;
  snapshot.displays = [display('A', 1, true), display('B', 2, true), display('C', 3, false)];
  snapshot.config.displays = Object.fromEntries(
    owners.map((key) => [key, { name: null, light: { background: lightBackground() }, dark: null }]),
  );
  return snapshot;
};

const background = (change: (background: Background) => void): Background => {
  const value = lightBackground();
  change(value);
  return value;
};

describe('span and HDR notes', () => {
  test('the column offers Span while no connected display has own settings', async () => {
    const { FIT_CHOICES, fitChoices } = await import('../src/theme/view');
    expect(fitChoices(snapshotWith([]), 'light', null)).toStrictEqual(FIT_CHOICES);
    expect(fitChoices(snapshotWith(['B']), 'light', null)).toStrictEqual(
      FIT_CHOICES.map((choice) => (choice.value === 'span' ? COLUMN_SPAN : choice)),
    );
    expect(fitChoices(snapshotWith(['C']), 'light', null)).toStrictEqual(FIT_CHOICES);
  });

  test("a display's own fit never offers Span", async () => {
    const { FIT_CHOICES, fitChoices } = await import('../src/theme/view');
    expect(fitChoices(snapshotWith(['B']), 'light', 'B')).toStrictEqual(
      FIT_CHOICES.map((choice) => (choice.value === 'span' ? OWN_SPAN : choice)),
    );
  });

  test('every fit choice shows its short name, so a closed Fit box keeps its width', async () => {
    const { FIT_CHOICES, fitChoices } = await import('../src/theme/view');
    const names = ['Fill', 'Fit', 'Stretch', 'Tile', 'Center', 'Span'];
    // (displays with own Light settings, the editor: null for the column, else the display's own)
    const cases: [string[], string | null][] = [
      [[], null],
      [['B'], null],
      [['C'], null],
      [['B'], 'B'],
      [['C'], 'C'],
    ];
    for (const [owners, key] of cases) {
      const choices = fitChoices(snapshotWith(owners), 'light', key);
      expect(
        choices.map((choice) => choice.label),
        `${owners.join()} ${key}`,
      ).toStrictEqual(names);
      expect(
        choices.filter((choice) => 'hint' in choice).map((choice) => choice.value),
        `${owners.join()} ${key}`,
      ).toStrictEqual(owners.includes('B') || key !== null ? ['span'] : []);
    }
    for (const choice of FIT_CHOICES) expect(Object.keys(choice)).not.toContain('hint');
  });

  test('a saved Span that shows as Fill gets a note', async () => {
    const { spanNote } = await import('../src/theme/view');
    expect(spanNote(snapshotWith(['B']), 'light', null, 'span')).toBe(
      'Span shows as Fill while a connected display has its own settings.',
    );
    expect(spanNote(snapshotWith([]), 'light', null, 'span')).toBeNull();
    expect(spanNote(snapshotWith(['B']), 'light', null, 'fill')).toBeNull();
    expect(spanNote(snapshotWith(['B']), 'light', 'B', 'span')).toBe(
      'Span shows as Fill on a display with its own settings.',
    );
    expect(spanNote(snapshotWith(['B']), 'light', 'B', 'fit')).toBeNull();
  });

  test('the HDR note shows for own HDR pictures', async () => {
    const { hdrNote } = await import('../src/theme/view');
    const single = (path: string) =>
      background((b) => {
        b.source = 'picture';
        b.mode = 'single';
        b.picture.path = path;
      });
    const slideshow = background((b) => {
      b.source = 'picture';
      b.mode = 'slideshow';
    });
    const color = background((b) => {
      b.source = 'color';
      b.mode = 'single';
    });
    expect(hdrNote(single('C:/Users/you/Pictures/HDR/x.JXR'), null)).toBe(HDR_NOTE);
    expect(hdrNote(single('C:/Users/you/Pictures/Day/a.jpg'), null)).toBeNull();
    expect(hdrNote(slideshow, { pictures: 3, hdr: 2 })).toBe(HDR_NOTE);
    expect(hdrNote(slideshow, { pictures: 3, hdr: 0 })).toBeNull();
    expect(hdrNote(slideshow, null)).toBeNull();
    expect(hdrNote(color, null)).toBeNull();
  });
});
