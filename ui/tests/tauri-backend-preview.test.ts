// The Tauri backend's preview subscription (DESIGN.md §4.3): `onPreview` listens to the `preview` event,
// forwards its payloads, and its unsubscribe function unlistens exactly once, whether `listen` has resolved
// yet or not; a refused `listen` is contained. It goes through the registration barrier, so `send` invokes
// only after a preview `listen` requested before it has settled.
//
// The module is loaded inside each test, and the payloads are built here, so this file runs before the new
// method and the generated type exist.
import { expect, test, vi } from 'vitest';
import normalJson from '../src/contract/fixtures/normal.json';
import type { PreviewImage } from '../src/contract/generated/PreviewImage';
import type { Snapshot } from '../src/contract/generated/Snapshot';
import type { TauriApi } from '../src/tauri-backend';

const snapshot = (): Snapshot => structuredClone(normalJson) as Snapshot;

const preview = (): PreviewImage => ({
  theme: 'light',
  path: 'C:/Synthetic/Day/a.jpg',
  image: 'data:image/png;base64,AQID',
});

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

interface Registration {
  event: string;
  handler: (event: { payload: unknown }) => void;
  listened: Deferred<() => void>;
}

/**
 * Fake Tauri calls: each `listen` returns its own promise the test settles and keeps its handler; each
 * `invoke` returns its own promise the test settles.
 */
function fakeApi() {
  const registrations: Registration[] = [];
  const replies: Deferred<Snapshot>[] = [];
  const api = {
    invoke: vi.fn<TauriApi['invoke']>(() => {
      const reply = deferred<Snapshot>();
      replies.push(reply);
      return reply.promise;
    }),
    listen: vi.fn<TauriApi['listen']>((event, handler) => {
      const listened = deferred<() => void>();
      registrations.push({ event, handler: handler as Registration['handler'], listened });
      return listened.promise;
    }),
  };
  const registration = (index: number): Registration => {
    const found = registrations[index];
    if (!found) throw new Error(`no registration ${index}`);
    return found;
  };
  const reply = (index: number): Deferred<Snapshot> => {
    const found = replies[index];
    if (!found) throw new Error(`no invoke ${index}`);
    return found;
  };
  return { api, registration, reply };
}

// Rejections nobody handles during `run`, seen through the Node process the tests run in.
interface RejectionEvents {
  on(event: 'unhandledRejection', listener: (reason: unknown) => void): unknown;
  off(event: 'unhandledRejection', listener: (reason: unknown) => void): unknown;
}

const unhandledDuring = async (run: () => Promise<void>): Promise<unknown[]> => {
  const events = (globalThis as unknown as { process: RejectionEvents }).process;
  const seen: unknown[] = [];
  const listener = (reason: unknown) => {
    seen.push(reason);
  };
  events.on('unhandledRejection', listener);
  try {
    await run();
    // Node reports unhandled rejections after the microtask queue drains.
    await new Promise<void>((resolve) => setTimeout(resolve, 0));
  } finally {
    events.off('unhandledRejection', listener);
  }
  return seen;
};

test('onPreview_forwards_and_unsubscribes_once_after_registration', async () => {
  const { createTauriBackend } = await import('../src/tauri-backend');
  const { api, registration } = fakeApi();
  const backend = createTauriBackend(api);
  const listener = vi.fn<(payload: PreviewImage) => void>();
  const unlisten = vi.fn<() => void>();

  const unsubscribe = backend.onPreview(listener);
  expect(api.listen).toHaveBeenCalledTimes(1);
  expect(api.listen).toHaveBeenCalledWith('preview', expect.any(Function));
  registration(0).listened.resolve(unlisten);
  await flush();

  const payload = preview();
  registration(0).handler({ payload });
  expect(listener).toHaveBeenCalledTimes(1);
  expect(listener).toHaveBeenCalledWith(payload);

  unsubscribe();
  expect(unlisten).toHaveBeenCalledTimes(1);
  registration(0).handler({ payload: preview() });
  expect(listener).toHaveBeenCalledTimes(1);
  unsubscribe();
  await flush();
  expect(unlisten).toHaveBeenCalledTimes(1);
});

test('onPreview_unsubscribes_once_when_cancelled_before_registration', async () => {
  const { createTauriBackend } = await import('../src/tauri-backend');
  const { api, registration } = fakeApi();
  const backend = createTauriBackend(api);
  const listener = vi.fn<(payload: PreviewImage) => void>();
  const unlisten = vi.fn<() => void>();

  const unsubscribe = backend.onPreview(listener);
  unsubscribe();
  expect(unlisten).not.toHaveBeenCalled();

  registration(0).listened.resolve(unlisten);
  await flush();
  expect(unlisten).toHaveBeenCalledTimes(1);
  registration(0).handler({ payload: preview() });
  expect(listener).not.toHaveBeenCalled();
  unsubscribe();
  await flush();
  expect(unlisten).toHaveBeenCalledTimes(1);
});

test('onPreview_refused_registration_is_contained', async () => {
  const { createTauriBackend } = await import('../src/tauri-backend');
  const { api, registration, reply } = fakeApi();
  const backend = createTauriBackend(api);
  const listener = vi.fn<(payload: PreviewImage) => void>();

  const unhandled = await unhandledDuring(async () => {
    const unsubscribe = backend.onPreview(listener);
    registration(0).listened.reject(new Error('listen refused'));
    await flush();
    expect(() => unsubscribe()).not.toThrow();
    await flush();
  });
  expect(unhandled).toStrictEqual([]);
  expect(listener).not.toHaveBeenCalled();

  // A later send still invokes.
  const sent = backend.send({ type: 'getSnapshot' });
  await flush();
  expect(api.invoke).toHaveBeenCalledTimes(1);
  const value = snapshot();
  reply(0).resolve(value);
  await expect(sent).resolves.toEqual(value);
});

test('send_waits_for_a_pending_preview_registration', async () => {
  const { createTauriBackend } = await import('../src/tauri-backend');
  const { api, registration, reply } = fakeApi();
  const backend = createTauriBackend(api);

  backend.onPreview(() => {});
  const sent = backend.send({ type: 'getSnapshot' });
  await flush();
  expect(api.invoke).not.toHaveBeenCalled();

  registration(0).listened.resolve(() => {});
  await flush();
  expect(api.invoke).toHaveBeenCalledTimes(1);
  expect(api.invoke).toHaveBeenCalledWith('send', { command: { type: 'getSnapshot' } });
  const value = snapshot();
  reply(0).resolve(value);
  await expect(sent).resolves.toEqual(value);
});
