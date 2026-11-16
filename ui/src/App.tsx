import { createSignal, For, onCleanup, Show } from 'solid-js';
import type { Backend } from './backend';
import { ColorRows } from './colors/ColorRows';
import type { Snapshot } from './contract/generated/Snapshot';
import type { Theme } from './contract/generated/Theme';
import { Moon, Sun } from './controls/icons';
import { ScheduleCard } from './schedule/ScheduleCard';

/**
 * The settings window's root: the status line and problems of the current snapshot, and the Light and Dark
 * cards. The fake backend cannot fail; failures and reply ordering of the real bridge come with it
 * (ROADMAP.md phase 4).
 */
export function App(props: { backend: Backend }) {
  const [snapshot, setSnapshot] = createSignal<Snapshot>();
  onCleanup(props.backend.onSnapshot(setSnapshot));
  void props.backend.send({ type: 'getSnapshot' }).then(setSnapshot);
  // Every reply carries the full snapshot after the command (DESIGN.md §4.3).
  const send: Backend['send'] = (command) =>
    props.backend.send(command).then((next) => {
      setSnapshot(next);
      return next;
    });
  return (
    <Show when={snapshot()}>
      {(value) => (
        <main class="window">
          <div class="content">
            <ScheduleCard snapshot={value()} send={send}>
              <Show when={value().problems.length > 0}>
                <ul class="problems">
                  <For each={value().problems}>{(problem) => <li class="warn">{problem.text}</li>}</For>
                </ul>
              </Show>
            </ScheduleCard>
            <div class="cols">
              <ThemeCard theme="light" snapshot={value()} send={send} />
              <ThemeCard theme="dark" snapshot={value()} send={send} />
            </div>
          </div>
        </main>
      )}
    </Show>
  );
}

// One theme's card: active while the snapshot says its theme is on.
function ThemeCard(props: { theme: Theme; snapshot: Snapshot; send: Backend['send'] }) {
  const active = () => props.snapshot.status.theme === props.theme;
  return (
    <section class="card theme" classList={{ active: active() }}>
      <h2 class="th-name">
        {props.theme === 'light' ? <Sun size={20} /> : <Moon size={20} />}
        {props.theme === 'light' ? 'Light' : 'Dark'}
        <Show when={active()}>
          <span class="pill" classList={{ grey: props.snapshot.status.paused }}>
            {props.snapshot.status.paused ? 'On now, paused' : 'On now'}
          </span>
        </Show>
      </h2>
      <Show when={props.snapshot.config[props.theme].background.source === 'color'}>
        <div class="rows">
          <ColorRows theme={props.theme} snapshot={props.snapshot} send={props.send} />
        </div>
      </Show>
    </section>
  );
}
