// The dialog shell's logic (DESIGN.md §9.6): the first dismissal is reported once, nothing after the dialog was
// removed, and focus goes back only to an element still in the page. The module is pure (no Solid, no DOM); it is
// imported inside each test.
import { describe, expect, test, vi } from 'vitest';

describe('dialog end', () => {
  test('the first dismissal is reported once', async () => {
    const { createDialogEnd } = await import('../src/controls/modal');
    const onDismiss = vi.fn();
    const end = createDialogEnd(onDismiss);
    end.dismiss();
    end.dismiss();
    expect(onDismiss).toHaveBeenCalledTimes(1);
  });

  test('nothing is reported after the dialog was removed', async () => {
    const { createDialogEnd } = await import('../src/controls/modal');
    const onDismiss = vi.fn();
    const end = createDialogEnd(onDismiss);
    end.end();
    end.dismiss();
    expect(onDismiss).not.toHaveBeenCalled();
  });
});

describe('focus after the dialog', () => {
  const element = (isConnected: boolean) => ({ isConnected, focus: vi.fn() });

  test('goes back to the element that had it', async () => {
    const { restoreFocus } = await import('../src/controls/modal');
    const previous = element(true);
    restoreFocus(previous as unknown as Element);
    expect(previous.focus).toHaveBeenCalledTimes(1);
  });

  test('stays where it is when that element left the page', async () => {
    const { restoreFocus } = await import('../src/controls/modal');
    const previous = element(false);
    restoreFocus(previous as unknown as Element);
    expect(previous.focus).not.toHaveBeenCalled();
  });

  test('stays where it is when nothing had it', async () => {
    const { restoreFocus } = await import('../src/controls/modal');
    expect(() => restoreFocus(null)).not.toThrow();
  });
});
