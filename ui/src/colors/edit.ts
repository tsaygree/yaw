import type { Background } from '../contract/generated/Background';
import type { BackgroundSettings } from '../contract/generated/BackgroundSettings';
import type { Color } from '../contract/generated/Color';
import type { Command } from '../contract/generated/Command';
import type { Current } from '../contract/generated/Current';
import type { Mode } from '../contract/generated/Mode';
import type { Target } from '../contract/generated/Target';
import type { Theme } from '../contract/generated/Theme';
import { sameColor } from './color';
export const PALETTE: readonly Color[] = [
  '#FFFFFF',
  '#F3F3F3',
  '#E3E8EF',
  '#FDE2E4',
  '#FFF1C1',
  '#DFF5E1',
  '#D6ECFF',
  '#E8DEFF',
  '#0063B1',
  '#2D7D9A',
  '#00B294',
  '#498205',
  '#FFB900',
  '#E74856',
  '#8764B8',
  '#7A7574',
  '#000000',
  '#1F1F1F',
  '#4C4A48',
  '#5C4033',
  '#1E3A8A',
  '#0B3D2E',
  '#4A154B',
  '#2B2B40',
];
export const FALLBACK_START: Color = '#3A6EA5';
export interface ColorPart {
  readonly value: Color;
  readonly colors: readonly Color[];
}
export const partOf = (background: Background): ColorPart => ({
  value: background.color.value,
  colors: [...background.colorSlideshow.colors],
});
export function pickSwatch(mode: Mode, part: ColorPart, color: Color): ColorPart | null {
  if (mode === 'single') return sameColor(part.value, color) ? null : { ...part, value: color };
  return {
    ...part,
    colors: part.colors.some((c) => sameColor(c, color))
      ? part.colors.filter((c) => !sameColor(c, color))
      : [...part.colors, color],
  };
}
export function pickCustom(mode: Mode, part: ColorPart, color: Color): ColorPart | null {
  return mode === 'slideshow' && part.colors.some((c) => sameColor(c, color))
    ? null
    : mode === 'single'
      ? pickSwatch(mode, part, color)
      : { ...part, colors: [...part.colors, color] };
}
const validIndex = (part: ColorPart, index: number) =>
  Number.isInteger(index) && index >= 0 && index < part.colors.length;
export const removeAt = (part: ColorPart, index: number): ColorPart | null =>
  validIndex(part, index) ? { ...part, colors: part.colors.filter((_, i) => i !== index) } : null;
export function moveColor(part: ColorPart, from: number, to: number): ColorPart | null {
  if (!validIndex(part, from) || !validIndex(part, to) || from === to) return null;
  const colors = [...part.colors];
  const moved = colors.splice(from, 1)[0];
  if (moved === undefined) return null;
  colors.splice(to, 0, moved);
  return { ...part, colors };
}
export function settingsOf(bg: Background, part: ColorPart): BackgroundSettings {
  return {
    source: bg.source,
    mode: bg.mode,
    picture: { fit: bg.picture.fit, fill: bg.picture.fill },
    pictureSlideshow: {
      includeSubfolders: bg.pictureSlideshow.includeSubfolders,
      intervalMinutes: bg.pictureSlideshow.intervalMinutes,
      shuffle: bg.pictureSlideshow.shuffle,
      fit: bg.pictureSlideshow.fit,
      fill: bg.pictureSlideshow.fill,
    },
    color: { value: part.value },
    colorSlideshow: {
      colors: [...part.colors],
      intervalMinutes: bg.colorSlideshow.intervalMinutes,
      shuffle: bg.colorSlideshow.shuffle,
    },
  };
}
export const setBackgroundCommand = (
  theme: Theme,
  background: Background,
  part: ColorPart,
  target: Target = { kind: 'shared' },
): Command => ({
  type: 'setBackground',
  target: { ...target },
  theme,
  settings: settingsOf(background, part),
});
export const addRecentColorCommand = (color: Color): Command => ({ type: 'addRecentColor', color });
export const pickerStart = (background: Background, current: Current): Color =>
  background.mode === 'single'
    ? background.color.value
    : current.kind === 'color'
      ? current.value
      : FALLBACK_START;
export const isOnScreen = (current: Current, color: Color): boolean =>
  current.kind === 'color' && sameColor(current.value, color);
