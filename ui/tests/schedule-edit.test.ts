// The schedule card's edit model (DESIGN.md §9.1, the editing feel of §4.3): two start-time drafts and one drag
// session. A typed time is sent on release only, a drag is sent once when it ends, a field being typed in is
// finished before a drag starts, and every command carries both starts. Replies are deferred promises the tests
// settle by hand; there is no engine and no clock. Pure: no Solid, no DOM.
import { afterEach, describe, expect, test, vi } from 'vitest';
import type { Command } from '../src/contract/generated/Command';
import type { Theme } from '../src/contract/generated/Theme';

interface Deferred {
  promise: Promise<unknown>;
  resolve: () => void;
  reject: (reason: unknown) => void;
}

const deferred = (): Deferred => {
  let resolve: () => void = () => {};
  let reject: (reason: unknown) => void = () => {};
  const promise = new Promise<unknown>((ok, fail) => {
    resolve = () => ok(undefined);
    reject = fail;
  });
  return { promise, resolve, reject };
};

// Records every command; each call returns a fresh reply that stays pending until the test settles it.
const sendSpy = () => {
  const sent: Command[] = [];
  const replies: Deferred[] = [];
  const send = (command: Command): Promise<unknown> => {
    sent.push(command);
    const reply = deferred();
    replies.push(reply);
    return reply.promise;
  };
  const reply = (index: number): Deferred => {
    const found = replies[index];
    if (found === undefined) throw new Error(`no reply ${index}`);
    return found;
  };
  return { sent, send, reply };
};

const schedule = (lightStart: string, darkStart: string): Command => ({
  type: 'setSchedule',
  lightStart,
  darkStart,
});

