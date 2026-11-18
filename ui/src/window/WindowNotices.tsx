import { Index, Show } from 'solid-js';
import type { Backend } from '../backend';
import type { ProblemView } from '../contract/generated/ProblemView';
import { Button } from '../controls/Button';
import { CloseIcon, InfoIcon, WarningIcon } from './icons';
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
          <div class="infobar window-problem" data-problem-at="window">
            <WarningIcon />
            <span class="grow">{problem().text}</span>
            <Show when={problem().action}>
              {(action) => (
                <Button small onClick={() => void props.send(actionCommand(action())).catch(() => {})}>
                  {action().label}
                </Button>
              )}
            </Show>
          </div>
        )}
      </Index>
      <Show when={props.notice}>
        {(notice) => (
          <div
            class="infobar notice"
            role="status"
            onPointerEnter={() => props.bar.hold('pointer')}
            onPointerLeave={() => props.bar.release('pointer')}
            onFocusIn={() => props.bar.hold('focus')}
            onFocusOut={(event) => {
              if (!event.currentTarget.contains(event.relatedTarget as Node | null))
                props.bar.release('focus');
            }}
          >
            <InfoIcon />
            <span class="grow">{notice().text}</span>
            <Show when={notice().undo}>
              <Button small onClick={() => props.bar.undo()}>
                Undo
              </Button>
            </Show>
            <button
              type="button"
              class="bar-close"
              aria-label="Close"
              title="Close"
              onClick={() => props.bar.close()}
            >
              <CloseIcon />
            </button>
          </div>
        )}
      </Show>
    </>
  );
}
