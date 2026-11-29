import { For, Show } from 'solid-js';
import type { Backend } from '../backend';
import type { ProblemView } from '../contract/generated/ProblemView';
import type { Snapshot } from '../contract/generated/Snapshot';
import type { Theme } from '../contract/generated/Theme';
import { Segmented } from '../controls/Segmented';
import type { Caches } from '../theme/cache';
import type { NoticeBar } from '../window/notices';
import { spreadCommand } from './commands';
import { DisplayRow } from './DisplayRow';
import { spreadLine } from './view';

/**
 * A theme's Displays list (DESIGN.md §9.5), at the end of its column: the spread line of the displays that use the
 * column's settings (grayed out while Span works), then one row per listed display in number order.
 */
export function DisplaysList(props: {
  theme: Theme;
  snapshot: Snapshot;
  send: Backend['send'];
  caches: Caches;
  bar: NoticeBar;
  problems: Readonly<Record<string, ProblemView[]>>;
  open: ReadonlySet<string>;
  setOpen: (key: string, open: boolean) => void;
}) {
  // Rows are keyed by display key, so a row (and its editor) stays while snapshots arrive.
  const keys = () => props.snapshot.displays.map((display) => display.key);
  return (
    <div class="dsec">
      <div class="dsec-head">
        <span class="b">Displays</span>
        <span class="muted small">Each display uses the settings above unless you customize it.</span>
      </div>
      <Show when={spreadLine(props.snapshot, props.theme)}>
        {(line) => (
          <div class="ds-spread" classList={{ off: line().reason !== null }}>
            <span class="muted">{line().text}</span>
            <Segmented
              label={line().text}
              options={line().choices}
              value={line().spread}
              onChange={(spread) =>
                void props.send(spreadCommand(props.theme, line().kind, spread)).catch(() => {})
              }
            />
            <Show when={line().reason}>
              {(reason) => <span class="muted small ds-spread-why">{reason()}</span>}
            </Show>
          </div>
        )}
      </Show>
      <For each={keys()}>
        {(key) => (
          <DisplayRow
            theme={props.theme}
            displayKey={key}
            snapshot={props.snapshot}
            send={props.send}
            caches={props.caches}
            bar={props.bar}
            problems={props.problems[key] ?? []}
            open={props.open.has(key)}
            setOpen={(open) => props.setOpen(key, open)}
          />
        )}
      </For>
    </div>
  );
}
