import { createSignal, onCleanup, Show } from 'solid-js';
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
import { createNoticeBar, type Notice } from './window/notices';
import { ProblemLines } from './window/ProblemLines';
import { place } from './window/problems';
import { WindowFooter } from './window/WindowFooter';
import { WindowNotices } from './window/WindowNotices';

/**
 * The settings window's root (DESIGN.md §9.1): the notices and the notification bar at the top, the schedule with
 * its problems, the Light and Dark columns with theirs, and the footer. The fake backend cannot fail; failures and
 * reply ordering of the real bridge come with it (ROADMAP.md phase 4).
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
  const [notice, setNotice] = createSignal<Notice | null>(null);
  const bar = createNoticeBar({ onChange: () => setNotice(bar.current()) });
  onCleanup(() => bar.dispose());
  return (
    <Show when={snapshot()}>
      {(value) => (
        <main class="window">
          <div class="content">
            <WindowNotices
              problems={place(value().problems).notices}
              notice={notice()}
              bar={bar}
              send={send}
            />
            <ScheduleCard snapshot={value()} send={send}>
              <ProblemLines at="schedule" problems={place(value().problems).schedule} send={send} />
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
            <WindowFooter
              snapshot={value()}
              problems={place(value().problems).startWithWindows}
              send={send}
              bar={bar}
            />
          </div>
        </main>
      )}
    </Show>
  );
}
