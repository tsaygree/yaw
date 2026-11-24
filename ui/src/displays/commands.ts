// The Displays list's commands (DESIGN.md §4.3): a display key and a theme, never a path. Pure.
import type { Command } from '../contract/generated/Command';
import type { Spread } from '../contract/generated/Spread';
import type { Theme } from '../contract/generated/Theme';

export const customizeCommand = (key: string, theme: Theme): Command => ({
  type: 'customizeDisplay',
  key,
  theme,
});

export const useSharedCommand = (key: string, theme: Theme): Command => ({
  type: 'useSharedSettings',
  key,
  theme,
});

export const undoUseSharedCommand = (key: string, theme: Theme): Command => ({
  type: 'undoUseSharedSettings',
  key,
  theme,
});

export const spreadCommand = (theme: Theme, slideshow: 'picture' | 'color', spread: Spread): Command => ({
  type: 'setSpread',
  theme,
  slideshow,
  spread,
});

export const identifyCommand = (): Command => ({ type: 'identifyDisplays' });
