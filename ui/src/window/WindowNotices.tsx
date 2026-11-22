import { Index, Show } from 'solid-js';
import type { Backend } from '../backend';
import type { ProblemView } from '../contract/generated/ProblemView';
import { Button } from '../controls/Button';
import { InfoBar } from '../controls/InfoBar';
import type { Notice, NoticeBar } from './notices';
import { actionCommand } from './problems';

/**
 * The top of the window (DESIGN.md §9.1): the window's own problems, which stay while the problem lasts, then the
 * notification bar.
 */
export function WindowNotices(props: {
  problems: readonly ProblemView[];
  notice: Notice | null;
  bar: NoticeBar;
  send: Backend['send'];
}) {
  return (
    <>
      <Index each={props.problems}>
        {(problem) => (
          <InfoBar kind="warning" text={problem().text} data-problem-at="window">
            <Show when={problem().action}>
              {(action) => (
                <Button small onClick={() => void props.send(actionCommand(action())).catch(() => {})}>
                  {action().label}
                </Button>
              )}
            </Show>
          </InfoBar>
        )}
      </Index>
      <Show when={props.notice}>
        {(notice) => (
          <InfoBar
            kind="info"
            text={notice().text}
            class="notice"
            role="status"
            onClose={() => props.bar.close()}
            onPointerEnter={() => props.bar.hold('pointer')}
            onPointerLeave={() => props.bar.release('pointer')}
            onFocusIn={() => props.bar.hold('focus')}
            onFocusOut={(event) => {
              if (!event.currentTarget.contains(event.relatedTarget as Node | null))
                props.bar.release('focus');
            }}
          >
            <Show when={notice().undo}>
              <Button small onClick={() => props.bar.undo()}>
                Undo
              </Button>
            </Show>
          </InfoBar>
        )}
      </Show>
    </>
  );
}
