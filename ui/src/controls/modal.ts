// The logic of the dialog shell (DESIGN.md §9.6), apart from the DOM so the tests need none.

/**
 * How a dialog ends: the first dismissal (Cancel or Close, Esc, or the dialog closing by itself) is reported once;
 * later ones, and any after the dialog was removed, report nothing.
 */
export function createDialogEnd(onDismiss: () => void): { dismiss: () => void; end: () => void } {
  let ended = false;
  return {
    dismiss: () => {
      if (ended) return;
      ended = true;
      onDismiss();
    },
    end: () => {
      ended = true;
    },
  };
}

/** Focus goes back to the element that had it before the dialog opened, if that element is still in the page. */
export function restoreFocus(previous: Element | null): void {
  if (previous?.isConnected && 'focus' in previous && typeof previous.focus === 'function') previous.focus();
}
