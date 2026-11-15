// The number input's draft (DESIGN.md §9.6, the editing feel of §4.3): typed text stays a draft, a valid changed
// value is sent 300 ms after typing stops or on release, and the field waits for the latest reply. Time is a
// manual schedule, so no test sleeps; the module is pure (no Solid, no DOM).
import { afterEach, describe, expect, test, vi } from 'vitest';

type Run = () => void;
type ManualSchedule = (run: Run, ms: number) => () => void;

interface Task {
  at: number;
  order: number;
  run: Run;
  cancelled: boolean;
}

// A deterministic schedule: cancelled callbacks never run, advance(ms) runs the due ones in time order.
const manualClock = () => {
  let now = 0;
  let order = 0;
  let tasks: Task[] = [];
  const schedule: ManualSchedule = (run, ms) => {
    const task: Task = { at: now + ms, order: order++, run, cancelled: false };
    tasks.push(task);
    return () => {
      task.cancelled = true;
    };
  };
  const live = () => tasks.filter((task) => !task.cancelled);
  const advance = (ms: number) => {
    const target = now + ms;
    for (;;) {
      const due = live()
        .filter((task) => task.at <= target)
        .sort((a, b) => a.at - b.at || a.order - b.order)[0];
      if (due === undefined) break;
      now = due.at;
      tasks = tasks.filter((task) => task !== due);
      due.run();
    }
    now = target;
  };
  return { schedule, advance, pending: () => live().length };
};

interface Deferred {
  promise: Promise<void>;
  resolve: () => void;
  reject: (reason: unknown) => void;
}

const deferred = (): Deferred => {
  let resolve: () => void = () => {};
  let reject: (reason: unknown) => void = () => {};
  const promise = new Promise<void>((ok, fail) => {
    resolve = ok;
    reject = fail;
  });
  return { promise, resolve, reject };
};

// Records every committed value; a 'deferred' spy returns a promise per call that the test settles.
const commitSpy = <T>(returns: 'void' | 'deferred') => {
  const sent: T[] = [];
  const replies: Deferred[] = [];
  const commit = (value: T): undefined | Promise<void> => {
    sent.push(value);
    if (returns === 'void') return undefined;
    const reply = deferred();
    replies.push(reply);
    return reply.promise;
  };
  const reply = (index: number): Deferred => {
    const found = replies[index];
    if (found === undefined) throw new Error(`no reply ${index}`);
    return found;
  };
  return { sent, commit, reply };
};

// Lets settled replies reach the draft; enough microtask turns for a thenable chain or two.
const flush = async () => {
  for (let i = 0; i < 10; i++) await Promise.resolve();
};

// Whole numbers 1..100, local to these tests (not number.ts).
const parse = (text: string): number | null => {
  if (!/^\s*\d+\s*$/.test(text)) return null;
  const value = Number(text);
  return value >= 1 && value <= 100 ? value : null;
};

interface SetupOptions {
  commit?: 'void' | 'deferred';
  delayMs?: number | null;
}

type CreateDraft = Awaited<typeof import('../src/controls/draft')>['createDraft'];

// A number draft starting at 30, with a manual clock, a commit spy and an onChange counter.
const setup = (createDraft: CreateDraft, options: SetupOptions = {}) => {
  const clock = manualClock();
  const spy = commitSpy<number>(options.commit ?? 'void');
  let changes = 0;
  const draft = createDraft<number>({
    value: 30,
    parse,
    format: String,
    commit: spy.commit,
    schedule: clock.schedule,
    onChange: () => {
      changes++;
    },
    ...(options.delayMs === undefined ? {} : { delayMs: options.delayMs }),
  });
  return { draft, clock, spy, changes: () => changes };
};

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

afterEach(() => {
  vi.useRealTimers();
});

