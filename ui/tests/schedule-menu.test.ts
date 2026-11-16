// The pause flyout's choices and keys (DESIGN.md §9.1): the three pause choices in the mockup's order, arrow keys
// that open the menu at either end, and menu keys that move and wrap focus. Enter and Space are left to the
// buttons' native clicks. Pure: no Solid, no DOM.
import { describe, expect, test } from 'vitest';

const MOVES = ['next', 'previous', 'first', 'last'] as const;

describe('pause menu', () => {
  test('offers the pause choices in mockup order', async () => {
    const { PAUSE_CHOICES } = await import('../src/schedule/menu');
    expect(PAUSE_CHOICES).toStrictEqual([
      { kind: 'oneHour', label: 'For 1 hour' },
      { kind: 'nextSwitch', label: 'Until the next switch' },
      { kind: 'untilResumed', label: 'Until I resume' },
    ]);
  });

  test('opens the menu at either end with arrow keys', async () => {
    const { menuButtonKey } = await import('../src/schedule/menu');
    expect(menuButtonKey('ArrowDown')).toBe('first');
    expect(menuButtonKey('ArrowUp')).toBe('last');
    for (const key of ['Enter', ' ', 'Escape', 'Tab', 'a']) {
      expect(menuButtonKey(key), key).toBeNull();
    }
  });

  test('maps open menu keys without duplicating native clicks', async () => {
    const { menuKey } = await import('../src/schedule/menu');
    expect(menuKey('ArrowDown')).toBe('next');
    expect(menuKey('ArrowUp')).toBe('previous');
    expect(menuKey('Home')).toBe('first');
    expect(menuKey('End')).toBe('last');
    expect(menuKey('Escape')).toBe('close');
    expect(menuKey('Tab')).toBe('tab');
    for (const key of ['Enter', ' ', 'a']) {
      expect(menuKey(key), key).toBeNull();
    }
  });

  test('moves and wraps menu focus', async () => {
    const { moveIndex } = await import('../src/schedule/menu');
    expect(moveIndex(3, 2, 'next')).toBe(0);
    expect(moveIndex(3, 0, 'previous')).toBe(2);
    expect(moveIndex(3, 0, 'next')).toBe(1);
    expect(moveIndex(3, 2, 'previous')).toBe(1);
    expect(moveIndex(3, 1, 'first')).toBe(0);
    expect(moveIndex(3, 1, 'last')).toBe(2);
    for (const move of MOVES) {
      expect(moveIndex(1, 0, move), `count 1 ${move}`).toBe(0);
      expect(moveIndex(0, -1, move), `count 0 ${move}`).toBe(-1);
      expect(moveIndex(0, 0, move), `count 0 from 0 ${move}`).toBe(-1);
    }
  });
});
