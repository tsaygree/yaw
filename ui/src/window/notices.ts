// The notification bar's state (DESIGN.md §9.1). Pure: no Solid, no DOM; time comes in through a Schedule.
import { type Schedule, timerSchedule } from '../controls/draft';

/** How long a notice stays when nothing holds it. */
export const NOTICE_MS = 9000;

/** What keeps a notice open: the pointer over the bar, or focus in it. */
export type Hold = 'pointer' | 'focus';

export interface Notice {
  readonly text: string;
  /** Whether the bar offers Undo. */
  readonly undo: boolean;
}

export interface NoticeBarOptions {
  schedule?: Schedule;
  /** Called once after each change of the current notice. */
  onChange?: () => void;
}

export interface NoticeBar {
  current(): Notice | null;
  /** Replaces the current notice. */
  show(text: string, undo?: () => void): void;
  close(): void;
  /** Closes the bar, then runs the notice's undo function. */
  undo(): void;
  hold(reason: Hold): void;
  /** Ends a hold; when the last one ends, the notice gets its full time again. */
  release(reason: Hold): void;
  /** Stops all work; the bar ignores everything afterwards. */
  dispose(): void;
}

export function createNoticeBar(options: NoticeBarOptions = {}): NoticeBar {
  const schedule = options.schedule ?? timerSchedule;
  let shown: { text: string; undo: (() => void) | undefined } | null = null;
  let cancelTimer: (() => void) | null = null;
  const holds = new Set<Hold>();
  let disposed = false;

  const stopTimer = () => {
    cancelTimer?.();
    cancelTimer = null;
  };
  const startTimer = () => {
    cancelTimer = schedule(() => {
      cancelTimer = null;
      close();
    }, NOTICE_MS);
  };
  const close = () => {
    if (disposed || shown === null) return;
    shown = null;
    stopTimer();
    holds.clear();
    options.onChange?.();
  };

  return {
    current: () => (shown === null ? null : { text: shown.text, undo: shown.undo !== undefined }),
    show(text, undo) {
      if (disposed) return;
      shown = { text, undo };
      stopTimer();
      if (holds.size === 0) startTimer();
      options.onChange?.();
    },
    close,
    undo() {
      const run = shown?.undo;
      if (disposed || run === undefined) return;
      close();
      run();
    },
    hold(reason) {
      if (disposed || shown === null) return;
      holds.add(reason);
      stopTimer();
    },
    release(reason) {
      if (disposed || !holds.delete(reason)) return;
      if (holds.size === 0 && shown !== null) startTimer();
    },
    dispose() {
      stopTimer();
      shown = null;
      holds.clear();
      disposed = true;
    },
  };
}
