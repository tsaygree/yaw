// The colors controls' write queue (DESIGN.md §9.2): one write at a time, in order, each command built only when it
// is sent; failures end their write and the next one goes out; busy() and its transitions; one queue per send
// function. The module is pure (no Solid, no DOM); it is imported inside each test. Replies are deferred and
// settled by the test; microtasks are flushed, no timers.
import { describe, expect, test } from 'vitest';
import type { Command } from '../src/contract/generated/Command';

interface Deferred {
  promise: Promise<unknown>;
  resolve: () => void;
  reject: (reason: unknown) => void;
}

const deferred = (): Deferred => {
  let resolve: () => void = () => {};
  let reject: (reason: unknown) => void = () => {};
  const promise = new Promise<unknown>((ok, fail) => {
    resolve = () => ok({ reply: true });
    reject = fail;
  });
  return { promise, resolve, reject };
};

// Lets settled replies reach the queue; enough microtask turns for a few promise chains.
const flush = async () => {
  for (let i = 0; i < 20; i++) await Promise.resolve();
};

// A command labelled by its light start time, so the order of sends is easy to read.
const cmd = (label: string): Command => ({ type: 'setSchedule', lightStart: label, darkStart: '12:00' });
const label = (command: Command) => (command.type === 'setSchedule' ? command.lightStart : command.type);

// A send that records every call and returns a deferred reply per call; the command labelled 'throw' makes it
// throw instead. It tracks how many replies are unanswered at most.
const backend = () => {
  const sent: string[] = [];
  const replies: Deferred[] = [];
  let open = 0;
  let maxOpen = 0;
  const send = (command: Command): PromiseLike<unknown> => {
    sent.push(label(command));
    if (label(command) === 'throw') throw new Error('send failed');
    const reply = deferred();
    replies.push(reply);
    open++;
    maxOpen = Math.max(maxOpen, open);
    const settled = () => {
      open--;
    };
    reply.promise.then(settled, settled);
    return reply.promise;
  };
  const reply = (index: number): Deferred => {
    const found = replies[index];
    if (found === undefined) throw new Error(`no reply ${index}`);
    return found;
  };
  return { sent, send, reply, maxOpen: () => maxOpen, open: () => open };
};

describe('color writes', () => {
  test('serializes writes and builds each at send time', async () => {
    const { createWrites } = await import('../src/colors/writes');
    const server = backend();
    const writes = createWrites(server.send);
    const built: string[] = [];
    let captured = 'before';
    writes.push(() => {
      built.push('01:00');
      return cmd('01:00');
    });
    writes.push(() => {
      const time = captured === 'after' ? '02:30' : '02:00';
      built.push(time);
      return cmd(time);
    });
    writes.push(() => {
      built.push('03:00');
      return cmd('03:00');
    });
    await flush();
    expect(built).toEqual(['01:00']);
    expect(server.sent).toEqual(['01:00']);
    expect(writes.busy()).toBe(true);

    // The second write is built only now, so it sees the new value.
    captured = 'after';
    server.reply(0).resolve();
    await flush();
    expect(built).toEqual(['01:00', '02:30']);
    expect(server.sent).toEqual(['01:00', '02:30']);
    expect(writes.busy()).toBe(true);

    server.reply(1).resolve();
    await flush();
    expect(built).toEqual(['01:00', '02:30', '03:00']);
    expect(server.sent).toEqual(['01:00', '02:30', '03:00']);
    expect(writes.busy()).toBe(true);

    server.reply(2).resolve();
    await flush();
    expect(server.sent).toEqual(['01:00', '02:30', '03:00']);
    expect(writes.busy()).toBe(false);
    expect(server.maxOpen()).toBe(1);
  });

  test('continues after rejection and synchronous failures', async () => {
    const { createWrites } = await import('../src/colors/writes');
    const server = backend();
    const writes = createWrites(server.send);
    let throwingBuilds = 0;
    expect(() => writes.push(() => cmd('held'))).not.toThrow();
    expect(() =>
      writes.push(() => {
        throwingBuilds++;
        throw new Error('build failed');
      }),
    ).not.toThrow();
    expect(() => writes.push(() => cmd('throw'))).not.toThrow();
    expect(() => writes.push(() => cmd('rejected'))).not.toThrow();
    expect(() => writes.push(() => cmd('last'))).not.toThrow();
    await flush();
    expect(server.sent).toEqual(['held']);
    expect(throwingBuilds).toBe(0);
    expect(writes.busy()).toBe(true);

    // After the held write: the throwing builder is skipped, the throwing send ends its write, the next goes out.
    server.reply(0).resolve();
    await flush();
    expect(throwingBuilds).toBe(1);
    expect(server.sent).toEqual(['held', 'throw', 'rejected']);
    expect(writes.busy()).toBe(true);

    server.reply(1).reject(new Error('reply rejected'));
    await flush();
    expect(server.sent).toEqual(['held', 'throw', 'rejected', 'last']);
    expect(writes.busy()).toBe(true);

    server.reply(2).resolve();
    await flush();
    expect(server.sent).toEqual(['held', 'throw', 'rejected', 'last']);
    expect(throwingBuilds).toBe(1);
    expect(writes.busy()).toBe(false);
    expect(server.maxOpen()).toBe(1);
  });

  test('reports only busy transitions and unsubscribes', async () => {
    const { createWrites } = await import('../src/colors/writes');
    const server = backend();
    const writes = createWrites(server.send);
    const events: boolean[] = [];
    const unsubscribe = writes.onBusy((busy) => {
      events.push(busy);
    });
    expect(events).toEqual([]);

    writes.push(() => cmd('01:00'));
    writes.push(() => cmd('02:00'));
    await flush();
    expect(events).toEqual([true]);
    server.reply(0).resolve();
    await flush();
    expect(events).toEqual([true]);
    server.reply(1).resolve();
    await flush();
    expect(events).toEqual([true, false]);

    unsubscribe();
    writes.push(() => cmd('03:00'));
    await flush();
    server.reply(2).resolve();
    await flush();
    expect(events).toEqual([true, false]);

    const later: boolean[] = [];
    writes.onBusy((busy) => {
      later.push(busy);
    });
    expect(later).toEqual([]);
    expect(writes.busy()).toBe(false);
  });

  test('shares a queue only for the same send function', async () => {
    const { writesFor } = await import('../src/colors/writes');
    const shared = backend();
    const other = backend();
    const first = writesFor(shared.send);
    const second = writesFor(shared.send);
    const independent = writesFor(other.send);
    expect(second).toBe(first);
    expect(independent).not.toBe(first);

    first.push(() => cmd('light'));
    second.push(() => cmd('dark'));
    await flush();
    expect(shared.sent).toEqual(['light']);
    expect(first.busy()).toBe(true);
    expect(second.busy()).toBe(true);

    // The other send's queue does not wait for the shared one.
    expect(independent.busy()).toBe(false);
    independent.push(() => cmd('other'));
    await flush();
    expect(other.sent).toEqual(['other']);
    other.reply(0).resolve();
    await flush();
    expect(independent.busy()).toBe(false);
    expect(shared.sent).toEqual(['light']);

    shared.reply(0).resolve();
    await flush();
    expect(shared.sent).toEqual(['light', 'dark']);
    shared.reply(1).resolve();
    await flush();
    expect(first.busy()).toBe(false);
    expect(shared.maxOpen()).toBe(1);
  });
});
