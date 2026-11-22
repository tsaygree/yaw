import type { JSX } from 'solid-js';
import { createUniqueId, onCleanup, onMount } from 'solid-js';
import { Button } from './Button';
import { createDialogEnd, restoreFocus } from './modal';

/**
 * A modal dialog (DESIGN.md §9.6): a title, the body, and a foot with the accent action and a dismiss button (Cancel
 * or Close). Esc, the dismiss button and the dialog closing by itself all dismiss it, once. Focus starts on the first
 * control, or on the dismiss button with `focusDismiss`, and goes back where it was when the dialog is removed. The
 * caller removes the dialog synchronously on completion or dismissal. The action itself may keep it open.
 */
export function Dialog(props: {
  title: string;
  children: JSX.Element;
  action: string;
  onAction: () => void;
  dismiss: string;
  onDismiss: () => void;
  focusDismiss?: boolean;
}) {
  const id = createUniqueId();
  const previous = document.activeElement;
  let dialog: HTMLDialogElement | undefined;
  const end = createDialogEnd(() => {
    dialog?.close();
    props.onDismiss();
  });
  onMount(() => {
    dialog?.showModal();
    if (props.focusDismiss === true)
      dialog?.querySelector<HTMLButtonElement>('.dlg-foot button:last-child')?.focus();
  });
  onCleanup(() => {
    end.end();
    dialog?.close();
    restoreFocus(previous);
  });
  return (
    <dialog
      ref={dialog}
      class="dialog"
      aria-labelledby={id}
      onClose={() => end.dismiss()}
      onCancel={(event) => {
        event.preventDefault();
        end.dismiss();
      }}
    >
      <div class="dlg-body">
        <h2 class="dlg-title" id={id}>
          {props.title}
        </h2>
        {props.children}
      </div>
      <div class="dlg-foot">
        <Button accent onClick={() => props.onAction()}>
          {props.action}
        </Button>
        <Button onClick={() => end.dismiss()}>{props.dismiss}</Button>
      </div>
    </dialog>
  );
}
