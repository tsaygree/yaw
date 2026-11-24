import { createSignal, Show } from 'solid-js';
import type { Backend } from '../backend';
import type { ProblemView } from '../contract/generated/ProblemView';
import type { Snapshot } from '../contract/generated/Snapshot';
import { Toggle } from '../controls/Toggle';
import { identifyCommand } from '../displays/commands';
import { identifyVisible, resetExtra } from '../displays/view';
import { AboutDialog } from './AboutDialog';
import { confirmReset, FOOTER, startCommand } from './footer';
import type { NoticeBar } from './notices';
import { ProblemLines } from './ProblemLines';
import { ResetDialog } from './ResetDialog';

/**
 * The window's footer (DESIGN.md §9.1): Start with Windows with its problems, Identify displays (with two or more
 * listed displays), Reset all and About.
 */
export function WindowFooter(props: {
  snapshot: Snapshot;
  problems: readonly ProblemView[];
  send: Backend['send'];
  bar: NoticeBar;
}) {
  const [dialog, setDialog] = createSignal<'reset' | 'about' | null>(null);
  return (
    <div class="footer card">
      <div class="footer-start">
        <span class="inline">
          <Toggle
            checked={props.snapshot.config.startWithWindows}
            label={FOOTER.start}
            onChange={(on) => void props.send(startCommand(on)).catch(() => {})}
          />
          <span>{FOOTER.start}</span>
        </span>
        <ProblemLines problems={props.problems} at="startWithWindows" send={props.send} />
      </div>
      <span class="grow muted small">{FOOTER.saved}</span>
      <Show when={identifyVisible(props.snapshot)}>
        <button
          type="button"
          class="link"
          title="Show each display's number on its screen"
          onClick={() => void props.send(identifyCommand()).catch(() => {})}
        >
          Identify displays
        </button>
      </Show>
      <button type="button" class="link" onClick={() => setDialog('reset')}>
        {FOOTER.reset}
      </button>
      <button type="button" class="link" onClick={() => setDialog('about')}>
        {FOOTER.about}
      </button>
      <Show when={dialog() === 'reset'}>
        <ResetDialog
          extra={resetExtra(props.snapshot)}
          onCancel={() => setDialog(null)}
          onReset={() => {
            setDialog(null);
            void confirmReset(props.send, (text) => props.bar.show(text));
          }}
        />
      </Show>
      <Show when={dialog() === 'about'}>
        <AboutDialog snapshot={props.snapshot} send={props.send} onClose={() => setDialog(null)} />
      </Show>
    </div>
  );
}