// Lets settled replies reach the drafts; enough microtask turns for a thenable chain or two.
const flush = async () => {
  for (let i = 0; i < 10; i++) await Promise.resolve();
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

type CreateScheduleEdit = Awaited<typeof import('../src/schedule/edit')>['createScheduleEdit'];

// A schedule edit starting at light 08:00 and dark 17:00 (unless stated), with a send spy and an onChange counter.
const setup = (createScheduleEdit: CreateScheduleEdit, light = 480, dark = 1020) => {
  const spy = sendSpy();
  let changes = 0;
  const edit = createScheduleEdit({
    light,
    dark,
    send: spy.send,
    onChange: () => {
      changes++;
    },
  });
  return { edit, spy, changes: () => changes };
};

type Edit = ReturnType<CreateScheduleEdit>;

// What the card shows for one theme: the field text and where the handle is.
const shown = (edit: Edit, theme: Theme) => ({ text: edit.text(theme), at: edit.at(theme) });

afterEach(() => {
  vi.useRealTimers();
});

describe('schedule edit: fields', () => {
  test('starts from the snapshot without sending', async () => {
    const { createScheduleEdit } = await import('../src/schedule/edit');
    const { edit, spy } = setup(createScheduleEdit);
    expect(shown(edit, 'light')).toStrictEqual({ text: '08:00', at: 480 });
    expect(shown(edit, 'dark')).toStrictEqual({ text: '17:00', at: 1020 });
    expect(edit.problem('light')).toBeNull();
    expect(edit.problem('dark')).toBeNull();
    expect(edit.dragging()).toBeNull();
    expect(spy.sent).toStrictEqual([]);
  });

  test('sends a typed time once on release and holds it until the reply', async () => {
    const { createScheduleEdit } = await import('../src/schedule/edit');
    vi.useFakeTimers();
    const { edit, spy } = setup(createScheduleEdit);
    edit.type('light', '9:30');
    expect(shown(edit, 'light')).toStrictEqual({ text: '9:30', at: 570 });
    expect(edit.problem('light')).toBeNull();
    expect(spy.sent).toStrictEqual([]);
    // No typing timer: the time is sent on release only.
    vi.advanceTimersByTime(1000);
    expect(spy.sent).toStrictEqual([]);
    vi.useRealTimers();

    edit.release('light');
    expect(spy.sent).toStrictEqual([schedule('09:30', '17:00')]);
    expect(shown(edit, 'light')).toStrictEqual({ text: '09:30', at: 570 });
    edit.release('light');
    edit.cancel('light');
    expect(spy.sent).toStrictEqual([schedule('09:30', '17:00')]);

    edit.sync(570, 1020);
    spy.reply(0).resolve();
    await flush();
    expect(shown(edit, 'light')).toStrictEqual({ text: '09:30', at: 570 });
    expect(spy.sent).toHaveLength(1);
  });

  test('keeps an equal start refused in its field without moving the handle', async () => {
    const { createScheduleEdit } = await import('../src/schedule/edit');
    const { edit, spy } = setup(createScheduleEdit);
    edit.type('light', '17:00');
    expect(edit.problem('light')).toBe('same');
    expect(edit.at('light')).toBe(480);
    edit.release('light');
    expect(spy.sent).toStrictEqual([]);
    expect(edit.text('light')).toBe('17:00');
    expect(edit.problem('light')).toBe('same');
    expect(edit.at('light')).toBe(480);
  });

  test('keeps invalid time drafts refused without sending', async () => {
    const { createScheduleEdit } = await import('../src/schedule/edit');
    for (const text of ['25:00', '8', 'abc']) {
      const { edit, spy } = setup(createScheduleEdit);
      edit.type('light', text);
      expect(edit.problem('light'), text).toBe('format');
      expect(edit.at('light'), text).toBe(480);
      edit.release('light');
      expect(edit.text('light'), text).toBe(text);
      expect(edit.problem('light'), text).toBe('format');
      expect(edit.at('light'), text).toBe(480);
      expect(spy.sent, text).toStrictEqual([]);
    }
  });

  test('cancels an unsent typed time', async () => {
    const { createScheduleEdit } = await import('../src/schedule/edit');
    const { edit, spy } = setup(createScheduleEdit);
    edit.type('light', '09:30');
    edit.cancel('light');
    expect(shown(edit, 'light')).toStrictEqual({ text: '08:00', at: 480 });
    expect(spy.sent).toStrictEqual([]);
  });

  test('keeps the other pending edit in the next command', async () => {
    const { createScheduleEdit } = await import('../src/schedule/edit');
    const { edit, spy } = setup(createScheduleEdit);
    edit.type('dark', '18:00');
    edit.release('dark');
    edit.type('light', '07:00');
    edit.release('light');
    expect(spy.sent).toStrictEqual([schedule('08:00', '18:00'), schedule('07:00', '18:00')]);
  });

  test('follows idle snapshots and preserves a typed draft', async () => {
    const { createScheduleEdit } = await import('../src/schedule/edit');
    const { edit, spy } = setup(createScheduleEdit);
    edit.sync(420, 1140);
    expect(shown(edit, 'light')).toStrictEqual({ text: '07:00', at: 420 });
    expect(shown(edit, 'dark')).toStrictEqual({ text: '19:00', at: 1140 });
    edit.type('light', '8:15');
    edit.sync(480, 1020);
    expect(shown(edit, 'light')).toStrictEqual({ text: '8:15', at: 495 });
    expect(shown(edit, 'dark')).toStrictEqual({ text: '17:00', at: 1020 });
    expect(spy.sent).toStrictEqual([]);
  });

  test('restores the snapshot after a rejected reply', async () => {
    const { createScheduleEdit } = await import('../src/schedule/edit');
    const { edit, spy } = setup(createScheduleEdit);
    const unhandled = await unhandledDuring(async () => {
      edit.type('light', '09:30');
      edit.release('light');
      expect(spy.sent).toStrictEqual([schedule('09:30', '17:00')]);
      expect(shown(edit, 'light')).toStrictEqual({ text: '09:30', at: 570 });
      spy.reply(0).reject(new Error('the reply failed'));
      await flush();
    });
    expect(unhandled).toStrictEqual([]);
    expect(shown(edit, 'light')).toStrictEqual({ text: '08:00', at: 480 });
    expect(edit.problem('light')).toBeNull();
  });

  test('canonicalizes a lenient typed time in the command', async () => {
    const { createScheduleEdit } = await import('../src/schedule/edit');
    const { edit, spy } = setup(createScheduleEdit);
    edit.type('light', '0830');
    edit.release('light');
    expect(spy.sent).toStrictEqual([schedule('08:30', '17:00')]);
  });
});

describe('schedule edit: drags', () => {
  test('sends a drag once on release, stops before the other start and ignores null moves', async () => {
    const { createScheduleEdit } = await import('../src/schedule/edit');
    const { edit, spy } = setup(createScheduleEdit);
    edit.beginDrag('light');
    edit.drag(540);
    expect(shown(edit, 'light')).toStrictEqual({ text: '09:00', at: 540 });
    expect(edit.dragging()).toBe('light');
    expect(spy.sent).toStrictEqual([]);
    edit.drag(1020);
    expect(shown(edit, 'light')).toStrictEqual({ text: '16:55', at: 1015 });
    edit.drag(null);
    expect(shown(edit, 'light')).toStrictEqual({ text: '16:55', at: 1015 });
    expect(spy.sent).toStrictEqual([]);
    edit.endDrag();
    expect(spy.sent).toStrictEqual([schedule('16:55', '17:00')]);
    expect(edit.dragging()).toBeNull();
    edit.endDrag();
    expect(spy.sent).toStrictEqual([schedule('16:55', '17:00')]);
  });

  test('finishes the other field before a drag', async () => {
    const { createScheduleEdit } = await import('../src/schedule/edit');
    const { edit, spy } = setup(createScheduleEdit);
    edit.type('light', '9:30');
    edit.beginDrag('dark');
    expect(spy.sent).toStrictEqual([schedule('09:30', '17:00')]);
    expect(edit.dragging()).toBe('dark');
    edit.drag(1080);
    edit.endDrag();
    expect(spy.sent).toStrictEqual([schedule('09:30', '17:00'), schedule('09:30', '18:00')]);
  });

  test('drops invalid text before dragging the same start', async () => {
    const { createScheduleEdit } = await import('../src/schedule/edit');
    const { edit, spy } = setup(createScheduleEdit);
    edit.type('light', '9:');
    edit.beginDrag('light');
    expect(edit.text('light')).toBe('08:00');
    expect(spy.sent).toStrictEqual([]);
    edit.drag(540);
    edit.endDrag();
    expect(spy.sent).toStrictEqual([schedule('09:00', '17:00')]);
  });

  test('finishes the same field before a drag', async () => {
    const { createScheduleEdit } = await import('../src/schedule/edit');
    const { edit, spy } = setup(createScheduleEdit);
    edit.type('light', '9:30');
    edit.beginDrag('light');
    expect(spy.sent).toStrictEqual([schedule('09:30', '17:00')]);
    edit.drag(600);
    edit.endDrag();
    expect(spy.sent).toStrictEqual([schedule('09:30', '17:00'), schedule('10:00', '17:00')]);
  });

  test('ignores drag operations without a session', async () => {
    const { createScheduleEdit } = await import('../src/schedule/edit');
    const { edit, spy } = setup(createScheduleEdit);
    edit.drag(540);
    edit.endDrag();
    edit.cancelDrag();
    expect(shown(edit, 'light')).toStrictEqual({ text: '08:00', at: 480 });
    expect(shown(edit, 'dark')).toStrictEqual({ text: '17:00', at: 1020 });
    expect(edit.dragging()).toBeNull();
    expect(spy.sent).toStrictEqual([]);
  });

  test('keeps one drag session', async () => {
    const { createScheduleEdit } = await import('../src/schedule/edit');
    const { edit, spy } = setup(createScheduleEdit);
    edit.beginDrag('light');
    edit.beginDrag('dark');
    edit.drag(540);
    expect(edit.dragging()).toBe('light');
    expect(edit.at('light')).toBe(540);
    expect(edit.at('dark')).toBe(1020);
    expect(spy.sent).toStrictEqual([]);
    edit.endDrag();
    expect(spy.sent).toStrictEqual([schedule('09:00', '17:00')]);
  });

  test('ignores field operations during a drag', async () => {
    const { createScheduleEdit } = await import('../src/schedule/edit');
    const { edit, spy } = setup(createScheduleEdit);
    edit.beginDrag('light');
    edit.drag(540);
    for (const theme of ['light', 'dark'] as const) {
      edit.type(theme, '07:00');
      edit.release(theme);
      edit.cancel(theme);
    }
    expect(shown(edit, 'light')).toStrictEqual({ text: '09:00', at: 540 });
    expect(shown(edit, 'dark')).toStrictEqual({ text: '17:00', at: 1020 });
    expect(edit.dragging()).toBe('light');
    expect(spy.sent).toStrictEqual([]);
    edit.endDrag();
    expect(spy.sent).toStrictEqual([schedule('09:00', '17:00')]);
  });

  test('sends nothing for a press without movement', async () => {
    const { createScheduleEdit } = await import('../src/schedule/edit');
    const { edit, spy } = setup(createScheduleEdit);
    edit.beginDrag('light');
    edit.endDrag();
    expect(spy.sent).toStrictEqual([]);
    expect(shown(edit, 'light')).toStrictEqual({ text: '08:00', at: 480 });
    expect(edit.dragging()).toBeNull();
  });

  test('cancels a drag and allows another one', async () => {
    const { createScheduleEdit } = await import('../src/schedule/edit');
    const { edit, spy } = setup(createScheduleEdit);
    edit.beginDrag('light');
    edit.drag(540);
    edit.cancelDrag();
    expect(spy.sent).toStrictEqual([]);
    expect(shown(edit, 'light')).toStrictEqual({ text: '08:00', at: 480 });
    expect(edit.dragging()).toBeNull();
    edit.beginDrag('light');
    edit.drag(600);
    edit.endDrag();
    expect(spy.sent).toStrictEqual([schedule('10:00', '17:00')]);
  });

  test('sends nothing after dragging away and back', async () => {
    const { createScheduleEdit } = await import('../src/schedule/edit');
    const { edit, spy } = setup(createScheduleEdit);
    edit.beginDrag('light');
    edit.drag(540);
    edit.drag(480);
    edit.endDrag();
    expect(spy.sent).toStrictEqual([]);
    expect(shown(edit, 'light')).toStrictEqual({ text: '08:00', at: 480 });
  });

  test('preserves a running drag across snapshots before and after movement', async () => {
    const { createScheduleEdit } = await import('../src/schedule/edit');
    const { edit, spy } = setup(createScheduleEdit);
    edit.beginDrag('light');
    edit.sync(420, 1020);
    expect(shown(edit, 'light')).toStrictEqual({ text: '08:00', at: 480 });
    edit.drag(540);
    edit.sync(360, 1020);
    expect(shown(edit, 'light')).toStrictEqual({ text: '09:00', at: 540 });
    edit.cancelDrag();
    expect(shown(edit, 'light')).toStrictEqual({ text: '06:00', at: 360 });
    expect(spy.sent).toStrictEqual([]);
  });

  test('retains a handoff send when the subsequent drag is cancelled', async () => {
    const { createScheduleEdit } = await import('../src/schedule/edit');
    const { edit, spy } = setup(createScheduleEdit);
    edit.type('light', '9:30');
    edit.beginDrag('light');
    expect(spy.sent).toStrictEqual([schedule('09:30', '17:00')]);
    edit.drag(600);
    edit.cancelDrag();
    expect(spy.sent).toStrictEqual([schedule('09:30', '17:00')]);
    expect(shown(edit, 'light')).toStrictEqual({ text: '09:30', at: 570 });
    edit.sync(570, 1020);
    spy.reply(0).resolve();
    await flush();
    expect(shown(edit, 'light')).toStrictEqual({ text: '09:30', at: 570 });
    expect(spy.sent).toHaveLength(1);
  });
});

describe('schedule edit: lifecycle', () => {
  test('notifies changes and becomes inert on disposal', async () => {
    const { createScheduleEdit } = await import('../src/schedule/edit');

    // Typing notifies.
    const typed = setup(createScheduleEdit);
    typed.edit.type('light', '9:30');
    expect(typed.changes()).toBeGreaterThan(0);

    // A changed snapshot while idle notifies.
    const synced = setup(createScheduleEdit);
    synced.edit.sync(420, 1020);
    expect(synced.changes()).toBeGreaterThan(0);

    // A rejected reply that restores the shown text notifies.
    const rejected = setup(createScheduleEdit);
    rejected.edit.type('light', '9:30');
    rejected.edit.release('light');
    const beforeReject = rejected.changes();
    rejected.spy.reply(0).reject(new Error('the reply failed'));
    await flush();
    expect(rejected.edit.text('light')).toBe('08:00');
    expect(rejected.changes()).toBeGreaterThan(beforeReject);

    // After disposal nothing changes and nothing notifies, not even a pending reply.
    const disposed = setup(createScheduleEdit);
    disposed.edit.type('light', '9:30');
    disposed.edit.release('light');
    expect(disposed.spy.sent).toStrictEqual([schedule('09:30', '17:00')]);
    disposed.edit.dispose();
    const count = disposed.changes();
    const light = shown(disposed.edit, 'light');
    const dark = shown(disposed.edit, 'dark');
    expect(disposed.edit.dragging()).toBeNull();
    disposed.edit.type('light', '10:00');
    disposed.edit.release('light');
    disposed.edit.type('dark', '19:00');
    disposed.edit.release('dark');
    disposed.edit.beginDrag('dark');
    disposed.edit.drag(1080);
    disposed.edit.endDrag();
    disposed.edit.sync(420, 1140);
    disposed.spy.reply(0).resolve();
    await flush();
    disposed.edit.dispose();
    expect(shown(disposed.edit, 'light')).toStrictEqual(light);
    expect(shown(disposed.edit, 'dark')).toStrictEqual(dark);
    expect(disposed.edit.dragging()).toBeNull();
    expect(disposed.changes()).toBe(count);
    expect(disposed.spy.sent).toStrictEqual([schedule('09:30', '17:00')]);

    // Disposal ends a running drag without sending it.
    const dragged = setup(createScheduleEdit);
    dragged.edit.beginDrag('light');
    dragged.edit.drag(540);
    dragged.edit.dispose();
    expect(dragged.edit.dragging()).toBeNull();
    dragged.edit.endDrag();
    expect(dragged.spy.sent).toStrictEqual([]);
  });
});
