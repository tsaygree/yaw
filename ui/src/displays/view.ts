// The Displays list's model (DESIGN.md §9.5). Pure: no Solid, no DOM.
import type { Background } from '../contract/generated/Background';
import type { Config } from '../contract/generated/Config';
import type { Snapshot } from '../contract/generated/Snapshot';
import type { Spread } from '../contract/generated/Spread';
import type { Theme } from '../contract/generated/Theme';
import type { Choice } from '../controls/Segmented';
import { FIT_CHOICES, pictureName } from '../theme/view';

const THEME_NAME: Record<Theme, string> = { light: 'Light', dark: 'Dark' };

/** A display's own background of `theme`, else null. */
export function ownBackground(config: Config, key: string, theme: Theme): Background | null {
  return config.displays[key]?.[theme]?.background ?? null;
}

const hasOwn = (config: Config, key: string): boolean =>
  ownBackground(config, key, 'light') !== null || ownBackground(config, key, 'dark') !== null;

/** Whether the list shows: two or more listed displays, or a listed display with own settings (D5). */
export function showList(snapshot: Snapshot): boolean {
  return (
    snapshot.displays.length >= 2 || snapshot.displays.some((display) => hasOwn(snapshot.config, display.key))
  );
}

export interface DisplayRowView {
  key: string;
  number: number;
  label: string;
  status: string;
  own: boolean;
  connected: boolean;
}

/** One row per listed display, in number order. */
export function rows(snapshot: Snapshot, theme: Theme): DisplayRowView[] {
  return snapshot.displays.map((display) => {
    const own = ownBackground(snapshot.config, display.key, theme);
    const status = own === null ? 'Uses the settings above' : summary(own);
    return {
      key: display.key,
      number: display.number,
      label: display.name === null ? `Display ${display.number}` : `${display.number} · ${display.name}`,
      status: display.connected ? status : `${status} · not connected`,
      own: own !== null,
      connected: display.connected,
    };
  });
}

const fitLabel = (fit: string): string => FIT_CHOICES.find((choice) => choice.value === fit)?.label ?? fit;

/** The last segment of a folder path, split on slashes and backslashes. */
const folderName = (folder: string): string =>
  folder
    .split(/[/\\]/)
    .filter((part) => part !== '')
    .pop() ?? folder;

/** A short description of a display's own settings. */
export function summary(background: Background): string {
  if (background.source === 'none') return "Own: don't change";
  if (background.source === 'picture') {
    if (background.mode === 'single') {
      const path = background.picture.path;
      return `Own: ${path === null ? 'no picture' : pictureName(path)}, ${fitLabel(background.picture.fit)}`;
    }
    const slideshow = background.pictureSlideshow;
    const folder = slideshow.folder === null ? 'no folder' : `${folderName(slideshow.folder)} folder`;
    return `Own: ${folder}, every ${slideshow.intervalMinutes} min, ${fitLabel(slideshow.fit)}`;
  }
  if (background.mode === 'single') return `Own: color ${background.color.value}`;
  const count = background.colorSlideshow.colors.length;
  return `Own: ${count} ${count === 1 ? 'color' : 'colors'}, every ${background.colorSlideshow.intervalMinutes} min`;
}

/** How many connected listed displays have no own settings for `theme`. */
const connectedFollowers = (snapshot: Snapshot, theme: Theme): number =>
  snapshot.displays.filter(
    (display) => display.connected && ownBackground(snapshot.config, display.key, theme) === null,
  ).length;

export interface SpreadLine {
  count: number;
  kind: 'picture' | 'color';
  spread: Spread;
  text: string;
  choices: Choice<Spread>[];
}

/** The spread line: while the column's slideshow is shown on two or more connected displays that follow it. */
export function spreadLine(snapshot: Snapshot, theme: Theme): SpreadLine | null {
  const settings = snapshot.config[theme];
  const background = settings.background;
  if (background.mode !== 'slideshow' || background.source === 'none') return null;
  const count = connectedFollowers(snapshot, theme);
  if (count < 2) return null;
  const picture = background.source === 'picture';
  return {
    count,
    kind: picture ? 'picture' : 'color',
    spread: picture ? settings.spread.pictureSlideshow : settings.spread.colorSlideshow,
    text: `The ${count} displays that use the settings above show`,
    choices: [
      { value: 'same', label: picture ? 'The same picture' : 'The same color' },
      { value: 'different', label: picture ? 'Different pictures' : 'Different colors' },
    ],
  };
}

/** Whether no connected display uses the column's settings now (while the list shows). */
export function notUsedNow(snapshot: Snapshot, theme: Theme): boolean {
  return showList(snapshot) && connectedFollowers(snapshot, theme) === 0;
}

export function notUsedText(theme: Theme): string {
  return `Every display has its own ${THEME_NAME[theme]} settings below. These apply to displays you connect later.`;
}

/** Whether the footer offers Identify displays. */
export function identifyVisible(snapshot: Snapshot): boolean {
  return snapshot.displays.length >= 2;
}

/** What the Reset dialog adds while a display has own settings. */
export function resetExtra(snapshot: Snapshot): string {
  return Object.keys(snapshot.config.displays).some((key) => hasOwn(snapshot.config, key))
    ? ' Displays lose their own settings.'
    : '';
}

export function customizeTitle(number: number, theme: Theme): string {
  return `Give display ${number} its own ${THEME_NAME[theme]} settings, starting from the settings above`;
}

export function usedSharedText(number: number, theme: Theme): string {
  return `Display ${number} uses the shared ${THEME_NAME[theme]} settings again.`;
}
