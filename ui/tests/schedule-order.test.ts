// Light starts before Dark (DESIGN.md §6.1, §9.1): a typed start that would put Dark at or before Light is refused
// like an equal start, and typed minutes stay exact. The check, the line between the fields, and the edit model
// against a send spy. Pure: no Solid, no DOM.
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

describe('schedule edit: Light starts before Dark', () => {
  test('checkTypedStart refuses a Light start at or after Dark', async () => {
    const { checkTypedStart } = await import('../src/schedule/time');
    expect(checkTypedStart('light', '16:59', 1020)).toStrictEqual({ minutes: 1019 });
    expect(checkTypedStart('light', '17:01', 1020)).toStrictEqual({ problem: 'order' });
    expect(checkTypedStart('light', '23:59', 1020)).toStrictEqual({ problem: 'order' });
    expect(checkTypedStart('light', '17:00', 1020)).toStrictEqual({ problem: 'same' });
    expect(checkTypedStart('light', '0:00', 1020)).toStrictEqual({ minutes: 0 });
    expect(checkTypedStart('light', 'x', 1020)).toStrictEqual({ problem: 'format' });
  });

  test('checkTypedStart refuses a Dark start at or before Light', async () => {
    const { checkTypedStart } = await import('../src/schedule/time');
    expect(checkTypedStart('dark', '08:01', 480)).toStrictEqual({ minutes: 481 });
    expect(checkTypedStart('dark', '07:59', 480)).toStrictEqual({ problem: 'order' });
    expect(checkTypedStart('dark', '00:00', 480)).toStrictEqual({ problem: 'order' });
    expect(checkTypedStart('dark', '08:00', 480)).toStrictEqual({ problem: 'same' });
    expect(checkTypedStart('dark', '00:00', 160)).toStrictEqual({ problem: 'order' });
    expect(checkTypedStart('dark', '23:59', 1438)).toStrictEqual({ minutes: 1439 });
  });

  test('provides the order text and the line between the fields', async () => {
    const { HINT_TEXT, PROBLEM_TEXT, hint } = await import('../src/schedule/time');
    expect(PROBLEM_TEXT.order).toBe('Light must start before dark');
    expect(HINT_TEXT).toBe('Drag the handles or type a time');
    expect(hint(null)).toStrictEqual({ text: HINT_TEXT, warn: false });
    for (const problem of ['format', 'same', 'order'] as const) {
      expect(hint({ problem }), problem).toStrictEqual({ text: PROBLEM_TEXT[problem], warn: true });
    }
  });

  test("refuses the maintainer's Dark 00:00 with Light 02:40", async () => {
    const { createScheduleEdit } = await import('../src/schedule/edit');
    const { edit, spy } = setup(createScheduleEdit, 160, 1020);
    edit.type('dark', '00:00');
    expect(edit.problem('dark')).toBe('order');
    expect(edit.at('dark')).toBe(1020);
    edit.release('dark');
    expect(spy.sent).toStrictEqual([]);
    expect(edit.text('dark')).toBe('00:00');
    expect(edit.problem('dark')).toBe('order');
  });

  test('refuses a typed Light after Dark and a typed Dark before Light, and keeps typed minutes exact', async () => {
    const { createScheduleEdit } = await import('../src/schedule/edit');

    const late = setup(createScheduleEdit);
    late.edit.type('light', '18:00');
    expect(late.edit.problem('light')).toBe('order');
    late.edit.release('light');
    expect(late.spy.sent).toStrictEqual([]);

    const early = setup(createScheduleEdit);
    early.edit.type('dark', '07:00');
    expect(early.edit.problem('dark')).toBe('order');
    early.edit.release('dark');
    expect(early.spy.sent).toStrictEqual([]);

    const exact = setup(createScheduleEdit);
    exact.edit.type('light', '16:59');
    exact.edit.release('light');
    expect(exact.spy.sent).toStrictEqual([schedule('16:59', '17:00')]);
  });

  test('from a Dark-first snapshot, which the core no longer gives, typing can only put Light first', async () => {
    const { createScheduleEdit } = await import('../src/schedule/edit');
    const { edit, spy } = setup(createScheduleEdit, 1140, 420);
    edit.type('light', '20:00');
    expect(edit.problem('light')).toBe('order');
    edit.release('light');
    expect(spy.sent).toStrictEqual([]);
    edit.cancel('light');
    edit.type('light', '06:00');
    edit.release('light');
    expect(spy.sent).toStrictEqual([schedule('06:00', '07:00')]);
  });
});
