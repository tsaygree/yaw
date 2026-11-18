import { createUniqueId, onCleanup, onMount } from 'solid-js';
import type { Backend } from '../backend';
import type { Snapshot } from '../contract/generated/Snapshot';
import { Button } from '../controls/Button';
import { ABOUT, aboutVersion, createCopyDetails } from './footer';

/**
 * The version and Copy details (DESIGN.md §9.1, F11). Focus starts on Close, and Esc closes. Copy details shows no
 * success text: its reply doesn't say whether the clipboard took the text.
 */
export function AboutDialog(props: { snapshot: Snapshot; send: Backend['send']; onClose: () => void }) {
  const id = createUniqueId();
  const previous = document.activeElement;
  let dialog: HTMLDialogElement | undefined;
  // The button stays enabled while the request runs: disabling it would drop keyboard focus to the page.
  const copy = createCopyDetails((command) => props.send(command));
  onMount(() => {
    dialog?.showModal();
    dialog?.querySelector<HTMLButtonElement>('.dlg-foot button:last-child')?.focus();
  });
  onCleanup(() => {
    dialog?.close();
    if (previous instanceof HTMLElement && previous.isConnected) previous.focus();
  });
  return (
    <dialog
      ref={dialog}
      class="dialog"
      aria-labelledby={id}
      onCancel={(event) => {
        event.preventDefault();
        props.onClose();
      }}
    >
      <div class="dlg-body">
        <h2 class="dlg-title" id={id}>
          {ABOUT.title}
        </h2>
        <p>{ABOUT.name}</p>
        <p class="muted">{aboutVersion(props.snapshot)}</p>
        <p class="note">{ABOUT.note}</p>
      </div>
      <div class="dlg-foot">
        <Button accent onClick={() => void copy()}>
          {ABOUT.copy}
        </Button>
        <Button onClick={props.onClose}>{ABOUT.close}</Button>
      </div>
    </dialog>
  );
}
