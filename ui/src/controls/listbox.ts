// The dropdown's keyboard model (DESIGN.md §9.6): what a key does, closed and open, and how the highlight moves
// over the options that can be chosen. Plain values only.

export type ListboxAction = 'open' | 'next' | 'previous' | 'first' | 'last' | 'choose' | 'close';
export type ListboxMove = 'next' | 'previous' | 'first' | 'last';

const CLOSED_OPEN = new Set(['ArrowDown', 'ArrowUp', 'Enter', ' ', 'F4']);

const OPEN_ACTIONS: ReadonlyMap<string, ListboxAction> = new Map([
  ['ArrowDown', 'next'],
  ['ArrowUp', 'previous'],
  ['Home', 'first'],
  ['End', 'last'],
  ['Enter', 'choose'],
  [' ', 'choose'],
  ['Escape', 'close'],
  ['Tab', 'close'],
]);

/** The action of `key` on a closed or open list; Alt+Down opens like Down, and Alt adds no action of its own. */
export function listboxAction(open: boolean, key: string, _altKey: boolean): ListboxAction | null {
  if (!open) return CLOSED_OPEN.has(key) ? 'open' : null;
  return OPEN_ACTIONS.get(key) ?? null;
}

const enabled = (disabled: readonly boolean[], index: number) => disabled[index] === false;

/** The highlight after a move: disabled options are skipped, there is no wrapping, and with nowhere to go it stays. */
export function moveHighlight(disabled: readonly boolean[], from: number, move: ListboxMove): number {
  const indexes = disabled.map((_, index) => index).filter((index) => enabled(disabled, index));
  let found: number | undefined;
  if (move === 'first') found = indexes[0];
  else if (move === 'last') found = indexes[indexes.length - 1];
  else if (move === 'next') found = indexes.find((index) => index > from);
  else found = indexes.filter((index) => index < from).pop();
  return found ?? from;
}

/** The highlight when the list opens: the selected option if it can be chosen, else the first one, else none. */
export function openHighlight(disabled: readonly boolean[], selected: number): number {
  if (enabled(disabled, selected)) return selected;
  return disabled.indexOf(false);
}
