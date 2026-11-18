// Problems at their settings (DESIGN.md §9.1, §4.5): each problem shows at exactly one place by its `at` (the
// notice at the top of the window, the schedule, Start with Windows, or a theme's column), and inside a theme column
// a picture or folder problem shows at the Picture or Folder field while the column shows a picture background.
// The module is pure (no Solid, no DOM); it is imported inside each test. Inputs are synthetic and frozen.
import { describe, expect, test } from 'vitest';
import normalJson from '../src/contract/fixtures/normal.json';
import type { Background } from '../src/contract/generated/Background';
import type { Mode } from '../src/contract/generated/Mode';
import type { ProblemAction } from '../src/contract/generated/ProblemAction';
import type { ProblemKind } from '../src/contract/generated/ProblemKind';
import type { ProblemPlace } from '../src/contract/generated/ProblemPlace';
import type { ProblemView } from '../src/contract/generated/ProblemView';
import type { Snapshot } from '../src/contract/generated/Snapshot';
import type { Source } from '../src/contract/generated/Source';

const deepFreeze = <T>(value: T): T => {
  if (typeof value === 'object' && value !== null) {
    for (const inner of Object.values(value)) deepFreeze(inner);
    Object.freeze(value);
  }
  return value;
};

const view = (kind: ProblemKind, at: ProblemPlace, action: ProblemAction | null = null): ProblemView => ({
  kind,
  text: `${kind} text`,
  at,
  action,
});

const SCHEDULE: ProblemPlace = { kind: 'schedule' };
const START: ProblemPlace = { kind: 'startWithWindows' };
const WINDOW: ProblemPlace = { kind: 'window' };
const LIGHT: ProblemPlace = { kind: 'background', theme: 'light', display: null };
const DARK: ProblemPlace = { kind: 'background', theme: 'dark', display: null };
const LIGHT_DISPLAY: ProblemPlace = { kind: 'background', theme: 'light', display: 'DISPLAY-1' };

const KINDS: ProblemKind[] = [
  'themeNotApplied',
  'wallpaperNotApplied',
  'folderMissing',
  'folderUnreadable',
  'folderEmpty',
  'pictureMissing',
  'pictureNotApplied',
  'picturesSkipped',
  'hdrNeedsNewerWindows',
  'webpDecoderMissing',
  'webpDecoderFailsToStart',
  'spotlightWasOn',
  'ownPictureMissing',
  'startWithWindowsFailed',
  'invalidValue',
  'sameStartTimes',
  'darkBeforeLight',
  'configUnreadable',
  'configFromNewerYaw',
  'stateReset',
  'internalErrorRecovered',
  'filesNotAccessible',
];

const PATH_KINDS: ProblemKind[] = [
  'folderMissing',
  'folderUnreadable',
  'folderEmpty',
  'pictureMissing',
  'pictureNotApplied',
  'picturesSkipped',
  'hdrNeedsNewerWindows',
  'webpDecoderMissing',
  'webpDecoderFailsToStart',
];

const OTHER_KINDS: ProblemKind[] = KINDS.filter((kind) => !PATH_KINDS.includes(kind));

// The normal fixture's Light background with the shown source and mode.
const shown = (source: Source, mode: Mode): Background => ({
  ...structuredClone((normalJson as Snapshot).config.light.background),
  source,
  mode,
});

const SHOWN: [Source, Mode][] = [
  ['picture', 'single'],
  ['picture', 'slideshow'],
  ['color', 'single'],
  ['color', 'slideshow'],
  ['none', 'single'],
];

const KEYS = ['notices', 'schedule', 'startWithWindows', 'light', 'dark'] as const;
type Key = (typeof KEYS)[number];

// The five lists, all empty except `key`.
const only = (key: Key, entries: ProblemView[]) => {
  const placed: Record<Key, ProblemView[]> = {
    notices: [],
    schedule: [],
    startWithWindows: [],
    light: [],
    dark: [],
  };
  placed[key] = entries;
  return placed;
};

