import type { TimeOfDay } from '../contract/generated/TimeOfDay';

export const PROBLEM_TEXT = {
  format: 'Use HH:MM, for example 08:00',
  same: "Light and dark can't start at the same time",
};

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
