import { createUniqueId, onCleanup, onMount } from 'solid-js';
import { Button } from '../controls/Button';
import { RESET } from './footer';

/** Asks before Reset all (DESIGN.md §9.1, F10). Focus starts on Cancel, and Esc cancels. */
export function ResetDialog(props: { onCancel: () => void; onReset: () => void }) {
  const id = createUniqueId();
  const previous = document.activeElement;
  let dialog: HTMLDialogElement | undefined;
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
        props.onCancel();
      }}
    >
      <div class="dlg-body">
        <h2 class="dlg-title" id={id}>
          {RESET.title}
        </h2>
        <p class="note">{RESET.body}</p>
        <p class="note">{RESET.keeps}</p>
      </div>
      <div class="dlg-foot">
        <Button accent onClick={props.onReset}>
          {RESET.confirm}
        </Button>
        <Button onClick={props.onCancel}>{RESET.cancel}</Button>
      </div>
    </dialog>
  );
}
