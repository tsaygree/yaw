import type { Backend } from './backend';
import type { Command } from './contract/generated/Command';
import type { PreviewImage } from './contract/generated/PreviewImage';
import type { Snapshot } from './contract/generated/Snapshot';
import type { Thumbnails } from './contract/generated/Thumbnails';

/** The two Tauri calls the backend uses, passed in so tests need no Tauri (DESIGN.md §4.3). */
export interface TauriApi {
  invoke: (command: 'send', args: { command: Command }) => Promise<Snapshot>;
  listen: (
    event: 'snapshot' | 'thumbnails' | 'preview',
    handler: (event: { payload: unknown }) => void,
  ) => Promise<() => void>;
}

/**
 * The backend of the real window: `send` is YAW's one Tauri command; snapshots arrive as the `snapshot`
 * event, folder previews as the `thumbnails` event and current-picture images as the `preview` event. A
 * send waits until every earlier event registration has settled, keeps invocation order and never waits
 * for earlier replies. Snapshots are compared by the runner's `revision`, so an older event or reply never
 * replaces a newer snapshot (DESIGN.md §4.3).
 */
export function createTauriBackend(api: TauriApi): Backend {
  let registered = Promise.resolve();
  let submitted = Promise.resolve();
  let shown: Snapshot | undefined;
  const accept = (snapshot: Snapshot): Snapshot => {
    if (!shown || snapshot.revision > shown.revision) shown = snapshot;
    return shown;
  };
  function subscribe(
    start: (forward: (payload: unknown) => void) => Promise<() => void>,
    listener: (payload: unknown) => void,
  ) {
    let done = false;
    let unlisten: (() => void) | undefined;
    const registration = start((payload) => {
      if (!done) listener(payload);
    }).then(
      (stop) => {
        if (done) stop();
        else unlisten = stop;
      },
      () => {},
    );
    registered = Promise.all([registered, registration]).then(() => {});
    return () => {
      if (done) return;
      done = true;
      unlisten?.();
      unlisten = undefined;
    };
  }
  return {
    send(command) {
      const barrier = registered;
      const invocation = submitted
        .then(() => barrier)
        .then(() => ({ reply: api.invoke('send', { command }) }));
      submitted = invocation.then(
        () => {},
        () => {},
      );
      return invocation.then(({ reply }) => reply).then(accept);
    },
    onSnapshot(listener) {
      let delivered: number | undefined;
      return subscribe(
        (forward) => api.listen('snapshot', (event) => forward(event.payload)),
        (payload) => {
          const snapshot = payload as Snapshot;
          if (shown && snapshot.revision < shown.revision) return;
          const current = accept(snapshot);
          if (delivered === current.revision) return;
          delivered = current.revision;
          listener(current);
        },
      );
    },
    onThumbnails(listener) {
      return subscribe(
        (forward) => api.listen('thumbnails', (event) => forward(event.payload)),
        (payload) => listener(payload as Thumbnails),
      );
    },
    onPreview(listener) {
      return subscribe(
        (forward) => api.listen('preview', (event) => forward(event.payload)),
        (payload) => listener(payload as PreviewImage),
      );
    },
  };
}
