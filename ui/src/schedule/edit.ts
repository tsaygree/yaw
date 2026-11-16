import type { Command } from '../contract/generated/Command';
import type { Theme } from '../contract/generated/Theme';
import { createDraft, type Draft } from '../controls/draft';
import { checkStart, formatTime, parseTime } from './time';

export function createScheduleEdit(options: {
  light: number;
  dark: number;
  send(command: Extract<Command, { type: 'setSchedule' }>): PromiseLike<unknown>;
  onChange?(): void;
}) {
  const snapshot = { light: options.light, dark: options.dark };
  let active: Theme | null = null;
  let disposed = false;
  const notify = () => {
    if (!disposed) options.onChange?.();
  };
  const other = (theme: Theme): Theme => (theme === 'light' ? 'dark' : 'light');
  const displayed = (theme: Theme): number => parseTime(drafts[theme].text()) ?? snapshot[theme];
  const make = (theme: Theme): Draft<number> =>
    createDraft({
      value: snapshot[theme],
      format: formatTime,
      parse(text) {
        const checked = checkStart(text, displayed(other(theme)));
        return 'minutes' in checked ? checked.minutes : null;
      },
      delayMs: null,
      commit(value) {
        const times = { [theme]: value, [other(theme)]: displayed(other(theme)) };
        return options.send({
          type: 'setSchedule',
          lightStart: formatTime(times.light ?? snapshot.light),
          darkStart: formatTime(times.dark ?? snapshot.dark),
        });
      },
      onChange: notify,
    });
  const drafts = { light: make('light'), dark: make('dark') };
  const at = (theme: Theme) => {
    const checked = checkStart(drafts[theme].text(), displayed(other(theme)));
    return 'minutes' in checked ? checked.minutes : snapshot[theme];
  };
  return {
    text: (theme: Theme) => drafts[theme].text(),
    problem(theme: Theme) {
      const checked = checkStart(drafts[theme].text(), displayed(other(theme)));
      return 'problem' in checked ? checked.problem : null;
    },
    at,
    type(theme: Theme, text: string) {
      if (!disposed && active === null) {
        drafts[theme].input(text);
        notify();
      }
    },
    release(theme: Theme) {
      if (!disposed && active === null) {
        drafts[theme].release();
        notify();
      }
    },
    cancel(theme: Theme) {
      if (!disposed && active === null) {
        drafts[theme].cancel();
        notify();
      }
    },
    beginDrag(theme: Theme) {
      if (disposed || active !== null) return;
      drafts.light.release();
      drafts.dark.release();
      active = theme;
      drafts[theme].input(formatTime(at(theme)));
      notify();
    },
    drag(minutes: number | null) {
      if (
        disposed ||
        active === null ||
        minutes === null ||
        minutes === displayed(other(active)) ||
        minutes === at(active)
      )
        return;
      drafts[active].input(formatTime(minutes));
      notify();
    },
    endDrag() {
      if (disposed || active === null) return;
      drafts[active].release();
      active = null;
      notify();
    },
    cancelDrag() {
      if (disposed || active === null) return;
      drafts[active].cancel();
      active = null;
      notify();
    },
    dragging: () => active,
    sync(light: number, dark: number) {
      if (disposed) return;
      snapshot.light = light;
      snapshot.dark = dark;
      drafts.light.sync(light);
      drafts.dark.sync(dark);
      notify();
    },
    dispose() {
      if (disposed) return;
      disposed = true;
      drafts.light.dispose();
      drafts.dark.dispose();
      active = null;
    },
  };
}

export type ScheduleEdit = ReturnType<typeof createScheduleEdit>;
