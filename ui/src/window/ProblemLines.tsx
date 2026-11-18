import { Index, Show } from 'solid-js';
import type { Backend } from '../backend';
import type { ProblemView } from '../contract/generated/ProblemView';
import { Button } from '../controls/Button';
import { actionCommand, type ProblemAt } from './problems';

interface ProblemsProps {
  problems: readonly ProblemView[];
  at: ProblemAt;
  send: Backend['send'];
}

/**
 * The warning lines of one place, each with its action button. `Index` and the non-keyed `Show` keep the button,
 * and its focus, when a new snapshot arrives.
 */
export function ProblemLines(props: ProblemsProps) {
  return (
    <Show when={props.problems.length > 0}>
      <ul class="problems">
        <Index each={props.problems}>
          {(problem) => (
            <li class="warn" data-problem-at={props.at}>
              <span>{problem().text}</span>
              <Show when={problem().action}>
                {(action) => (
                  <Button small onClick={() => void props.send(actionCommand(action())).catch(() => {})}>
                    {action().label}
                  </Button>
                )}
              </Show>
            </li>
          )}
        </Index>
      </ul>
    </Show>
  );
}

/** The problem lines as a setting row, under the row they concern. */
export function ProblemRow(props: ProblemsProps) {
  return (
    <Show when={props.problems.length > 0}>
      <div class="row">
        <div class="lbl" />
        <ProblemLines problems={props.problems} at={props.at} send={props.send} />
      </div>
    </Show>
  );
}
