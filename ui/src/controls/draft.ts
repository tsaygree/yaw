// The draft of a typed value (DESIGN.md §9.6, the editing feel of §4.3). Pure: no Solid, no DOM; time comes in
// through a Schedule, so tests drive it by hand.

/** How long typing must pause before a valid changed value is sent. */
export const TYPING_DELAY_MS = 300;

/** Runs `run` after `ms` milliseconds; the returned function cancels it. */
export type Schedule = (run: () => void, ms: number) => () => void;

/** The default Schedule, on the browser's timers. */
export const timerSchedule: Schedule = (run, ms) => {
  const id = setTimeout(run, ms);
  return () => clearTimeout(id);
};

export interface DraftOptions<T> {
  /** The snapshot's value at the start. */
  value: T;
  /** The value of the typed text, or null when the text is not a valid value. */
  parse(text: string): T | null;
  format(value: T): string;
  /** Whether two values are the same (default Object.is). */
  equal?(a: T, b: T): boolean;
  /** Sends a value; a returned thenable is the reply the draft waits for. */
  commit(value: T): undefined | PromiseLike<unknown>;
  /** The typing pause before a send (default TYPING_DELAY_MS); null sends on release only. */
  delayMs?: number | null;
  schedule?: Schedule;
  /** Called once after each operation or event that changed text() or invalid(). */
  onChange?(): void;
}

export interface Draft<T> {
  /** The text the field shows. */
  text(): string;
  /** Whether the shown text is a typed draft that is not a valid value. */
  invalid(): boolean;
  /** A new snapshot value. */
  sync(value: T): void;
  /** The user typed: `text` is the field's whole text. */
  input(text: string): void;
  /** The edit ends with a send of a valid changed value (Enter, or focus leaving the field). */
  release(): void;
  /** The edit ends without a send (Esc). */
  cancel(): void;
  /** Stops all work; the draft ignores everything afterwards. */
  dispose(): void;
}

type Mode = 'idle' | 'editing' | 'waiting';

// The identity of one send, and whether its reply has arrived.
interface Sent {
  settled: boolean;
}

const isThenable = (value: unknown): value is PromiseLike<unknown> =>
  (typeof value === 'object' || typeof value === 'function') &&
  value !== null &&
  typeof (value as { then?: unknown }).then === 'function';

export function createDraft<T>(options: DraftOptions<T>): Draft<T> {
  const equal = options.equal ?? Object.is;
  const delayMs = options.delayMs === undefined ? TYPING_DELAY_MS : options.delayMs;
  const schedule = options.schedule ?? timerSchedule;

  let snapshot = options.value;
  let mode: Mode = 'idle';
  let typed = '';
  // While editing or waiting: the value a send is compared with (the value shown at the start of the edit, then
  // the last value sent). While waiting, the field shows it.
  let comparison = options.value;
  let cancelWait: (() => void) | null = null;
  let latest: Sent | null = null;
  let disposed = false;

  const text = () => {
    if (mode === 'editing') return typed;
    return options.format(mode === 'waiting' ? comparison : snapshot);
  };
  const invalid = () => mode === 'editing' && options.parse(typed) === null;

  // Runs a change of state and notifies once when the shown text or its invalid mark changed.
  const change = (run: () => void) => {
    const before = text();
    const wasInvalid = invalid();
    run();
    if (!disposed && (text() !== before || invalid() !== wasInvalid)) options.onChange?.();
  };

  const stopWait = () => {
    cancelWait?.();
    cancelWait = null;
  };

  const settle = (sent: Sent) => {
    if (disposed || sent !== latest) return;
    sent.settled = true;
    if (mode === 'waiting')
      change(() => {
        mode = 'idle';
      });
  };

  // Sends the typed value when it is valid and differs from the comparison value.
  const send = () => {
    const value = options.parse(typed);
    if (value === null || equal(value, comparison)) return;
    comparison = value;
    const sent: Sent = { settled: false };
    latest = sent;
    const reply: unknown = options.commit(value);
    if (isThenable(reply))
      reply.then(
        () => settle(sent),
        () => settle(sent),
      );
    else sent.settled = true;
  };

  const endEdit = () => {
    mode = latest !== null && !latest.settled ? 'waiting' : 'idle';
  };

  return {
    text,
    invalid,
    sync(value) {
      if (disposed) return;
      change(() => {
        snapshot = value;
      });
    },
    input(value) {
      if (disposed) return;
      change(() => {
        if (mode === 'idle') comparison = snapshot;
        mode = 'editing';
        typed = value;
        stopWait();
        if (delayMs === null) return;
        const cancel = schedule(() => {
          if (disposed || cancelWait !== cancel) return;
          cancelWait = null;
          change(send);
        }, delayMs);
        cancelWait = cancel;
      });
    },
    release() {
      if (disposed || mode !== 'editing') return;
      change(() => {
        stopWait();
        send();
        endEdit();
      });
    },
    cancel() {
      if (disposed || mode !== 'editing') return;
      change(() => {
        stopWait();
        endEdit();
      });
    },
    dispose() {
      stopWait();
      disposed = true;
    },
  };
}
