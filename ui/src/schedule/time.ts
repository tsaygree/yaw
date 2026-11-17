import type { Theme } from '../contract/generated/Theme';
import type { TimeOfDay } from '../contract/generated/TimeOfDay';

export const PROBLEM_TEXT = {
  format: 'Use HH:MM, for example 08:00',
  same: "Light and dark can't start at the same time",
  order: 'Light must start before dark',
};

/** Why a typed start time is refused. */
export type Problem = keyof typeof PROBLEM_TEXT;

/** What the line between the two fields says when no typed time is refused. */
export const HINT_TEXT = 'Drag the handles or type a time';

export function parseTime(text: string): number | null {
  const match = /^([0-9]{1,2})[:.]?([0-9]{2})$/.exec(text.trim());
  if (!match) return null;
  const hours = Number(match[1]);
  const minutes = Number(match[2]);
  return hours < 24 && minutes < 60 ? hours * 60 + minutes : null;
}

export function formatTime(minutes: number): TimeOfDay {
  return `${String(Math.floor(minutes / 60)).padStart(2, '0')}:${String(minutes % 60).padStart(2, '0')}`;
}

export function checkStart(text: string, other: number) {
  const minutes = parseTime(text);
  if (minutes === null) return { problem: 'format' } as const;
  if (minutes === other) return { problem: 'same' } as const;
  return { minutes };
}

/** A typed start of `theme` against the other start: a time, not the other start, and Light before Dark (§6.1). */
export function checkTypedStart(theme: Theme, text: string, other: number) {
  const checked = checkStart(text, other);
  if (!('minutes' in checked)) return checked;
  const lightFirst = theme === 'light' ? checked.minutes < other : other < checked.minutes;
  return lightFirst ? checked : ({ problem: 'order' } as const);
}

/** The line between the two fields: the hint, or why a typed time was refused. */
export function hint(refusal: { problem: Problem } | null): { text: string; warn: boolean } {
  return refusal === null
    ? { text: HINT_TEXT, warn: false }
    : { text: PROBLEM_TEXT[refusal.problem], warn: true };
}
