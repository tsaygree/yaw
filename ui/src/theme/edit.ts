import { partOf, settingsOf } from '../colors/edit';
import type { Background } from '../contract/generated/Background';
import type { BackgroundSettings } from '../contract/generated/BackgroundSettings';
import type { Color } from '../contract/generated/Color';
import type { Command } from '../contract/generated/Command';
import type { Fit } from '../contract/generated/Fit';
import type { Mode } from '../contract/generated/Mode';
import type { Source } from '../contract/generated/Source';
import type { Target } from '../contract/generated/Target';
import type { Theme } from '../contract/generated/Theme';

/** The parts of a background that hold a picture's fit and empty-space color. */
export type PicturePart = 'picture' | 'pictureSlideshow';
/** The parts of a background that change on a timer. */
export type SlideshowPart = 'pictureSlideshow' | 'colorSlideshow';
/** One change of a theme's background settings; set-only, so applying it twice equals once. */
export type Patch = (settings: BackgroundSettings) => BackgroundSettings;

/** The path-free settings of a background (no picture path, no folder). */
export function settingsFrom(background: Background): BackgroundSettings {
  return settingsOf(background, partOf(background));
}

// An explicit copy with exactly the fields a command may carry: an unknown key never reaches Rust.
function copy(settings: BackgroundSettings): BackgroundSettings {
  return {
    source: settings.source,
    mode: settings.mode,
    picture: { fit: settings.picture.fit, fill: settings.picture.fill },
    pictureSlideshow: {
      includeSubfolders: settings.pictureSlideshow.includeSubfolders,
      intervalMinutes: settings.pictureSlideshow.intervalMinutes,
      shuffle: settings.pictureSlideshow.shuffle,
      fit: settings.pictureSlideshow.fit,
      fill: settings.pictureSlideshow.fill,
    },
    color: { value: settings.color.value },
    colorSlideshow: {
      colors: [...settings.colorSlideshow.colors],
      intervalMinutes: settings.colorSlideshow.intervalMinutes,
      shuffle: settings.colorSlideshow.shuffle,
    },
  };
}

export const setSource =
  (source: Source): Patch =>
  (settings) => ({ ...settings, source });

export const setMode =
  (mode: Mode): Patch =>
  (settings) => ({ ...settings, mode });

export const setFit =
  (part: PicturePart, fit: Fit): Patch =>
  (settings) =>
    part === 'picture'
      ? { ...settings, picture: { ...settings.picture, fit } }
      : { ...settings, pictureSlideshow: { ...settings.pictureSlideshow, fit } };

export const setFill =
  (part: PicturePart, fill: Color): Patch =>
  (settings) =>
    part === 'picture'
      ? { ...settings, picture: { ...settings.picture, fill } }
      : { ...settings, pictureSlideshow: { ...settings.pictureSlideshow, fill } };

export const setIntervalMinutes =
  (part: SlideshowPart, intervalMinutes: number): Patch =>
  (settings) =>
    part === 'pictureSlideshow'
      ? { ...settings, pictureSlideshow: { ...settings.pictureSlideshow, intervalMinutes } }
      : { ...settings, colorSlideshow: { ...settings.colorSlideshow, intervalMinutes } };

export const setShuffle =
  (part: SlideshowPart, shuffle: boolean): Patch =>
  (settings) =>
    part === 'pictureSlideshow'
      ? { ...settings, pictureSlideshow: { ...settings.pictureSlideshow, shuffle } }
      : { ...settings, colorSlideshow: { ...settings.colorSlideshow, shuffle } };

export const setSubfolders =
  (includeSubfolders: boolean): Patch =>
  (settings) => ({ ...settings, pictureSlideshow: { ...settings.pictureSlideshow, includeSubfolders } });

/** A background showing `settings`, with the display-only path and folder of `background`. */
export function withSettings(background: Background, settings: BackgroundSettings): Background {
  return {
    source: settings.source,
    mode: settings.mode,
    picture: { path: background.picture.path, fit: settings.picture.fit, fill: settings.picture.fill },
    pictureSlideshow: {
      folder: background.pictureSlideshow.folder,
      includeSubfolders: settings.pictureSlideshow.includeSubfolders,
      intervalMinutes: settings.pictureSlideshow.intervalMinutes,
      shuffle: settings.pictureSlideshow.shuffle,
      fit: settings.pictureSlideshow.fit,
      fill: settings.pictureSlideshow.fill,
    },
    color: { value: settings.color.value },
    colorSlideshow: {
      colors: [...settings.colorSlideshow.colors],
      intervalMinutes: settings.colorSlideshow.intervalMinutes,
      shuffle: settings.colorSlideshow.shuffle,
    },
  };
}

/** Saves a theme's background settings for the target (the shared settings by default); never carries a path. */
export const backgroundCommand = (
  theme: Theme,
  settings: BackgroundSettings,
  target: Target = { kind: 'shared' },
): Extract<Command, { type: 'setBackground' }> => ({
  type: 'setBackground',
  target: { ...target },
  theme,
  settings: copy(settings),
});

/** Asks Rust to open the picture or folder dialog for a theme's target (the shared settings by default). */
export const chooseCommand = (
  theme: Theme,
  kind: 'picture' | 'folder',
  target: Target = { kind: 'shared' },
): Command =>
  kind === 'picture'
    ? { type: 'choosePicture', target: { ...target }, theme }
    : { type: 'chooseFolder', target: { ...target }, theme };

/** Switches to a theme now, or goes back to the schedule. */
export const switchCommand = (action: 'switch' | 'back', theme: Theme): Command =>
  action === 'switch' ? { type: 'switchNow', theme } : { type: 'backToSchedule' };