describe('number draft', () => {
  test('idle follows snapshots', async () => {
    const { createDraft } = await import('../src/controls/draft');
    const { draft, spy, changes } = setup(createDraft);
    expect(draft.text()).toBe('30');
    expect(draft.invalid()).toBe(false);
    expect(spy.sent).toStrictEqual([]);
    expect(changes()).toBe(0);

    draft.sync(35);
    expect(draft.text()).toBe('35');
    expect(changes()).toBe(1);
    draft.sync(35);
    expect(draft.text()).toBe('35');
    expect(changes()).toBe(1);
    expect(spy.sent).toStrictEqual([]);
  });

  test('typing debounces from the last input', async () => {
    const { createDraft, TYPING_DELAY_MS } = await import('../src/controls/draft');
    expect(TYPING_DELAY_MS).toBe(300);

    const { draft, clock, spy } = setup(createDraft);
    draft.input('4');
    expect(draft.text()).toBe('4');
    expect(clock.pending()).toBe(1);
    clock.advance(200);
    draft.input('40');
    expect(draft.text()).toBe('40');
    expect(clock.pending()).toBe(1);
    clock.advance(200);
    draft.input('45');
    expect(draft.text()).toBe('45');
    expect(clock.pending()).toBe(1);
    clock.advance(299); // 699 ms
    expect(spy.sent).toStrictEqual([]);
    clock.advance(1); // 700 ms
    expect(spy.sent).toStrictEqual([45]);
    expect(clock.pending()).toBe(0);
    expect(draft.text()).toBe('45');

    // The default schedule (timerSchedule) uses the timers, here Vitest's fake ones.
    vi.useFakeTimers();
    try {
      const timed = commitSpy<number>('void');
      const real = createDraft<number>({ value: 30, parse, format: String, commit: timed.commit });
      real.input('4');
      vi.advanceTimersByTime(200);
      real.input('45');
      vi.advanceTimersByTime(299); // the first wait would have run at 300
      expect(timed.sent).toStrictEqual([]);
      vi.advanceTimersByTime(1);
      expect(timed.sent).toStrictEqual([45]);
      expect(vi.getTimerCount()).toBe(0);
      expect(real.text()).toBe('45');
      real.dispose();
    } finally {
      vi.useRealTimers();
    }
  });

  test('editing keeps exact text across snapshots', async () => {
    const { createDraft } = await import('../src/controls/draft');
    const { draft, clock, spy } = setup(createDraft);
    draft.input(' 045');
    expect(draft.text()).toBe(' 045');
    draft.sync(31);
    expect(draft.text()).toBe(' 045');
    clock.advance(300);
    expect(spy.sent).toStrictEqual([45]);
    expect(draft.text()).toBe(' 045');
    draft.sync(45);
    expect(draft.text()).toBe(' 045');
    expect(draft.invalid()).toBe(false);
  });

  test('debounce sends a return to the original value', async () => {
    const { createDraft } = await import('../src/controls/draft');
    const { draft, clock, spy } = setup(createDraft);
    draft.input('40');
    clock.advance(300);
    expect(spy.sent).toStrictEqual([40]);
    draft.input('30');
    clock.advance(300);
    expect(spy.sent).toStrictEqual([40, 30]);
  });

  test('release sends a return to the original value', async () => {
    const { createDraft } = await import('../src/controls/draft');
    const { draft, clock, spy } = setup(createDraft);
    draft.input('40');
    clock.advance(300);
    draft.input('30');
    clock.advance(100);
    draft.release();
    expect(spy.sent).toStrictEqual([40, 30]);
    expect(clock.pending()).toBe(0);
    clock.advance(1000);
    expect(spy.sent).toStrictEqual([40, 30]);
  });

  test('reversals are sent while an earlier reply is pending', async () => {
    const { createDraft } = await import('../src/controls/draft');

    const debounced = setup(createDraft, { commit: 'deferred' });
    debounced.draft.input('40');
    debounced.clock.advance(300);
    debounced.draft.input('30');
    debounced.clock.advance(300);
    expect(debounced.spy.sent).toStrictEqual([40, 30]);

    const released = setup(createDraft, { commit: 'deferred' });
    released.draft.input('40');
    released.clock.advance(300);
    released.draft.input('30');
    released.draft.release();
    expect(released.spy.sent).toStrictEqual([40, 30]);

    const waiting = setup(createDraft, { commit: 'deferred' });
    waiting.draft.input('40');
    waiting.draft.release();
    expect(waiting.draft.text()).toBe('40');
    waiting.draft.input('30');
    waiting.clock.advance(300);
    expect(waiting.spy.sent).toStrictEqual([40, 30]);
  });

  test('release does not repeat an unchanged debounce send', async () => {
    const { createDraft } = await import('../src/controls/draft');
    const { draft, clock, spy } = setup(createDraft, { commit: 'deferred' });
    draft.input('40');
    clock.advance(300);
    expect(spy.sent).toStrictEqual([40]);
    draft.release();
    expect(spy.sent).toStrictEqual([40]);
    expect(draft.text()).toBe('40');
    draft.release();
    expect(spy.sent).toStrictEqual([40]);
    expect(draft.text()).toBe('40');

    spy.reply(0).resolve();
    await flush();
    expect(draft.text()).toBe('30');
    expect(spy.sent).toStrictEqual([40]);
  });

  test('unchanged values are not sent', async () => {
    const { createDraft } = await import('../src/controls/draft');
    const { draft, clock, spy } = setup(createDraft);
    draft.input('30');
    clock.advance(300);
    draft.release();
    expect(spy.sent).toStrictEqual([]);
    expect(draft.text()).toBe('30');

    // A supplied equality decides: distinct objects with the same id are the same value.
    interface Item {
      id: number;
    }
    const clock2 = manualClock();
    const items = commitSpy<Item>('void');
    const byId = createDraft<Item>({
      value: { id: 30 },
      parse: (text) => {
        const id = parse(text);
        return id === null ? null : { id };
      },
      format: (item) => String(item.id),
      equal: (a, b) => a.id === b.id,
      commit: items.commit,
      schedule: clock2.schedule,
    });
    byId.input('30');
    clock2.advance(300);
    byId.release();
    expect(items.sent).toStrictEqual([]);
    expect(byId.text()).toBe('30');
    byId.input('31');
    byId.release();
    expect(items.sent).toStrictEqual([{ id: 31 }]);
  });

  test('an edit from waiting compares with the value sent', async () => {
    const { createDraft } = await import('../src/controls/draft');

    const { draft, clock, spy } = setup(createDraft, { commit: 'deferred' });
    draft.input('40');
    draft.release();
    expect(spy.sent).toStrictEqual([40]);
    draft.input('40');
    clock.advance(300);
    expect(spy.sent).toStrictEqual([40]);
    draft.release();
    expect(spy.sent).toStrictEqual([40]);
    expect(draft.text()).toBe('40'); // still waiting on the same send
    spy.reply(0).resolve();
    await flush();
    expect(draft.text()).toBe('30');

    // The reply arrives during the new edit: the typed text stays until release.
    const second = setup(createDraft, { commit: 'deferred' });
    second.draft.input('40');
    second.draft.release();
    second.draft.input('040');
    second.clock.advance(300);
    expect(second.spy.sent).toStrictEqual([40]);
    second.spy.reply(0).resolve();
    await flush();
    expect(second.draft.text()).toBe('040');
    second.draft.release();
    expect(second.draft.text()).toBe('30');
    expect(second.spy.sent).toStrictEqual([40]);
  });

  test('release sends immediately and cancels its timer', async () => {
    const { createDraft } = await import('../src/controls/draft');
    const { draft, clock, spy } = setup(createDraft);
    draft.input('40');
    clock.advance(100);
    draft.release();
    expect(spy.sent).toStrictEqual([40]);
    expect(clock.pending()).toBe(0);
    expect(draft.text()).toBe('30');
    clock.advance(1000);
    expect(spy.sent).toStrictEqual([40]);
  });

  test('waiting ends on fulfillment or rejection', async () => {
    const { createDraft } = await import('../src/controls/draft');

    const fulfilled = setup(createDraft, { commit: 'deferred' });
    fulfilled.draft.input('40');
    fulfilled.draft.release();
    expect(fulfilled.draft.text()).toBe('40');
    expect(fulfilled.draft.invalid()).toBe(false);
    fulfilled.draft.sync(40);
    expect(fulfilled.draft.text()).toBe('40');
    fulfilled.spy.reply(0).resolve();
    await flush();
    expect(fulfilled.draft.text()).toBe('40');

    const rejected = setup(createDraft, { commit: 'deferred' });
    rejected.draft.input('40');
    rejected.draft.release();
    expect(rejected.draft.text()).toBe('40');
    const unhandled = await unhandledDuring(async () => {
      rejected.spy.reply(0).reject(new Error('refused'));
      await flush();
    });
    expect(rejected.draft.text()).toBe('30');
    expect(rejected.draft.invalid()).toBe(false);
    expect(unhandled).toStrictEqual([]);
  });

  test('a refused value can be retried from idle', async () => {
    const { createDraft } = await import('../src/controls/draft');
    const { draft, clock, spy } = setup(createDraft);
    draft.input('40');
    draft.release();
    expect(spy.sent).toStrictEqual([40]);
    expect(draft.text()).toBe('30');
    draft.input('40');
    clock.advance(300);
    expect(spy.sent).toStrictEqual([40, 40]);
  });

  test('invalid drafts are marked and never sent', async () => {
    const { createDraft } = await import('../src/controls/draft');
    for (const text of ['abc', '', '101']) {
      const { draft, clock, spy } = setup(createDraft);
      draft.input(text);
      expect(draft.text(), text).toBe(text);
      expect(draft.invalid(), text).toBe(true);
      clock.advance(300);
      expect(spy.sent, text).toStrictEqual([]);
      expect(draft.invalid(), text).toBe(true);
      draft.release();
      expect(draft.text(), text).toBe('30');
      expect(draft.invalid(), text).toBe(false);
      expect(clock.pending(), text).toBe(0);
      expect(spy.sent, text).toStrictEqual([]);

      // Released before its wait: the wait is cancelled and nothing is sent later.
      draft.input(text);
      draft.release();
      expect(clock.pending(), text).toBe(0);
      clock.advance(1000);
      expect(spy.sent, text).toStrictEqual([]);
      expect(draft.text(), text).toBe('30');
      expect(draft.invalid(), text).toBe(false);
    }
  });

  test('invalid release retains an earlier pending send', async () => {
    const { createDraft } = await import('../src/controls/draft');
    const { draft, clock, spy } = setup(createDraft, { commit: 'deferred' });
    draft.input('40');
    clock.advance(300);
    expect(spy.sent).toStrictEqual([40]);
    draft.input('x');
    expect(draft.invalid()).toBe(true);
    draft.release();
    expect(spy.sent).toStrictEqual([40]);
    expect(draft.text()).toBe('40');
    expect(draft.invalid()).toBe(false);
    draft.sync(35);
    expect(draft.text()).toBe('40');
    spy.reply(0).resolve();
    await flush();
    expect(draft.text()).toBe('35');
  });

  test('cancel drops unsent text and preserves a pending send', async () => {
    const { createDraft } = await import('../src/controls/draft');

    const before = setup(createDraft);
    before.draft.input('40');
    before.draft.cancel();
    expect(before.spy.sent).toStrictEqual([]);
    expect(before.clock.pending()).toBe(0);
    expect(before.draft.text()).toBe('30');
    before.clock.advance(1000);
    expect(before.spy.sent).toStrictEqual([]);

    const after = setup(createDraft, { commit: 'deferred' });
    after.draft.input('40');
    after.clock.advance(300);
    expect(after.spy.sent).toStrictEqual([40]);
    after.draft.input('45');
    after.draft.cancel();
    expect(after.spy.sent).toStrictEqual([40]);
    expect(after.clock.pending()).toBe(0);
    expect(after.draft.text()).toBe('40');
    after.clock.advance(1000);
    expect(after.spy.sent).toStrictEqual([40]);
    expect(after.draft.text()).toBe('40');
    after.draft.sync(33);
    after.spy.reply(0).resolve();
    await flush();
    expect(after.draft.text()).toBe('33');
    expect(after.spy.sent).toStrictEqual([40]);
  });

  test('release and cancel are no-ops outside editing', async () => {
    const { createDraft } = await import('../src/controls/draft');

    const idle = setup(createDraft, { commit: 'deferred' });
    idle.draft.release();
    idle.draft.release();
    idle.draft.cancel();
    idle.draft.cancel();
    expect(idle.spy.sent).toStrictEqual([]);
    expect(idle.changes()).toBe(0);
    expect(idle.draft.text()).toBe('30');

    const waiting = setup(createDraft, { commit: 'deferred' });
    waiting.draft.input('40');
    waiting.draft.release();
    const changes = waiting.changes();
    waiting.draft.release();
    waiting.draft.release();
    waiting.draft.cancel();
    waiting.draft.cancel();
    expect(waiting.spy.sent).toStrictEqual([40]);
    expect(waiting.changes()).toBe(changes);
    expect(waiting.draft.text()).toBe('40');
    waiting.spy.reply(0).resolve();
    await flush();
    expect(waiting.draft.text()).toBe('30');
    expect(waiting.changes()).toBe(changes + 1);
  });

  test('stale settlements never end newer editing or waiting', async () => {
    const { createDraft } = await import('../src/controls/draft');

    const editing = setup(createDraft, { commit: 'deferred' });
    editing.draft.input('40');
    editing.draft.release(); // A
    editing.draft.input('50');
    editing.clock.advance(300); // B
    expect(editing.spy.sent).toStrictEqual([40, 50]);
    editing.spy.reply(0).resolve();
    await flush();
    expect(editing.draft.text()).toBe('50');
    editing.draft.release();
    expect(editing.spy.sent).toStrictEqual([40, 50]);
    expect(editing.draft.text()).toBe('50'); // waiting for B
    editing.spy.reply(1).resolve();
    await flush();
    expect(editing.draft.text()).toBe('30');

    const waiting = setup(createDraft, { commit: 'deferred' });
    waiting.draft.input('40');
    waiting.draft.release(); // A
    waiting.draft.input('50');
    waiting.draft.release(); // B
    expect(waiting.spy.sent).toStrictEqual([40, 50]);
    expect(waiting.draft.text()).toBe('50');
    waiting.spy.reply(1).resolve();
    await flush();
    expect(waiting.draft.text()).toBe('30');
    const changes = waiting.changes();
    waiting.spy.reply(0).resolve();
    await flush();
    expect(waiting.draft.text()).toBe('30');
    expect(waiting.changes()).toBe(changes);
    expect(waiting.spy.sent).toStrictEqual([40, 50]);
  });

  test('release-only mode schedules no debounce', async () => {
    const { createDraft } = await import('../src/controls/draft');
    const { draft, clock, spy } = setup(createDraft, { delayMs: null });
    draft.input('4');
    draft.input('40');
    draft.input('45');
    expect(clock.pending()).toBe(0);
    clock.advance(1000);
    expect(spy.sent).toStrictEqual([]);
    expect(draft.text()).toBe('45');
    draft.release();
    expect(spy.sent).toStrictEqual([45]);
    clock.advance(1000);
    expect(spy.sent).toStrictEqual([45]);
  });

  test('dispose cancels work and ignores future events', async () => {
    const { createDraft } = await import('../src/controls/draft');

    const timed = setup(createDraft);
    timed.draft.input('40');
    expect(timed.clock.pending()).toBe(1);
    const changes = timed.changes();
    timed.draft.dispose();
    expect(timed.clock.pending()).toBe(0);
    timed.clock.advance(1000);
    timed.draft.input('50');
    timed.draft.release();
    timed.draft.input('60');
    timed.draft.cancel();
    timed.draft.sync(70);
    timed.clock.advance(1000);
    timed.draft.dispose();
    expect(timed.spy.sent).toStrictEqual([]);
    expect(timed.changes()).toBe(changes);
    expect(timed.clock.pending()).toBe(0);

    const fulfilled = setup(createDraft, { commit: 'deferred' });
    fulfilled.draft.input('40');
    fulfilled.draft.release();
    const fulfilledChanges = fulfilled.changes();
    fulfilled.draft.dispose();
    fulfilled.spy.reply(0).resolve();
    await flush();
    expect(fulfilled.spy.sent).toStrictEqual([40]);
    expect(fulfilled.changes()).toBe(fulfilledChanges);

    const rejected = setup(createDraft, { commit: 'deferred' });
    rejected.draft.input('40');
    rejected.draft.release();
    const rejectedChanges = rejected.changes();
    rejected.draft.dispose();
    const unhandled = await unhandledDuring(async () => {
      rejected.spy.reply(0).reject(new Error('refused'));
      await flush();
    });
    expect(rejected.spy.sent).toStrictEqual([40]);
    expect(rejected.changes()).toBe(rejectedChanges);
    expect(unhandled).toStrictEqual([]);
  });

  test('change notifications reflect displayed changes only', async () => {
    const { createDraft } = await import('../src/controls/draft');

    // Input: once per change of text or invalid, never for identical input.
    const typing = setup(createDraft);
    typing.draft.input('30'); // the text shown already
    expect(typing.changes()).toBe(0);
    typing.draft.input('4');
    expect(typing.changes()).toBe(1);
    typing.draft.input('4');
    expect(typing.changes()).toBe(1);
    typing.draft.input('abc'); // text and invalid change together: one notification
    expect(typing.changes()).toBe(2);
    typing.draft.input('40');
    expect(typing.changes()).toBe(3);
    typing.clock.advance(300); // the send keeps the typed text
    expect(typing.spy.sent).toStrictEqual([40]);
    expect(typing.changes()).toBe(3);
    typing.draft.sync(55); // while editing
    expect(typing.changes()).toBe(3);
    typing.draft.release(); // '40' -> snapshot '55'
    expect(typing.draft.text()).toBe('55');
    expect(typing.changes()).toBe(4);
    typing.draft.sync(55);
    expect(typing.changes()).toBe(4);

    // Release of invalid text: text and invalid change together.
    const invalid = setup(createDraft);
    invalid.draft.input('abc');
    expect(invalid.changes()).toBe(1);
    invalid.draft.release();
    expect(invalid.draft.text()).toBe('30');
    expect(invalid.changes()).toBe(2);

    // Cancel back to the snapshot.
    const cancelled = setup(createDraft);
    cancelled.draft.input('40');
    cancelled.draft.cancel();
    expect(cancelled.draft.text()).toBe('30');
    expect(cancelled.changes()).toBe(2);
    cancelled.draft.cancel();
    cancelled.draft.release();
    expect(cancelled.changes()).toBe(2);

    // Release showing the same text: no notification.
    const same = setup(createDraft);
    same.draft.input('30');
    same.draft.release();
    expect(same.changes()).toBe(0);

    // Waiting: release into a differently formatted value, then the ending settlement.
    const waiting = setup(createDraft, { commit: 'deferred' });
    waiting.draft.input('040');
    expect(waiting.changes()).toBe(1);
    waiting.draft.release(); // '040' -> '40' while waiting
    expect(waiting.draft.text()).toBe('40');
    expect(waiting.changes()).toBe(2);
    waiting.draft.sync(41); // while waiting
    waiting.draft.release();
    waiting.draft.cancel();
    expect(waiting.changes()).toBe(2);
    waiting.spy.reply(0).resolve();
    await flush();
    expect(waiting.draft.text()).toBe('41');
    expect(waiting.changes()).toBe(3);

    // A release into waiting that keeps the text, then a stale settlement.
    const stale = setup(createDraft, { commit: 'deferred' });
    stale.draft.input('40');
    stale.draft.release(); // A, '40' kept
    expect(stale.changes()).toBe(1);
    stale.draft.input('50');
    stale.draft.release(); // B
    expect(stale.changes()).toBe(2);
    stale.spy.reply(0).resolve(); // A is stale
    await flush();
    expect(stale.draft.text()).toBe('50');
    expect(stale.changes()).toBe(2);
    stale.spy.reply(1).resolve();
    await flush();
    expect(stale.draft.text()).toBe('30');
    expect(stale.changes()).toBe(3);
  });
});
