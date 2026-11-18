import { createSignal, For, onCleanup, Show } from 'solid-js';
import type { Backend } from './backend';
import type { Snapshot } from './contract/generated/Snapshot';
import { ScheduleCard } from './schedule/ScheduleCard';
import { ThemeCard } from './theme/ThemeCard';
import {
  keep,
  keepPreview,
  type Latest,
  NO_PREVIEWS,
  NO_THUMBNAILS,
  type Previews,
} from './theme/thumbnails';

/**
 * The settings window's root: the status line and problems of the current snapshot, and the Light and Dark
 * cards. The fake backend cannot fail; failures and reply ordering of the real bridge come with it
 * (ROADMAP.md phase 4).
 */
export function App(props: { backend: Backend }) {
  // Read once: a prop given as a call (main.tsx) is a getter that would build a new backend on every read.
  const backend = props.backend;
  const [snapshot, setSnapshot] = createSignal<Snapshot>();
  onCleanup(backend.onSnapshot(setSnapshot));
  const [thumbnails, setThumbnails] = createSignal<Latest>(NO_THUMBNAILS);
  onCleanup(backend.onThumbnails((payload) => setThumbnails((latest) => keep(latest, payload))));
  const [previews, setPreviews] = createSignal<Previews>(NO_PREVIEWS);
  onCleanup(backend.onPreview((payload) => setPreviews((latest) => keepPreview(latest, payload))));
  void backend.send({ type: 'getSnapshot' }).then(setSnapshot);
  // Every reply carries the full snapshot after the command (DESIGN.md §4.3).
  const send: Backend['send'] = (command) =>
    backend.send(command).then((next) => {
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
              <ThemeCard
                theme="light"
                snapshot={value()}
                send={send}
                thumbnails={thumbnails().light}
                preview={previews().light}
              />
              <ThemeCard
                theme="dark"
                snapshot={value()}
                send={send}
                thumbnails={thumbnails().dark}
                preview={previews().dark}
              />
            </div>
          </div>
        </main>
      )}
    </Show>
  );
}
