import { createSignal, For, onCleanup, Show } from 'solid-js';
import type { Backend } from './backend';
import type { Snapshot } from './contract/generated/Snapshot';

/**
 * The settings window's root: the status line and problems of the current snapshot. The fake backend
 * cannot fail; failures and reply ordering of the real bridge come with it (ROADMAP.md phase 4).
 */
export function App(props: { backend: Backend }) {
  const [snapshot, setSnapshot] = createSignal<Snapshot>();
  onCleanup(props.backend.onSnapshot(setSnapshot));
  void props.backend.send({ type: 'getSnapshot' }).then(setSnapshot);
  return (
    <Show when={snapshot()}>
      {(value) => (
        <main class="window">
          <section class="schedule">
            <p class="status">{value().status.text}</p>
            <Show when={value().problems.length > 0}>
              <ul class="problems">
                <For each={value().problems}>{(problem) => <li>{problem.text}</li>}</For>
              </ul>
            </Show>
          </section>
          <div class="themes">
            <section class="theme">
              <h2>Light</h2>
              <Show when={value().status.theme === 'light'}>
                <p>On now</p>
              </Show>
            </section>
            <section class="theme">
              <h2>Dark</h2>
              <Show when={value().status.theme === 'dark'}>
                <p>On now</p>
              </Show>
            </section>
          </div>
        </main>
      )}
    </Show>
  );
}
