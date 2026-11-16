import type { Color } from '../contract/generated/Color';
import { type Hsv, hsvToRgb, parseHex, type Rgb, rgbToHsv, toHex } from './color';
export type PickerState = Readonly<Hsv>;
const clamp = (n: number) => Math.max(0, Math.min(1, n));
export const pickerFrom = (color: Color): PickerState => rgbToHsv(parseHex(color) ?? [0, 0, 0]);
export const pickerColor = (state: PickerState): Color => toHex(hsvToRgb(state));
export const atSpectrum = (state: PickerState, x: number, y: number): PickerState => ({
  ...state,
  h: 360 * clamp(x),
  s: 1 - clamp(y),
});
export const atBrightness = (state: PickerState, x: number): PickerState => ({ ...state, v: clamp(x) });
export const fraction = (position: number, start: number, size: number): number =>
  size > 0 ? clamp((position - start) / size) : 0;
export function withRgb(state: PickerState, rgb: Rgb): PickerState {
  const next = rgbToHsv(rgb);
  return { ...next, h: next.s === 0 ? state.h : next.h, s: next.v === 0 ? state.s : next.s };
}
export function withChannel(state: PickerState, channel: 0 | 1 | 2, value: number): PickerState {
  const rgb: [number, number, number] = [...hsvToRgb(state)];
  rgb[channel] = value;
  return withRgb(state, rgb);
}
export function withHex(state: PickerState, text: string): PickerState | null {
  const rgb = parseHex(text);
  return rgb ? withRgb(state, rgb) : null;
}
export function spectrumKey(state: PickerState, key: string): PickerState | null {
  switch (key) {
    case 'ArrowLeft':
      return { ...state, h: Math.max(0, state.h - 3.6) };
    case 'ArrowRight':
      return { ...state, h: Math.min(360, state.h + 3.6) };
    case 'ArrowUp':
      return { ...state, s: clamp(state.s + 0.01) };
    case 'ArrowDown':
      return { ...state, s: clamp(state.s - 0.01) };
    default:
      return null;
  }
}
export function brightnessKey(state: PickerState, key: string): PickerState | null {
  switch (key) {
    case 'ArrowLeft':
    case 'ArrowDown':
      return atBrightness(state, state.v - 0.01);
    case 'ArrowRight':
    case 'ArrowUp':
      return atBrightness(state, state.v + 0.01);
    case 'PageDown':
      return atBrightness(state, state.v - 0.1);
    case 'PageUp':
      return atBrightness(state, state.v + 0.1);
    case 'Home':
      return atBrightness(state, 0);
    case 'End':
      return atBrightness(state, 1);
    default:
      return null;
  }
}
export const thumbAt = (state: PickerState) => ({ x: state.h / 360, y: 1 - state.s });
export const dimOpacity = (state: PickerState): number => 1 - state.v;
export const trackEnd = (state: PickerState): Color => pickerColor({ ...state, v: 1 });
