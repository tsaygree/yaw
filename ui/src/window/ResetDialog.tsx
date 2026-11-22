import { Dialog } from '../controls/Dialog';
import { RESET } from './footer';

/** Asks before Reset all (DESIGN.md §9.1, F10). Focus starts on Cancel, and Esc cancels. */
export function ResetDialog(props: { onCancel: () => void; onReset: () => void }) {
  return (
    <Dialog
      title={RESET.title}
      action={RESET.confirm}
      onAction={props.onReset}
      dismiss={RESET.cancel}
      onDismiss={props.onCancel}
      focusDismiss
    >
      <p class="note">{RESET.body}</p>
      <p class="note">{RESET.keeps}</p>
    </Dialog>
  );
}
