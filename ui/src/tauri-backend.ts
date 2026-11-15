import type { Backend } from './backend';
import type { Command } from './contract/generated/Command';
import type { Snapshot } from './contract/generated/Snapshot';

/** The two Tauri calls the backend uses, passed in so tests need no Tauri (DESIGN.md §4.3). */
export interface TauriApi {
  invoke: (command: 'send', args: { command: Command }) => Promise<Snapshot>;
  listen: (event: 'snapshot', handler: (event: { payload: Snapshot }) => void) => Promise<() => void>;
}

/**
 * The backend of the real window: `send` is YAW's one Tauri command and resolves the snapshot after the
 * command; snapshots arrive as the `snapshot` event.
 */
export function createTauriBackend(api: TauriApi): Backend {
  return {
    send: (command) => api.invoke('send', { command }),
    onSnapshot(listener) {
      let done = false;
      let unlisten: (() => void) | undefined;
      api
        .listen('snapshot', (event) => {
          if (!done) listener(event.payload);
        })
        .then(
          (stop) => {
            if (done) stop();
            else unlisten = stop;
          },
          // A refused listen leaves nothing to unlisten; the window keeps its last snapshot.
          () => {},
        );
      return () => {
        if (done) return;
        done = true;
        unlisten?.();
        unlisten = undefined;
      };
    },
  };
}
