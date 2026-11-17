import type { Command } from '../contract/generated/Command';
import type { Theme } from '../contract/generated/Theme';
import { createDraft, type Draft } from '../controls/draft';
import { checkTypedStart, formatTime, type Problem, parseTime } from './time';

export function createScheduleEdit(options: {
  light: number;
  dark: number;
  send(command: Extract<Command, { type: 'setSchedule' }>): PromiseLike<unknown>;
  onChange?(): void;
}) {
  const snapshot = { light: options.light, dark: options.dark };
  let active: Theme | null = null;
  let dragGapMinutes = 5;
  let disposed = false;
  // A typed time refused on release: the field keeps showing it, marked, until the user types, presses Esc there or
  // drags, or the schedule changes. Its draft is back to the shown time, so nothing refused is ever sent.
  let held: { theme: Theme; text: string; problem: Problem } | null = null;
  const drop = () => {
    held = null;
  };
  const notify = () => {
    if (!disposed) options.onChange?.();
  };
  const other = (theme: Theme): Theme => (theme === 'light' ? 'dark' : 'light');
  const displayed = (theme: Theme): number => parseTime(drafts[theme].text()) ?? snapshot[theme];
  const check = (theme: Theme, text: string) => checkTypedStart(theme, text, displayed(other(theme)));
  const make = (theme: Theme): Draft<number> =>
    createDraft({
      value: snapshot[theme],
      format: formatTime,
      parse(text) {
        const checked = check(theme, text);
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
    const checked = check(theme, drafts[theme].text());
    return 'minutes' in checked ? checked.minutes : snapshot[theme];
  };
  const floorStep = (minutes: number) => Math.floor(minutes / 5) * 5;
  const ceilStep = (minutes: number) => Math.ceil(minutes / 5) * 5;
  /**
   * The time a drag of `theme` to `minutes` would set: never past the other start, and never closer to it than the
   * gap (a handle that is already closer may only move away).
   */
  const target = (theme: Theme, minutes: number): number => {
    const cur = at(theme);
    const otherStart = displayed(other(theme));
    return cur < otherStart
      ? Math.min(minutes, Math.max(cur, floorStep(otherStart - dragGapMinutes)))
      : Math.max(minutes, Math.min(cur, ceilStep(otherStart + dragGapMinutes)));
  };
  /** A handle can move when the pointer at either end of the bar (0 or the last step, 1435) would move it. */
  const canMove = (theme: Theme): boolean =>
    target(theme, 0) !== at(theme) || target(theme, 1435) !== at(theme);
  return {
    text: (theme: Theme) => (held?.theme === theme ? held.text : drafts[theme].text()),
    problem(theme: Theme): Problem | null {
      if (held?.theme === theme) return held.problem;
      if (!drafts[theme].invalid()) return null;
      const checked = check(theme, drafts[theme].text());
      return 'problem' in checked ? checked.problem : null;
    },
    /** The typed time refused on release, if the field still shows it. */
    refusal(): { theme: Theme; problem: Problem } | null {
      return held === null ? null : { theme: held.theme, problem: held.problem };
    },
    at,
    type(theme: Theme, text: string) {
      if (!disposed && active === null) {
        drop();
        drafts[theme].input(text);
        notify();
      }
    },
    release(theme: Theme) {
      if (!disposed && active === null) {
        const checked = drafts[theme].invalid() ? check(theme, drafts[theme].text()) : null;
        if (checked !== null && 'problem' in checked) {
          held = { theme, text: drafts[theme].text(), problem: checked.problem };
          drafts[theme].cancel();
        } else {
          drafts[theme].release();
        }
        notify();
      }
    },
    cancel(theme: Theme) {
      if (!disposed && active === null) {
        if (held?.theme === theme) drop();
        drafts[theme].cancel();
        notify();
      }
    },
    /** Starts a drag; `gap` is the least distance in minutes from the other start, usually `dragGap(width)`. */
    beginDrag(theme: Theme, gap = 5) {
      if (disposed || active !== null) return;
      drop();
      drafts.light.release();
      drafts.dark.release();
      dragGapMinutes = Number.isFinite(gap) && gap > 5 ? gap : 5;
      // The pressed handle is dragged unless it can't move and the other one can, as with two typed starts close
      // together at an end.
      const chosen = canMove(theme) || !canMove(other(theme)) ? theme : other(theme);
      active = chosen;
      drafts[chosen].input(formatTime(at(chosen)));
      notify();
    },
    drag(minutes: number | null) {
      if (disposed || active === null || minutes === null) return;
      const next = target(active, minutes);
      if (next === at(active)) return;
      drafts[active].input(formatTime(next));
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
      // A refusal stands while the schedule is the one the card showed (a reply to an earlier send, or a snapshot that
      // changes nothing); any other schedule drops it.
      if (light !== displayed('light') || dark !== displayed('dark')) drop();
      snapshot.light = light;
      snapshot.dark = dark;
      drafts.light.sync(light);
      drafts.dark.sync(dark);
      notify();
    },
    dispose() {
      if (disposed) return;
      disposed = true;
      drop();
      drafts.light.dispose();
      drafts.dark.dispose();
      active = null;
    },
  };
}

export type ScheduleEdit = ReturnType<typeof createScheduleEdit>;
