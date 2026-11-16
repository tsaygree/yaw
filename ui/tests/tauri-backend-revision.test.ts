// The Tauri backend never hands the window an older snapshot than one it already handed out (DESIGN.md
// §4.3 Bridge): every snapshot carries the shell's revision, larger for every later hand-out. Replies and
// `snapshot` events reach the page by different paths, in any order; a newer one becomes the shown
// snapshot, an older event is dropped and an older reply resolves with the shown snapshot instead. The
// first snapshot is accepted whatever its revision; the same report reaches each registration once.
//
// The payloads differ in more than their revision. The module is loaded inside each test.
import { expect, test, vi } from 'vitest';
import normalJson from '../src/contract/fixtures/normal.json';
import type { Snapshot } from '../src/contract/generated/Snapshot';
import type { TauriApi } from '../src/tauri-backend';

/** The normal fixture at `time` with `revision`. */
const at = (revision: number, time: string): Snapshot =>
  ({ ...structuredClone(normalJson), revision, time }) as Snapshot;

/** Lets every pending promise callback run. */
const flush = () => new Promise<void>((resolve) => setTimeout(resolve, 0));

/** A promise the test settles. */
function deferred<T>() {
  let resolve: (value: T) => void = () => {};
  let reject: (reason: unknown) => void = () => {};
  const promise = new Promise<T>((onResolve, onReject) => {
    resolve = onResolve;
    reject = onReject;
  });
  return { promise, resolve, reject };
}

type Deferred<T> = ReturnType<typeof deferred<T>>;
type Handler = (event: { payload: unknown }) => void;

/** Fake Tauri calls: every `listen` resolves at once and keeps its handler; every `invoke` waits for the test. */
function fakeApi() {
  const handlers: Handler[] = [];
  const replies: Deferred<Snapshot>[] = [];
  const api = {
    invoke: vi.fn<TauriApi['invoke']>(() => {
      const reply = deferred<Snapshot>();
      replies.push(reply);
      return reply.promise;
    }),
    listen: vi.fn<TauriApi['listen']>((_event, handler) => {
      handlers.push(handler as Handler);
      return Promise.resolve(() => {});
    }),
  };
  const deliver = (index: number, payload: Snapshot) => {
    const handler = handlers[index];
    if (!handler) throw new Error(`no registration ${index}`);
    handler({ payload });
  };
  const reply = (index: number): Deferred<Snapshot> => {
    const found = replies[index];
    if (!found) throw new Error(`no invoke ${index}`);
    return found;
  };
  return { api, deliver, reply };
}

test('newer_reply_then_older_reply_keeps_the_newer_snapshot', async () => {
  const { createTauriBackend } = await import('../src/tauri-backend');
  const { api, reply } = fakeApi();
  const backend = createTauriBackend(api);

  // The first snapshot is accepted, even with revision 0.
  const initial = backend.send({ type: 'getSnapshot' });
  await flush();
  reply(0).resolve(at(0, '12:00'));
  await expect(initial).resolves.toEqual(at(0, '12:00'));

  const earlier = backend.send({ type: 'getSnapshot' });
  const later = backend.send({ type: 'getSnapshot' });
  await flush();
  expect(api.invoke).toHaveBeenCalledTimes(3);
  // The later read's reply arrives first, the earlier one late.
  reply(2).resolve(at(3, '12:02'));
  await expect(later).resolves.toEqual(at(3, '12:02'));
  reply(1).resolve(at(2, '12:01'));
  await expect(earlier).resolves.toEqual(at(3, '12:02'));
});

test('newer_event_then_older_reply_keeps_the_newer_snapshot', async () => {
  const { createTauriBackend } = await import('../src/tauri-backend');
  const { api, deliver, reply } = fakeApi();
  const backend = createTauriBackend(api);
  const listener = vi.fn<(snapshot: Snapshot) => void>();
  backend.onSnapshot(listener);
  await flush();

  const sent = backend.send({ type: 'resume' });
  await flush();
  expect(api.invoke).toHaveBeenCalledTimes(1);
  deliver(0, at(5, '12:05'));
  expect(listener).toHaveBeenCalledTimes(1);
  expect(listener).toHaveBeenLastCalledWith(at(5, '12:05'));
  reply(0).resolve(at(4, '12:04'));
  await expect(sent).resolves.toEqual(at(5, '12:05'));
});

test('later_read_blocks_an_earlier_report_and_read', async () => {
  const { createTauriBackend } = await import('../src/tauri-backend');
  const { api, deliver, reply } = fakeApi();
  const backend = createTauriBackend(api);
  const listener = vi.fn<(snapshot: Snapshot) => void>();
  backend.onSnapshot(listener);
  await flush();

  const earlier = backend.send({ type: 'getSnapshot' });
  const later = backend.send({ type: 'getSnapshot' });
  await flush();
  expect(api.invoke).toHaveBeenCalledTimes(2);

  // The later read (12:02) arrives first; then a report from 12:00 and the earlier read (12:01).
  reply(1).resolve(at(3, '12:02'));
  await expect(later).resolves.toEqual(at(3, '12:02'));
  deliver(0, at(1, '12:00'));
  reply(0).resolve(at(2, '12:01'));
  await expect(earlier).resolves.toEqual(at(3, '12:02'));
  expect(listener).not.toHaveBeenCalled();
});

test('events_do_not_regress_and_each_registration_gets_the_current_report_once', async () => {
  const { createTauriBackend } = await import('../src/tauri-backend');
  const { api, deliver } = fakeApi();
  const backend = createTauriBackend(api);
  const first = vi.fn<(snapshot: Snapshot) => void>();
  const second = vi.fn<(snapshot: Snapshot) => void>();
  const unsubscribe = backend.onSnapshot(first);
  backend.onSnapshot(second);
  await flush();

  // Tauri delivers each report to every registration.
  deliver(0, at(5, '12:05'));
  deliver(1, at(5, '12:05'));
  expect(first).toHaveBeenCalledTimes(1);
  expect(second).toHaveBeenCalledTimes(1);
  expect(first).toHaveBeenLastCalledWith(at(5, '12:05'));
  expect(second).toHaveBeenLastCalledWith(at(5, '12:05'));

  // An older report, and the same report again: neither is handed out.
  deliver(0, at(4, '12:04'));
  deliver(1, at(4, '12:04'));
  deliver(0, at(5, '12:05'));
  deliver(1, at(5, '12:05'));
  expect(first).toHaveBeenCalledTimes(1);
  expect(second).toHaveBeenCalledTimes(1);

  // A newer one is; an unsubscribed registration gets nothing.
  unsubscribe();
  deliver(0, at(6, '12:06'));
  deliver(1, at(6, '12:06'));
  expect(first).toHaveBeenCalledTimes(1);
  expect(second).toHaveBeenCalledTimes(2);
  expect(second).toHaveBeenLastCalledWith(at(6, '12:06'));
});
