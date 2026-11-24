import { Dialog } from '../controls/Dialog';
import { RESET } from './footer';

/**
 * Asks before Reset all (DESIGN.md §9.1, F10). Focus starts on Cancel, and Esc cancels. `extra` follows the body
 * while displays have their own settings.
 */
export function ResetDialog(props: { extra?: string; onCancel: () => void; onReset: () => void }) {
  return (
    <Dialog
      title={RESET.title}
      action={RESET.confirm}
      onAction={props.onReset}
      dismiss={RESET.cancel}
      onDismiss={props.onCancel}
      focusDismiss
    >
      <p class="note">
        {RESET.body}
        {props.extra ?? ''}
      </p>
      <p class="note">{RESET.keeps}</p>
    </Dialog>
  );
}
