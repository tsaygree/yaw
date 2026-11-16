// The Tauri backend's thumbnails subscription and registration barrier (DESIGN.md §4.3): `onThumbnails`
// listens to the `thumbnails` event and its unsubscribe function unlistens exactly once, whether `listen`
// has resolved yet or not; a refused `listen` is contained. `send` invokes only after every `listen`
// requested before it has settled (resolved or refused), so the window's subscriptions are in place before
// its commands' replies and events can arrive; an early unsubscribe doesn't release it sooner, later
// registrations don't delay earlier sends, and sends keep their call order without waiting for earlier
// replies.
//
// The module is loaded inside each test, and the payloads are built here, so this file runs before the new
// methods and generated types exist.
import { expect, test, vi } from 'vitest';
import normalJson from '../src/contract/fixtures/normal.json';
import type { Snapshot } from '../src/contract/generated/Snapshot';
import type { Thumbnails } from '../src/contract/generated/Thumbnails';
import type { TauriApi } from '../src/tauri-backend';

const snapshot = (): Snapshot => structuredClone(normalJson) as Snapshot;

const thumbnails = (): Thumbnails => ({
  theme: 'light',
  folder: 'C:/Synthetic/Day',
  includeSubfolders: false,
  pictures: [
    { path: 'C:/Synthetic/Day/a.jpg', hdr: false, image: 'data:image/png;base64,AQID' },
    { path: 'C:/Synthetic/Day/c.jxr', hdr: true, image: null },
  ],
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

test('onThumbnails_forwards_and_unsubscribes_once_after_registration', async () => {
  const { createTauriBackend } = await import('../src/tauri-backend');
  const { api, registration } = fakeApi();
  const backend = createTauriBackend(api);
  const listener = vi.fn<(payload: Thumbnails) => void>();
  const unlisten = vi.fn<() => void>();

  const unsubscribe = backend.onThumbnails(listener);
  expect(api.listen).toHaveBeenCalledTimes(1);
  expect(api.listen).toHaveBeenCalledWith('thumbnails', expect.any(Function));
  registration(0).listened.resolve(unlisten);
  await flush();

  const payload = thumbnails();
  registration(0).handler({ payload });
  expect(listener).toHaveBeenCalledTimes(1);
  expect(listener).toHaveBeenCalledWith(payload);

  unsubscribe();
  expect(unlisten).toHaveBeenCalledTimes(1);
  registration(0).handler({ payload: thumbnails() });
  expect(listener).toHaveBeenCalledTimes(1);
  unsubscribe();
  await flush();
  expect(unlisten).toHaveBeenCalledTimes(1);
});

test('onThumbnails_unsubscribes_once_when_cancelled_before_registration', async () => {
  const { createTauriBackend } = await import('../src/tauri-backend');
  const { api, registration } = fakeApi();
  const backend = createTauriBackend(api);
  const listener = vi.fn<(payload: Thumbnails) => void>();
  const unlisten = vi.fn<() => void>();

  const unsubscribe = backend.onThumbnails(listener);
  unsubscribe();
  expect(unlisten).not.toHaveBeenCalled();

  registration(0).listened.resolve(unlisten);
  await flush();
  expect(unlisten).toHaveBeenCalledTimes(1);
  registration(0).handler({ payload: thumbnails() });
  expect(listener).not.toHaveBeenCalled();
  unsubscribe();
  await flush();
  expect(unlisten).toHaveBeenCalledTimes(1);
});

test('onThumbnails_contains_refused_registration', async () => {
  const { createTauriBackend } = await import('../src/tauri-backend');
  const { api, registration } = fakeApi();
  const backend = createTauriBackend(api);
  const listener = vi.fn<(payload: Thumbnails) => void>();

  const unsubscribe = backend.onThumbnails(listener);
  registration(0).listened.reject(new Error('listen refused'));
  await flush();

  expect(() => unsubscribe()).not.toThrow();
  await flush();
  expect(listener).not.toHaveBeenCalled();
});

test('send_waits_for_prior_snapshot_and_thumbnail_registrations', async () => {
  const { createTauriBackend } = await import('../src/tauri-backend');

  // A snapshot registration not yet in place holds the send back.
  {
    const { api, registration, reply } = fakeApi();
    const backend = createTauriBackend(api);
    backend.onSnapshot(() => {});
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
  }

  // Both kinds: the send waits until both have settled.
  {
    const { api, registration, reply } = fakeApi();
    const backend = createTauriBackend(api);
    backend.onSnapshot(() => {});
    backend.onThumbnails(() => {});
    expect(api.listen.mock.calls.map(([event]) => event)).toEqual(['snapshot', 'thumbnails']);
    const sent = backend.send({ type: 'getSnapshot' });
    await flush();
    expect(api.invoke).not.toHaveBeenCalled();

    registration(0).listened.resolve(() => {});
    await flush();
    expect(api.invoke).not.toHaveBeenCalled();

    registration(1).listened.resolve(() => {});
    await flush();
    expect(api.invoke).toHaveBeenCalledTimes(1);
    const value = snapshot();
    reply(0).resolve(value);
    await expect(sent).resolves.toEqual(value);
  }

  // No registration: the send invokes at once.
  {
    const { api, reply } = fakeApi();
    const backend = createTauriBackend(api);
    const sent = backend.send({ type: 'getSnapshot' });
    await flush();
    expect(api.invoke).toHaveBeenCalledTimes(1);
    const value = snapshot();
    reply(0).resolve(value);
    await expect(sent).resolves.toEqual(value);
  }
});

test('refused_or_early_unsubscribed_registration_releases_only_when_settled', async () => {
  const { createTauriBackend } = await import('../src/tauri-backend');

  for (const outcome of ['resolved', 'refused'] as const) {
    const { api, registration, reply } = fakeApi();
    const backend = createTauriBackend(api);
    const unlisten = vi.fn<() => void>();

    const unsubscribe = backend.onSnapshot(() => {});
    unsubscribe();
    const sent = backend.send({ type: 'getSnapshot' });
    await flush();
    expect(api.invoke, `${outcome}: not before the registration settles`).not.toHaveBeenCalled();

    if (outcome === 'resolved') registration(0).listened.resolve(unlisten);
    else registration(0).listened.reject(new Error('listen refused'));
    await flush();
    expect(api.invoke, `${outcome}: released`).toHaveBeenCalledTimes(1);
    expect(unlisten, `${outcome}: the early unsubscribe unlistens once`).toHaveBeenCalledTimes(
      outcome === 'resolved' ? 1 : 0,
    );

    const value = snapshot();
    reply(0).resolve(value);
    await expect(sent).resolves.toEqual(value);
    expect(unlisten).toHaveBeenCalledTimes(outcome === 'resolved' ? 1 : 0);
  }
});

test('send_invocation_order_does_not_wait_for_prior_replies', async () => {
  const { createTauriBackend } = await import('../src/tauri-backend');
  const { api, registration, reply } = fakeApi();
  const backend = createTauriBackend(api);

  backend.onSnapshot(() => {});
  const first = backend.send({ type: 'resume' });
  const second = backend.send({ type: 'backToSchedule' });
  await flush();
  expect(api.invoke).not.toHaveBeenCalled();
  // A registration requested after both sends must not delay them.
  backend.onThumbnails(() => {});
  await flush();
  expect(api.invoke).not.toHaveBeenCalled();

  registration(0).listened.resolve(() => {});
  await flush();
  // Both invoked, in call order, while the first reply is still pending.
  expect(api.invoke).toHaveBeenCalledTimes(2);
  expect(api.invoke.mock.calls.map(([, args]) => args.command.type)).toEqual(['resume', 'backToSchedule']);

  // A send after the later registration waits for it.
  const third = backend.send({ type: 'nextBackground' });
  await flush();
  expect(api.invoke).toHaveBeenCalledTimes(2);
  registration(1).listened.resolve(() => {});
  await flush();
  expect(api.invoke).toHaveBeenCalledTimes(3);
  expect(api.invoke.mock.calls.map(([, args]) => args.command.type)).toEqual([
    'resume',
    'backToSchedule',
    'nextBackground',
  ]);

  const value = { ...snapshot(), revision: 1 } as Snapshot;
  for (const index of [0, 1, 2]) reply(index).resolve(value);
  await expect(Promise.all([first, second, third])).resolves.toEqual([value, value, value]);
});
