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
