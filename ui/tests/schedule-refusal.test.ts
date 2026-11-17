// A refused typed time (DESIGN.md §9.1): after Enter or leaving the field, a time that isn't a time, equals the
// other start or would put Dark before Light stays in its field, marked, and is never sent; the card's line says
// why. Typing in that field edits it again; Esc there, typing in the other field, a drag, or a snapshot with a
// different schedule restores the shown time. Replies are deferred promises the tests settle by hand. Pure: no
// Solid, no DOM.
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

// A typed Light start after Dark, released: refused and kept in the Light field.
const refuseLight = (edit: Edit) => {
  edit.type('light', '18:00');
  edit.release('light');
};

describe('schedule edit: a refused typed time', () => {
  test('keeps a refused time in its field, marked, with the reason, and sends nothing', async () => {
    const { createScheduleEdit } = await import('../src/schedule/edit');
    const { edit, spy, changes } = setup(createScheduleEdit);
    edit.type('light', '18:00');
    // No line while typing, only the mark.
    expect(edit.refusal()).toBeNull();
    const before = changes();
    edit.release('light');
    expect(edit.text('light')).toBe('18:00');
    expect(edit.problem('light')).toBe('order');
    expect(edit.at('light')).toBe(480);
    expect(edit.refusal()).toStrictEqual({ theme: 'light', problem: 'order' });
    expect(edit.problem('dark')).toBeNull();
    expect(spy.sent).toStrictEqual([]);
    expect(changes()).toBeGreaterThan(before);

    edit.release('light');
    expect(spy.sent).toStrictEqual([]);
    expect(edit.text('light')).toBe('18:00');
    expect(edit.problem('light')).toBe('order');
    expect(edit.refusal()).toStrictEqual({ theme: 'light', problem: 'order' });
  });

  test('Esc in the refused field restores the shown time', async () => {
    const { createScheduleEdit } = await import('../src/schedule/edit');
    const { edit, spy } = setup(createScheduleEdit);
    refuseLight(edit);
    edit.cancel('light');
    expect(edit.refusal()).toBeNull();
    expect(edit.text('light')).toBe('08:00');
    expect(edit.problem('light')).toBeNull();
    expect(edit.at('light')).toBe(480);
    expect(spy.sent).toStrictEqual([]);
  });

  test('typing again in the refused field edits it', async () => {
    const { createScheduleEdit } = await import('../src/schedule/edit');
    const { edit, spy } = setup(createScheduleEdit);
    refuseLight(edit);
    edit.type('light', '16:00');
    expect(edit.refusal()).toBeNull();
    expect(edit.problem('light')).toBeNull();
    expect(edit.text('light')).toBe('16:00');
    edit.release('light');
    expect(spy.sent).toStrictEqual([schedule('16:00', '17:00')]);
  });

  test('typing in the other field drops the refused time', async () => {
    const { createScheduleEdit } = await import('../src/schedule/edit');
    const { edit, spy } = setup(createScheduleEdit);
    refuseLight(edit);
    edit.type('dark', '20:00');
    expect(edit.refusal()).toBeNull();
    expect(edit.text('light')).toBe('08:00');
    edit.release('dark');
    // The refused Light sent nothing.
    expect(spy.sent).toStrictEqual([schedule('08:00', '20:00')]);
  });

  test('Esc in the other field keeps the refusal', async () => {
    const { createScheduleEdit } = await import('../src/schedule/edit');
    const { edit } = setup(createScheduleEdit);
    refuseLight(edit);
    edit.cancel('dark');
    expect(edit.refusal()).toStrictEqual({ theme: 'light', problem: 'order' });
    expect(edit.text('light')).toBe('18:00');
  });

  test('a drag drops the refused time', async () => {
    const { createScheduleEdit } = await import('../src/schedule/edit');
    const { edit, spy } = setup(createScheduleEdit);
    refuseLight(edit);
    edit.beginDrag('dark');
    expect(edit.refusal()).toBeNull();
    expect(edit.text('light')).toBe('08:00');
    edit.drag(1080);
    edit.endDrag();
    expect(spy.sent).toStrictEqual([schedule('08:00', '18:00')]);
  });

  test('an unchanged snapshot keeps the refusal and a changed schedule drops it', async () => {
    const { createScheduleEdit } = await import('../src/schedule/edit');
    const { edit } = setup(createScheduleEdit);
    refuseLight(edit);
    edit.sync(480, 1020);
    expect(edit.refusal()).toStrictEqual({ theme: 'light', problem: 'order' });
    expect(edit.text('light')).toBe('18:00');
    edit.sync(480, 1200);
    expect(edit.refusal()).toBeNull();
    expect(edit.text('light')).toBe('08:00');
    expect(edit.text('dark')).toBe('20:00');
  });

  test('the reply to an earlier send keeps the refusal', async () => {
    const { createScheduleEdit } = await import('../src/schedule/edit');
    const { edit, spy } = setup(createScheduleEdit);
    edit.type('dark', '20:00');
    edit.release('dark');
    expect(spy.sent).toStrictEqual([schedule('08:00', '20:00')]);
    // Refused against the shown 20:00.
    edit.type('light', '21:00');
    edit.release('light');
    expect(edit.refusal()).toStrictEqual({ theme: 'light', problem: 'order' });
    // The card syncs a reply's snapshot before the reply settles (App.tsx `send`).
    edit.sync(480, 1200);
    spy.reply(0).resolve();
    await flush();
    expect(edit.refusal()).toStrictEqual({ theme: 'light', problem: 'order' });
    expect(edit.text('light')).toBe('21:00');
    expect(spy.sent).toHaveLength(1);
  });

  test('a time that is not a time, or equals the other start, is kept the same way', async () => {
    const { createScheduleEdit } = await import('../src/schedule/edit');
    const { edit, spy } = setup(createScheduleEdit);
    edit.type('light', '9:');
    edit.release('light');
    expect(edit.refusal()).toStrictEqual({ theme: 'light', problem: 'format' });
    expect(edit.text('light')).toBe('9:');
    expect(edit.problem('light')).toBe('format');
    edit.type('light', '17:00');
    edit.release('light');
    expect(edit.refusal()).toStrictEqual({ theme: 'light', problem: 'same' });
    expect(edit.text('light')).toBe('17:00');
    expect(spy.sent).toStrictEqual([]);
  });

  test('only the field being typed in is marked', async () => {
    const { createScheduleEdit } = await import('../src/schedule/edit');
    const { edit } = setup(createScheduleEdit);
    edit.type('light', '17:00');
    expect(edit.problem('light')).toBe('same');
    expect(edit.problem('dark')).toBeNull();
    expect(edit.at('dark')).toBe(1020);
    edit.cancel('light');
    edit.type('light', '18:00');
    expect(edit.problem('light')).toBe('order');
    expect(edit.problem('dark')).toBeNull();
  });

  test('dispose drops the refusal and ignores later edits', async () => {
    const { createScheduleEdit } = await import('../src/schedule/edit');
    const { edit, spy } = setup(createScheduleEdit);
    refuseLight(edit);
    edit.dispose();
    expect(edit.refusal()).toBeNull();
    edit.type('light', '16:00');
    edit.release('light');
    expect(spy.sent).toStrictEqual([]);
  });
});
