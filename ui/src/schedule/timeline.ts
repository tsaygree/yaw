export const percentOf = (minutes: number): string => `${((minutes / 1440) * 100).toFixed(3)}%`;

export function lightSegments(light: number, dark: number): { from: number; to: number }[] {
  return (
    light < dark
      ? [{ from: light, to: dark }]
      : [
          { from: light, to: 1440 },
          { from: 0, to: dark },
        ]
  ).filter((segment) => segment.from !== segment.to);
}

export const TICKS: readonly { minutes: number; label: string }[] = Array.from({ length: 9 }, (_, index) => ({
  minutes: index * 180,
  label: String(index * 3).padStart(2, '0'),
}));

export function pointerMinutes(x: number, left: number, width: number): number | null {
  if (!Number.isFinite(width) || width <= 0) return null;
  return Math.max(0, Math.min(1435, Math.round((((x - left) / width) * 1440) / 5) * 5));
}

/** The least distance between two dragged handles, in px: a handle's disc is 28 px wide, plus 4 px of air. */
export const HANDLE_GAP_PX = 32;
/** Room for one "HH:MM" handle label, in px (29.9 px at 12 px semibold tabular figures), with margin for a fallback font. */
export const LABEL_WIDTH_PX = 34;
/** The least space between the two handle labels, in px. */
export const LABEL_SPACE_PX = 6;
/** How far a label may reach past either end of the bar, in px: as far as a handle's disc (the timeline's side margin). */
export const LABEL_OVERHANG_PX = 14;

const usableWidth = (width: number): boolean => Number.isFinite(width) && width > 0;

/** Minutes a dragged handle keeps from the other start on a bar `width` px wide: HANDLE_GAP_PX in whole 5-minute steps, at least one step. */
export function dragGap(width: number): number {
  if (!usableWidth(width)) return 5;
  return Math.max(5, Math.ceil((HANDLE_GAP_PX * 1440) / width / 5) * 5);
}

/**
 * Where each handle's label goes: its x offset in px from its handle. Labels stay centered on their handles unless
 * the two would overlap, then they move apart in time order, and at the ends they reach no further past the bar than
 * a handle.
 */
export function labelOffsets(light: number, dark: number, width: number): { light: number; dark: number } {
  if (!usableWidth(width)) return { light: 0, dark: 0 };
  const half = LABEL_WIDTH_PX / 2;
  const lo = half - LABEL_OVERHANG_PX;
  const hi = width - half + LABEL_OVERHANG_PX;
  const clampCenter = (center: number): number => (lo > hi ? width / 2 : Math.max(lo, Math.min(hi, center)));
  const lightPosition = (light * width) / 1440;
  const darkPosition = (dark * width) / 1440;
  const center = { light: clampCenter(lightPosition), dark: clampCenter(darkPosition) };
  const left = dark < light ? 'dark' : 'light';
  const right = left === 'light' ? 'dark' : 'light';
  const span = LABEL_WIDTH_PX + LABEL_SPACE_PX;
  if (center[right] - center[left] < span) {
    const min = lo + span / 2;
    const max = hi - span / 2;
    const mid = min > max ? width / 2 : Math.max(min, Math.min(max, (center[left] + center[right]) / 2));
    center[left] = mid - span / 2;
    center[right] = mid + span / 2;
  }
  return { light: center.light - lightPosition, dark: center.dark - darkPosition };
}
