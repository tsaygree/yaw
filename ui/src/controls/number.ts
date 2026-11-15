// Whole numbers for the number input (DESIGN.md §9.6): only ASCII digits in range are a value, and Up and Down
// step by 1 within the range.

const DIGITS = /^\s*\d+\s*$/;

/** The whole number in `text` when it is only ASCII digits (spaces around allowed), safe and in min..max. */
export function parseWhole(text: string, min: number, max: number): number | null {
  if (!DIGITS.test(text)) return null;
  const value = Number(text);
  return Number.isSafeInteger(value) && value >= min && value <= max ? value : null;
}

/** One step from the typed digits (in range or not), or from `current` when the text isn't digits; clamped. */
export function stepWhole(text: string, current: number, delta: number, min: number, max: number): number {
  const start = DIGITS.test(text) ? Number(text) : current;
  return Math.min(max, Math.max(min, start + delta));
}