describe('problems at their places', () => {
  test('problemAt names the place of a problem', async () => {
    const { problemAt } = await import('../src/window/problems');
    expect(problemAt(view('themeNotApplied', SCHEDULE))).toBe('schedule');
    expect(problemAt(view('startWithWindowsFailed', START))).toBe('startWithWindows');
    expect(problemAt(view('configUnreadable', WINDOW))).toBe('window');
    expect(problemAt(view('folderMissing', LIGHT))).toBe('light');
    expect(problemAt(view('folderMissing', DARK))).toBe('dark');
    expect(problemAt(view('folderMissing', LIGHT_DISPLAY))).toBe('light');
  });

  test('place puts every kind in the list of its place', async () => {
    const { place } = await import('../src/window/problems');
    const places: [ProblemPlace, Key][] = [
      [SCHEDULE, 'schedule'],
      [START, 'startWithWindows'],
      [WINDOW, 'notices'],
      [LIGHT, 'light'],
      [DARK, 'dark'],
      [LIGHT_DISPLAY, 'light'],
    ];
    for (const [at, key] of places) {
      for (const kind of KINDS) {
        const v = view(kind, at);
        const placed = place(deepFreeze([v]));
        expect(placed, `${kind} at ${key}`).toStrictEqual(only(key, [v]));
        expect(placed[key][0], `${kind} at ${key}`).toBe(v);
      }
    }
  });

  test('place keeps the order of each list', async () => {
    const { place } = await import('../src/window/problems');
    const l1 = view('folderMissing', LIGHT);
    const s1 = view('themeNotApplied', SCHEDULE);
    const w1 = view('invalidValue', WINDOW);
    const l2 = view('spotlightWasOn', LIGHT_DISPLAY);
    const d1 = view('folderEmpty', DARK);
    const t1 = view('startWithWindowsFailed', START);
    const w2 = view('stateReset', WINDOW);
    const s2 = view('sameStartTimes', SCHEDULE);
    const input = deepFreeze([l1, s1, w1, l2, d1, t1, w2, s2]);
    expect(place(input)).toStrictEqual({
      notices: [w1, w2],
      schedule: [s1, s2],
      startWithWindows: [t1],
      light: [l1, l2],
      dark: [d1],
    });
    expect(place([])).toStrictEqual({ notices: [], schedule: [], startWithWindows: [], light: [], dark: [] });
    const first = place(input);
    const second = place(input);
    for (const key of KEYS) expect(second[key], key).not.toBe(first[key]);
  });

  test('path problems show at the picture field while the shown source is picture', async () => {
    const { themeFields } = await import('../src/window/problems');
    for (const kind of PATH_KINDS) {
      for (const [source, mode] of SHOWN) {
        const v = view(kind, LIGHT);
        const expected = source === 'picture' ? { background: [], path: [v] } : { background: [v], path: [] };
        expect(themeFields(deepFreeze([v]), shown(source, mode)), `${kind} ${source}/${mode}`).toStrictEqual(
          expected,
        );
      }
    }
  });

  test('other problems show under the background row', async () => {
    const { themeFields } = await import('../src/window/problems');
    for (const kind of OTHER_KINDS) {
      for (const [source, mode] of SHOWN) {
        const v = view(kind, LIGHT);
        expect(themeFields(deepFreeze([v]), shown(source, mode)), `${kind} ${source}/${mode}`).toStrictEqual({
          background: [v],
          path: [],
        });
      }
    }
  });

  test('the shown background decides and order is kept', async () => {
    const { themeFields } = await import('../src/window/problems');
    const a = view('spotlightWasOn', LIGHT);
    const b = view('folderMissing', LIGHT);
    const c = view('wallpaperNotApplied', LIGHT);
    const d = view('picturesSkipped', LIGHT);
    expect(themeFields([a, b, c, d], shown('picture', 'slideshow'))).toStrictEqual({
      background: [a, c],
      path: [b, d],
    });
    expect(themeFields([a, b, c, d], shown('color', 'slideshow'))).toStrictEqual({
      background: [a, b, c, d],
      path: [],
    });
  });

  test("actionCommand sends the action's command", async () => {
    const { actionCommand } = await import('../src/window/problems');
    const first = actionCommand({ kind: 'openBackgroundSettings', label: 'Open Settings' });
    expect(first).toStrictEqual({ type: 'openBackgroundSettings' });
    expect(actionCommand({ kind: 'openBackgroundSettings', label: 'x' })).toStrictEqual({
      type: 'openBackgroundSettings',
    });
    (first as Record<string, unknown>).extra = 1;
    expect(actionCommand({ kind: 'openBackgroundSettings', label: 'Open Settings' })).toStrictEqual({
      type: 'openBackgroundSettings',
    });
  });

  test("every fixture's problems show at their settings", async () => {
    const { actionCommand, place, problemAt, themeFields } = await import('../src/window/problems');
    const { FIXTURES } = await import('../src/browser/fixtures');
    for (const name of ['missing-folder', 'broken-config', 'problems']) {
      expect(FIXTURES.has(name), name).toBe(true);
    }
    const placeOf = (key: Key) => (key === 'notices' ? 'window' : key);
    for (const [name, snapshot] of FIXTURES) {
      const p = snapshot.problems;
      const placed = place(p);
      const all = KEYS.flatMap((key) => placed[key]).sort((x, y) => p.indexOf(x) - p.indexOf(y));
      expect(all, name).toStrictEqual(p);
      for (const key of KEYS) {
        for (const entry of placed[key]) expect(problemAt(entry), `${name} ${key}`).toBe(placeOf(key));
      }
      switch (name) {
        case 'normal':
        case 'paused':
        case 'manual-switch':
          expect(placed, name).toStrictEqual(only('notices', []));
          break;
        case 'missing-folder':
          expect(p[0]?.kind, name).toBe('folderMissing');
          expect(placed, name).toStrictEqual(only('light', [p[0] as ProblemView]));
          expect(themeFields(placed.light, snapshot.config.light.background), name).toStrictEqual({
            background: [],
            path: [p[0]],
          });
          break;
        case 'broken-config':
          expect(p[0]?.kind, name).toBe('configUnreadable');
          expect(placed, name).toStrictEqual(only('notices', [p[0] as ProblemView]));
          break;
        case 'problems': {
          expect(
            p.map((problem) => problem.kind),
            name,
          ).toStrictEqual(['invalidValue', 'startWithWindowsFailed', 'spotlightWasOn', 'themeNotApplied']);
          expect(placed, name).toStrictEqual({
            notices: [p[0]],
            startWithWindows: [p[1]],
            light: [p[2]],
            schedule: [p[3]],
            dark: [],
          });
          expect(themeFields(placed.light, snapshot.config.light.background), name).toStrictEqual({
            background: [p[2]],
            path: [],
          });
          const action = p[2]?.action ?? null;
          expect(action, name).toStrictEqual({ kind: 'openBackgroundSettings', label: 'Open Settings' });
          if (action !== null)
            expect(actionCommand(action), name).toStrictEqual({ type: 'openBackgroundSettings' });
          break;
        }
      }
    }
  });
});
