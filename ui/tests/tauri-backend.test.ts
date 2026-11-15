// The Tauri backend (DESIGN.md §4.3): `send` is the one Tauri command and resolves the snapshot after the
// command; `onSnapshot` listens to the `snapshot` event and its unsubscribe function unlistens exactly once,
// whether `listen` has resolved yet or not. A refused `listen` is ignored. The two Tauri calls are passed
// in, so the tests need no Tauri.
//
// The module is loaded inside each test, so this file still runs before it exists.
import { expect, test, vi } from 'vitest';
import normalJson from '../src/contract/fixtures/normal.json';
import type { Snapshot } from '../src/contract/generated/Snapshot';
import type { TauriApi } from '../src/tauri-backend';

const snapshot = (): Snapshot => structuredClone(normalJson) as Snapshot;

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

type Handler = (event: { payload: Snapshot }) => void;

/** Fake Tauri calls: `listen` returns the test's promise and keeps the handler it was given. */
function fakeApi(listened: Promise<() => void>) {
  let handler: Handler | undefined;
  const api = {
    invoke: vi.fn<TauriApi['invoke']>(),
    listen: vi.fn<TauriApi['listen']>((_event, given) => {
      handler = given;
      return listened;
    }),
  };
  const deliver = (payload: Snapshot) => handler?.({ payload });
  return { api, deliver };
}

test('send invokes the one command with the command and resolves its snapshot', async () => {
  const { createTauriBackend } = await import('../src/tauri-backend');
  const { api } = fakeApi(deferred<() => void>().promise);
  const reply = snapshot();
  api.invoke.mockResolvedValue(reply);
  const backend = createTauriBackend(api);

  await expect(backend.send({ type: 'getSnapshot' })).resolves.toBe(reply);
  expect(api.invoke).toHaveBeenCalledTimes(1);
  expect(api.invoke).toHaveBeenCalledWith('send', { command: { type: 'getSnapshot' } });
});

test('send passes a rejection through', async () => {
  const { createTauriBackend } = await import('../src/tauri-backend');
  const { api } = fakeApi(deferred<() => void>().promise);
  api.invoke.mockRejectedValue('unavailable');
  const backend = createTauriBackend(api);

  await expect(backend.send({ type: 'getSnapshot' })).rejects.toBe('unavailable');
});

test('onSnapshot listens to the snapshot event and forwards payloads', async () => {
  const { createTauriBackend } = await import('../src/tauri-backend');
  const { api, deliver } = fakeApi(deferred<() => void>().promise);
  const backend = createTauriBackend(api);
  const listener = vi.fn<(snapshot: Snapshot) => void>();

  backend.onSnapshot(listener);
  expect(api.listen).toHaveBeenCalledTimes(1);
  expect(api.listen).toHaveBeenCalledWith('snapshot', expect.any(Function));

  const payload = snapshot();
  deliver(payload);
  expect(listener).toHaveBeenCalledTimes(1);
  expect(listener).toHaveBeenCalledWith(payload);
});

test('unsubscribing after listen resolved unlistens once and stops forwarding', async () => {
  const { createTauriBackend } = await import('../src/tauri-backend');
  const listened = deferred<() => void>();
  const { api, deliver } = fakeApi(listened.promise);
  const backend = createTauriBackend(api);
  const listener = vi.fn<(snapshot: Snapshot) => void>();
  const unlisten = vi.fn<() => void>();

  const unsubscribe = backend.onSnapshot(listener);
  listened.resolve(unlisten);
  await flush();

  unsubscribe();
  expect(unlisten).toHaveBeenCalledTimes(1);
  deliver(snapshot());
  expect(listener).not.toHaveBeenCalled();
  unsubscribe();
  await flush();
  expect(unlisten).toHaveBeenCalledTimes(1);
});

test('unsubscribing before listen resolves unlistens as soon as it does', async () => {
  const { createTauriBackend } = await import('../src/tauri-backend');
  const listened = deferred<() => void>();
  const { api, deliver } = fakeApi(listened.promise);
  const backend = createTauriBackend(api);
  const listener = vi.fn<(snapshot: Snapshot) => void>();
  const unlisten = vi.fn<() => void>();

  const unsubscribe = backend.onSnapshot(listener);
  unsubscribe();
  expect(unlisten).not.toHaveBeenCalled();

  listened.resolve(unlisten);
  await flush();
  expect(unlisten).toHaveBeenCalledTimes(1);
  deliver(snapshot());
  expect(listener).not.toHaveBeenCalled();
});

test('a refused listen is ignored', async () => {
  const { createTauriBackend } = await import('../src/tauri-backend');
  const listened = deferred<() => void>();
  const { api } = fakeApi(listened.promise);
  const backend = createTauriBackend(api);
  const listener = vi.fn<(snapshot: Snapshot) => void>();

  const unsubscribe = backend.onSnapshot(listener);
  listened.reject(new Error('listen refused'));
  await flush();

  expect(() => unsubscribe()).not.toThrow();
  await flush();
  expect(listener).not.toHaveBeenCalled();
});
