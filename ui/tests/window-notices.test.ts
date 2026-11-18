// The notification bar of the settings window (DESIGN.md §9.1): a new notice replaces the bar, × closes it, Undo
// closes it and then runs once, and the bar closes by itself after 9 s, but not while the pointer is over it or
// focus is in it; after the last hold the full 9 s start again. Time is a hand clock, so no test sleeps; the module
// is pure (no Solid, no DOM) and is imported inside each test.
import { describe, expect, test, vi } from 'vitest';

interface Timer {
  run: () => void;
  ms: number;
  cancelled: boolean;
  fired: boolean;
}

// A hand clock: every scheduled run is kept; active() are those neither cancelled nor fired.
const clock = () => {
  const timers: Timer[] = [];
  const schedule = (run: () => void, ms: number) => {
    const timer: Timer = { run, ms, cancelled: false, fired: false };
    timers.push(timer);
    return () => {
      timer.cancelled = true;
    };
  };
  const active = () => timers.filter((timer) => !timer.cancelled && !timer.fired);
  let count = 0;
  const onChange = () => {
    count += 1;
  };
  return { schedule, timers, active, onChange, changes: () => count };
};

const fire = (timer: Timer | undefined) => {
  if (timer === undefined) throw new Error('no timer to fire');
  timer.fired = true;
  timer.run();
};

