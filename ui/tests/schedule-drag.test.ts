// The schedule card's drags (DESIGN.md §9.1): a dragged handle keeps the order of the two starts on the bar and
// stops a gap before the other start, in five-minute steps; a pressed handle that can't move hands the drag to the
// other one. Replies never settle, so a sent time stays shown. Pure: no Solid, no DOM.
import { describe, expect, test } from 'vitest';
import type { Command } from '../src/contract/generated/Command';
import type { Theme } from '../src/contract/generated/Theme';
import type { ScheduleEdit } from '../src/schedule/edit';

// A schedule edit at the given starts, recording every command; no reply ever settles.
const setup = async (light: number, dark: number) => {
  const { createScheduleEdit } = await import('../src/schedule/edit');
  const sent: Command[] = [];
  const send = (command: Command): Promise<unknown> => {
    sent.push(command);
    return new Promise<unknown>(() => {});
  };
  const edit = createScheduleEdit({ light, dark, send });
  return { edit, sent };
};

// What the card shows for one theme: the field text and where the handle is.
const shown = (edit: ScheduleEdit, theme: Theme) => ({ text: edit.text(theme), at: edit.at(theme) });

const schedule = (lightStart: string, darkStart: string): Command => ({
  type: 'setSchedule',
  lightStart,
  darkStart,
});

describe('schedule edit: drags keep the order and a gap', () => {
  test('stops a dragged moon before the sun instead of passing it', async () => {
    const { edit, sent } = await setup(690, 1140);
    edit.beginDrag('dark', 30);
    expect(edit.dragging()).toBe('dark');
    edit.drag(585);
    expect(shown(edit, 'dark')).toStrictEqual({ text: '12:00', at: 720 });
    edit.endDrag();
    expect(sent).toStrictEqual([schedule('11:30', '12:00')]);
  });

  test('stops a dragged sun before the moon', async () => {
    const { edit } = await setup(480, 1020);
    edit.beginDrag('light', 35);
    edit.drag(1435);
    expect(shown(edit, 'light')).toStrictEqual({ text: '16:25', at: 985 });
  });

  test('sends no drag from a Dark-first snapshot, which the core no longer gives', async () => {
    const { edit, sent } = await setup(1140, 420);
    edit.beginDrag('dark', 30);
    edit.drag(1435);
    edit.endDrag();
    expect(sent).toStrictEqual([]);
    expect(shown(edit, 'dark')).toStrictEqual({ text: '07:00', at: 420 });
    edit.beginDrag('light', 30);
    edit.drag(0);
    edit.endDrag();
    expect(sent).toStrictEqual([]);
    expect(shown(edit, 'light')).toStrictEqual({ text: '19:00', at: 1140 });
    // The way out: a typed Light-first time.
    edit.type('light', '06:00');
    edit.release('light');
    expect(sent).toStrictEqual([schedule('06:00', '07:00')]);
  });

  test('leaves both handles a gap apart when dragged to the right end', async () => {
    const { edit, sent } = await setup(420, 1140);
    edit.beginDrag('dark', 50);
    edit.drag(1435);
    edit.endDrag();
    edit.beginDrag('light', 50);
    edit.drag(1435);
    edit.endDrag();
    expect(shown(edit, 'light')).toStrictEqual({ text: '23:05', at: 1385 });
    expect(shown(edit, 'dark')).toStrictEqual({ text: '23:55', at: 1435 });
    expect(sent).toStrictEqual([schedule('07:00', '23:55'), schedule('23:05', '23:55')]);
  });

  test('leaves both handles a gap apart when dragged to the left end', async () => {
    const { edit, sent } = await setup(420, 1140);
    edit.beginDrag('light', 50);
    edit.drag(0);
    edit.endDrag();
    edit.beginDrag('dark', 50);
    edit.drag(0);
    edit.endDrag();
    expect(shown(edit, 'light')).toStrictEqual({ text: '00:00', at: 0 });
    expect(shown(edit, 'dark')).toStrictEqual({ text: '00:50', at: 50 });
    expect(sent).toStrictEqual([schedule('00:00', '19:00'), schedule('00:00', '00:50')]);
  });

  test('stops on the five-minute grid next to a typed start', async () => {
    const { edit } = await setup(423, 1020);
    edit.beginDrag('dark', 30);
    edit.drag(0);
    expect(shown(edit, 'dark')).toStrictEqual({ text: '07:35', at: 455 });
  });

  test('lets a handle closer than the gap move away but not closer', async () => {
    const { edit } = await setup(720, 721);
    edit.beginDrag('dark', 30);
    expect(edit.dragging()).toBe('dark');
    edit.drag(720);
    expect(shown(edit, 'dark')).toStrictEqual({ text: '12:01', at: 721 });
    edit.drag(800);
    expect(shown(edit, 'dark')).toStrictEqual({ text: '13:20', at: 800 });
    edit.drag(700);
    expect(shown(edit, 'dark')).toStrictEqual({ text: '12:30', at: 750 });
  });

  test('drags the sun when the pressed moon is stuck at the right end', async () => {
    const { edit, sent } = await setup(1434, 1435);
    edit.beginDrag('dark', 30);
    expect(edit.dragging()).toBe('light');
    edit.drag(1000);
    expect(shown(edit, 'light')).toStrictEqual({ text: '16:40', at: 1000 });
    expect(shown(edit, 'dark')).toStrictEqual({ text: '23:55', at: 1435 });
    edit.endDrag();
    expect(sent).toStrictEqual([schedule('16:40', '23:55')]);
  });

  test('drags the moon when the pressed sun is stuck at the left end', async () => {
    const { edit } = await setup(0, 1);
    edit.beginDrag('light', 30);
    expect(edit.dragging()).toBe('dark');
    edit.drag(300);
    expect(shown(edit, 'dark')).toStrictEqual({ text: '05:00', at: 300 });
    expect(shown(edit, 'light')).toStrictEqual({ text: '00:00', at: 0 });
  });

  test('never moves a typed start past the last step over a close other start', async () => {
    const { edit } = await setup(1437, 1439);
    edit.beginDrag('dark');
    expect(edit.dragging()).toBe('light');
    edit.drag(1435);
    expect(shown(edit, 'light')).toStrictEqual({ text: '23:55', at: 1435 });
    expect(shown(edit, 'dark')).toStrictEqual({ text: '23:59', at: 1439 });
  });

  test('keeps the pressed handle and sends nothing when neither can move', async () => {
    const { edit, sent } = await setup(0, 1435);
    edit.beginDrag('dark', 1440);
    expect(edit.dragging()).toBe('dark');
    edit.drag(700);
    expect(shown(edit, 'dark')).toStrictEqual({ text: '23:55', at: 1435 });
    expect(shown(edit, 'light')).toStrictEqual({ text: '00:00', at: 0 });
    edit.endDrag();
    expect(sent).toStrictEqual([]);
    expect(edit.dragging()).toBeNull();
  });

  test('treats a missing or unusable gap as one step', async () => {
    for (const gap of [undefined, 0, -1, 3, Number.NaN, Number.POSITIVE_INFINITY]) {
      const { edit } = await setup(480, 1020);
      if (gap === undefined) edit.beginDrag('light');
      else edit.beginDrag('light', gap);
      edit.drag(1020);
      expect(shown(edit, 'light'), String(gap)).toStrictEqual({ text: '16:55', at: 1015 });
    }
  });
});
