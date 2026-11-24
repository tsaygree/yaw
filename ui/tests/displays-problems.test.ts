// Problems of a display's own settings (DESIGN.md §4.5, §9.5): a theme's problems split between the column (shared
// settings, and displays that aren't listed) and the rows of the listed displays, in order. The modules are pure
// (no Solid, no DOM); they are imported inside each test. Inputs are synthetic and frozen.
import { expect, test } from 'vitest';
import normalJson from '../src/contract/fixtures/normal.json';
import type { Current } from '../src/contract/generated/Current';
import type { DisplayView } from '../src/contract/generated/DisplayView';
import type { ProblemView } from '../src/contract/generated/ProblemView';
import type { Snapshot } from '../src/contract/generated/Snapshot';

const deepFreeze = <T>(value: T): T => {
  if (typeof value === 'object' && value !== null) {
    for (const inner of Object.values(value)) deepFreeze(inner);
    Object.freeze(value);
  }
  return value;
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

const problem = (text: string, display: string | null): ProblemView =>
  deepFreeze({
    kind: 'folderMissing',
    text,
    at: { kind: 'background', theme: 'light', display },
    action: null,
  });

test("a theme's problems split between the column and its rows", async () => {
  const { splitDisplayProblems } = await import('../src/displays/problems');
  const { place } = await import('../src/window/problems');
  const snapshot = structuredClone(normalJson) as Snapshot;
  snapshot.displays = [display('A', 1, true), display('B', 2, true), display('C', 3, false)];
  deepFreeze(snapshot);

  const p1 = problem('shared', null);
  const p2 = problem('listed B', 'B');
  const p3 = problem('unlisted Z', 'Z');
  const p4 = problem('listed C, not connected', 'C');
  const light = place([p1, p2, p3, p4]).light;
  expect(light).toStrictEqual([p1, p2, p3, p4]);
  const before = structuredClone(light);

  expect(splitDisplayProblems(light, snapshot)).toStrictEqual({
    column: [p1, p3],
    rows: { B: [p2], C: [p4] },
  });
  expect(light).toStrictEqual(before);
});