describe('notification bar', () => {
  test('NOTICE_MS is nine seconds', async () => {
    const { NOTICE_MS } = await import('../src/window/notices');
    expect(NOTICE_MS).toBe(9000);
  });

  test('a notice shows until its time runs out', async () => {
    const { createNoticeBar } = await import('../src/window/notices');
    const c = clock();
    const bar = createNoticeBar({ schedule: c.schedule, onChange: c.onChange });
    expect(bar.current()).toBeNull();
    bar.show('Saved.');
    expect(bar.current()).toStrictEqual({ text: 'Saved.', undo: false });
    expect(c.changes()).toBe(1);
    expect(c.active().map((timer) => timer.ms)).toStrictEqual([9000]);
    fire(c.active()[0]);
    expect(bar.current()).toBeNull();
    expect(c.changes()).toBe(2);
    expect(c.active()).toStrictEqual([]);
  });

  test('a new notice replaces the current one and restarts the time', async () => {
    const { createNoticeBar } = await import('../src/window/notices');
    const c = clock();
    const bar = createNoticeBar({ schedule: c.schedule, onChange: c.onChange });
    bar.show('A');
    bar.show('B');
    expect(bar.current()).toStrictEqual({ text: 'B', undo: false });
    expect(c.timers[0]?.cancelled).toBe(true);
    expect(c.active().map((timer) => timer.ms)).toStrictEqual([9000]);
    expect(c.changes()).toBe(2);
    fire(c.active()[0]);
    expect(bar.current()).toBeNull();
    expect(c.changes()).toBe(3);
  });

  test('close removes the notice at once', async () => {
    const { createNoticeBar } = await import('../src/window/notices');
    const c = clock();
    const bar = createNoticeBar({ schedule: c.schedule, onChange: c.onChange });
    bar.show('A');
    bar.close();
    expect(bar.current()).toBeNull();
    expect(c.timers[0]?.cancelled).toBe(true);
    expect(c.changes()).toBe(2);
    bar.close();
    expect(c.changes()).toBe(2);
    expect(c.timers).toHaveLength(1);
  });

  test('a held notice stays and gets the full time after the last release', async () => {
    const { createNoticeBar } = await import('../src/window/notices');
    const c = clock();
    const bar = createNoticeBar({ schedule: c.schedule, onChange: c.onChange });
    bar.show('A');
    bar.hold('pointer');
    expect(c.timers[0]?.cancelled).toBe(true);
    expect(c.active()).toStrictEqual([]);
    bar.hold('focus');
    bar.release('pointer');
    expect(c.active()).toStrictEqual([]);
    bar.release('focus');
    expect(c.timers).toHaveLength(2);
    expect(c.active()).toStrictEqual([c.timers[1]]);
    expect(c.active().map((timer) => timer.ms)).toStrictEqual([9000]);
    expect(bar.current()).toStrictEqual({ text: 'A', undo: false });
    expect(c.changes()).toBe(1);
    fire(c.active()[0]);
    expect(bar.current()).toBeNull();
  });

  test("releasing a reason that isn't held changes nothing", async () => {
    const { createNoticeBar } = await import('../src/window/notices');
    const c = clock();
    const bar = createNoticeBar({ schedule: c.schedule, onChange: c.onChange });
    bar.show('A');
    bar.release('pointer');
    expect(c.timers).toHaveLength(1);
    expect(c.timers[0]?.cancelled).toBe(false);
    expect(c.active()).toStrictEqual([c.timers[0]]);
    expect(c.changes()).toBe(1);
  });

  test('holding without a notice is ignored', async () => {
    const { createNoticeBar } = await import('../src/window/notices');
    const c = clock();
    const bar = createNoticeBar({ schedule: c.schedule, onChange: c.onChange });
    bar.hold('pointer');
    bar.show('A');
    expect(c.active().map((timer) => timer.ms)).toStrictEqual([9000]);
  });

  test('a new notice while held waits for the release', async () => {
    const { createNoticeBar } = await import('../src/window/notices');
    const c = clock();
    const bar = createNoticeBar({ schedule: c.schedule, onChange: c.onChange });
    bar.show('A');
    bar.hold('pointer');
    bar.show('B');
    expect(bar.current()).toStrictEqual({ text: 'B', undo: false });
    expect(c.active()).toStrictEqual([]);
    bar.release('pointer');
    expect(c.active().map((timer) => timer.ms)).toStrictEqual([9000]);
  });

  test('closing ends the holds', async () => {
    const { createNoticeBar } = await import('../src/window/notices');
    {
      const c = clock();
      const bar = createNoticeBar({ schedule: c.schedule, onChange: c.onChange });
      bar.show('A');
      bar.hold('pointer');
      bar.close();
      bar.show('B');
      expect(c.active(), 'close').toHaveLength(1);
    }
    {
      const c = clock();
      const bar = createNoticeBar({ schedule: c.schedule, onChange: c.onChange });
      bar.show('A', () => {});
      bar.hold('focus');
      bar.undo();
      bar.show('B');
      expect(c.active(), 'undo').toHaveLength(1);
    }
  });

  test('Undo closes the bar, then runs once', async () => {
    const { createNoticeBar } = await import('../src/window/notices');
    const c = clock();
    const bar = createNoticeBar({ schedule: c.schedule, onChange: c.onChange });
    const seen: unknown[] = [];
    bar.show('Removed.', () => seen.push(bar.current()));
    expect(bar.current()).toStrictEqual({ text: 'Removed.', undo: true });
    bar.undo();
    expect(seen).toStrictEqual([null]);
    expect(bar.current()).toBeNull();
    expect(c.timers[0]?.cancelled).toBe(true);
    expect(c.changes()).toBe(2);
    bar.undo();
    expect(seen).toHaveLength(1);
    expect(c.changes()).toBe(2);
  });

  test('an undo that shows a new notice keeps it', async () => {
    const { createNoticeBar } = await import('../src/window/notices');
    const c = clock();
    const bar = createNoticeBar({ schedule: c.schedule, onChange: c.onChange });
    bar.show('A', () => bar.show('B'));
    bar.undo();
    expect(bar.current()).toStrictEqual({ text: 'B', undo: false });
    expect(c.active().map((timer) => timer.ms)).toStrictEqual([9000]);
    expect(c.changes()).toBe(3);
  });

  test('undo without an undo function changes nothing', async () => {
    const { createNoticeBar } = await import('../src/window/notices');
    const c = clock();
    const bar = createNoticeBar({ schedule: c.schedule, onChange: c.onChange });
    bar.undo();
    expect(c.changes()).toBe(0);
    bar.show('A');
    bar.undo();
    expect(bar.current()).toStrictEqual({ text: 'A', undo: false });
    expect(c.active()).toStrictEqual([c.timers[0]]);
    expect(c.changes()).toBe(1);
  });

  test('dispose stops everything', async () => {
    const { createNoticeBar } = await import('../src/window/notices');
    const c = clock();
    const bar = createNoticeBar({ schedule: c.schedule, onChange: c.onChange });
    bar.show('A');
    bar.dispose();
    expect(c.timers[0]?.cancelled).toBe(true);
    expect(bar.current()).toBeNull();
    expect(c.changes()).toBe(1);
    expect(() => {
      bar.show('B');
      bar.close();
      bar.undo();
      bar.hold('pointer');
      bar.release('pointer');
      bar.dispose();
    }).not.toThrow();
    expect(bar.current()).toBeNull();
    expect(c.timers).toHaveLength(1);
    expect(c.changes()).toBe(1);
  });

  test('the default schedule uses the browser timers', async () => {
    const { createNoticeBar } = await import('../src/window/notices');
    vi.useFakeTimers();
    try {
      const bar = createNoticeBar();
      bar.show('A');
      vi.advanceTimersByTime(8999);
      expect(bar.current()).toStrictEqual({ text: 'A', undo: false });
      vi.advanceTimersByTime(1);
      expect(bar.current()).toBeNull();
      bar.dispose();
    } finally {
      vi.useRealTimers();
    }
  });
});
