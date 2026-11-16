import type { Color } from '../contract/generated/Color';

export type Rgb = readonly [number, number, number];
export interface Hsv {
  h: number;
  s: number;
  v: number;
}
export function parseHex(text: string): Rgb | null {
  const match = /^#?([\da-f]{6})$/i.exec(text.trim());
  if (!match?.[1]) return null;
  const value = Number.parseInt(match[1], 16);
  return [value >> 16, (value >> 8) & 255, value & 255];
}
export function toHex(rgb: Rgb): Color {
  return `#${rgb
    .map((value) => value.toString(16).padStart(2, '0'))
    .join('')
    .toUpperCase()}`;
}
export function hsvToRgb({ h, s, v }: Hsv): Rgb {
  const f = (n: number) => {
    const k = (n + h / 60) % 6;
    return Math.round((v - v * s * Math.max(0, Math.min(k, 4 - k, 1))) * 255);
  };
  return [f(5), f(3), f(1)];
}
export function rgbToHsv([red, green, blue]: Rgb): Hsv {
  const r = red / 255,
    g = green / 255,
    b = blue / 255;
  const max = Math.max(r, g, b),
    min = Math.min(r, g, b),
    d = max - min;
  let h = 0;
  if (d) {
    h = (max === r ? ((g - b) / d) % 6 : max === g ? (b - r) / d + 2 : (r - g) / d + 4) * 60;
    if (h < 0) h += 360;
  }
  return { h, s: max ? d / max : 0, v: max };
}
export const sameColor = (a: Color, b: Color): boolean => a.toUpperCase() === b.toUpperCase();
export function inkFor(color: Color): '#000000' | '#FFFFFF' {
  const [r, g, b] = parseHex(color) ?? [0, 0, 0];
  return (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255 > 0.6 ? '#000000' : '#FFFFFF';
}
