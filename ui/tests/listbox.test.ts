// The dropdown's keyboard model (DESIGN.md §9.6): which key does what, closed and open, and how the highlight
// moves over disabled options. Plain values only; no DOM or component.
import { describe, expect, test } from 'vitest';

describe('listbox keys', () => {
  test('closed listbox key actions', async () => {
    const { listboxAction } = await import('../src/controls/listbox');
    for (const key of ['ArrowDown', 'ArrowUp', 'Enter', ' ', 'F4']) {
      expect(listboxAction(false, key, false), key).toBe('open');
    }
    expect(listboxAction(false, 'ArrowDown', true)).toBe('open');
    for (const key of ['Tab', 'Escape', 'Home', 'End', 'a']) {
      expect(listboxAction(false, key, false), key).toBeNull();
    }
    expect(listboxAction(false, 'Alt', true)).toBeNull();
  });

  test('open listbox key actions', async () => {
    const { listboxAction } = await import('../src/controls/listbox');
    const actions = [
      ['ArrowDown', 'next'],
      ['ArrowUp', 'previous'],
      ['Home', 'first'],
      ['End', 'last'],
      ['Enter', 'choose'],
      [' ', 'choose'],
      ['Escape', 'close'],
      ['Tab', 'close'],
    ] as const;
    for (const [key, action] of actions) {
      expect(listboxAction(true, key, false), key).toBe(action);
    }
    for (const key of ['F4', 'a']) {
      expect(listboxAction(true, key, false), key).toBeNull();
    }
    expect(listboxAction(true, 'Alt', true)).toBeNull();
    // Alt does not change the recognized arrow, choice and close keys.
    for (const [key, action] of actions.filter(([key]) => key !== 'Home' && key !== 'End')) {
      expect(listboxAction(true, key, true), `Alt+${key}`).toBe(action);
    }
  });
});

describe('listbox highlight', () => {
  test('highlight movement skips disabled without wrapping', async () => {
    const { moveHighlight } = await import('../src/controls/listbox');
    const disabled = [false, true, false, true, false];
    expect(moveHighlight(disabled, 2, 'next')).toBe(4);
    expect(moveHighlight(disabled, 2, 'previous')).toBe(0);
    expect(moveHighlight(disabled, 2, 'first')).toBe(0);
    expect(moveHighlight(disabled, 2, 'last')).toBe(4);
    expect(moveHighlight(disabled, 4, 'next')).toBe(4);
    expect(moveHighlight(disabled, 0, 'previous')).toBe(0);
    expect(moveHighlight(disabled, -1, 'next')).toBe(0);
    expect(moveHighlight(disabled, -1, 'previous')).toBe(-1);
  });

  test('highlight movement handles no enabled destinations', async () => {
    const { moveHighlight } = await import('../src/controls/listbox');
    const moves = ['next', 'previous', 'first', 'last'] as const;
    for (const move of moves) {
      for (const from of [-1, 0, 2]) {
        expect(moveHighlight([true, true, true], from, move), `all disabled ${move} from ${from}`).toBe(from);
      }
      expect(moveHighlight([], -1, move), `empty ${move}`).toBe(-1);
    }
    // Disabled options at both ends: the enabled interior is still found, and the ends stop the movement.
    const ends = [true, false, false, true];
    expect(moveHighlight(ends, -1, 'next')).toBe(1);
    expect(moveHighlight(ends, 0, 'first')).toBe(1);
    expect(moveHighlight(ends, 0, 'last')).toBe(2);
    expect(moveHighlight(ends, 1, 'previous')).toBe(1);
    expect(moveHighlight(ends, 2, 'next')).toBe(2);
  });

  test('opening highlights the selected or first enabled option', async () => {
    const { openHighlight } = await import('../src/controls/listbox');
    const disabled = [false, true, false];
    expect(openHighlight(disabled, 2)).toBe(2);
    expect(openHighlight(disabled, 1)).toBe(0);
    expect(openHighlight(disabled, -1)).toBe(0);
    expect(openHighlight(disabled, 3)).toBe(0);
    expect(openHighlight([true, true], 0)).toBe(-1);
    expect(openHighlight([], -1)).toBe(-1);
    expect(openHighlight([], 0)).toBe(-1);
  });
});
