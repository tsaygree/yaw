// Problems of a display's own settings (DESIGN.md §9.5). Pure: no Solid, no DOM.
import type { ProblemView } from '../contract/generated/ProblemView';
import type { Snapshot } from '../contract/generated/Snapshot';

/**
 * Splits a theme's problems (from `place()`): shared ones and those of displays that aren't listed stay in the
 * column; a listed display's go to its row. The order is kept.
 */
export function splitDisplayProblems(
  problems: readonly ProblemView[],
  snapshot: Snapshot,
): { column: ProblemView[]; rows: Record<string, ProblemView[]> } {
  const column: ProblemView[] = [];
  const rows: Record<string, ProblemView[]> = {};
  for (const problem of problems) {
    const key = problem.at.kind === 'background' ? problem.at.display : null;
    if (key !== null && snapshot.displays.some((display) => display.key === key)) {
      rows[key] = [...(rows[key] ?? []), problem];
    } else column.push(problem);
  }
  return { column, rows };
}
