import type { Backend } from '../backend';
import type { Snapshot } from '../contract/generated/Snapshot';
import { Dialog } from '../controls/Dialog';
import { ABOUT, aboutVersion, createCopyDetails } from './footer';

/**
 * The version and Copy details (DESIGN.md §9.1, F11). Focus starts on Close, and Esc closes. Copy details shows no
 * success text: its reply doesn't say whether the clipboard took the text.
 */
export function AboutDialog(props: { snapshot: Snapshot; send: Backend['send']; onClose: () => void }) {
  // The button stays enabled while the request runs: disabling it would drop keyboard focus to the page.
  const copy = createCopyDetails((command) => props.send(command));
  return (
    <Dialog
      title={ABOUT.title}
      action={ABOUT.copy}
      onAction={() => void copy()}
      dismiss={ABOUT.close}
      onDismiss={props.onClose}
      focusDismiss
    >
      <p>{ABOUT.name}</p>
      <p class="muted">{aboutVersion(props.snapshot)}</p>
      <p class="note">{ABOUT.note}</p>
    </Dialog>
  );
}
