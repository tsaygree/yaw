import { sameColor } from '../colors/color';
import type { Background } from '../contract/generated/Background';
import type { Color } from '../contract/generated/Color';
import type { Fit } from '../contract/generated/Fit';
import type { PictureCount } from '../contract/generated/PictureCount';
import type { PreviewImage } from '../contract/generated/PreviewImage';
import type { Schedule } from '../contract/generated/Schedule';
import type { Snapshot } from '../contract/generated/Snapshot';
import type { Status } from '../contract/generated/Status';
import type { Theme } from '../contract/generated/Theme';
import type { ThemeView } from '../contract/generated/ThemeView';
import type { Thumbnails } from '../contract/generated/Thumbnails';
import type { Choice } from '../controls/Segmented';
import { formatTime, parseTime } from '../schedule/time';

/** A theme's time range: its start to a minute before the other theme's start; null for a broken time. */
export function rangeText(schedule: Schedule, theme: Theme): string | null {
  const own = parseTime(theme === 'light' ? schedule.lightStart : schedule.darkStart);
  const other = parseTime(theme === 'light' ? schedule.darkStart : schedule.lightStart);
  if (own === null || other === null) return null;
  return `${formatTime(own)} – ${formatTime((other + 1439) % 1440)}`;
}

export type SwitchAction = 'switch' | 'back' | 'on';

/** What a column's switch button does; pausing plays no part (DESIGN.md §6.4). */
export function switchAction(status: Status, theme: Theme): SwitchAction {
  if (theme !== status.theme) return 'switch';
  return status.manual ? 'back' : 'on';
}

export function switchLabel(action: SwitchAction, theme: Theme): string {
  if (action === 'switch') return theme === 'light' ? 'Switch to Light now' : 'Switch to Dark now';
  return action === 'back' ? 'Back to schedule' : 'On the desktop now';
}

export type Caption =
  | { kind: 'own' }
  | { kind: 'picture'; name: string; hdr: boolean }
  | { kind: 'color'; value: Color }
  | { kind: 'nothing'; why: string };

/** The file name of a path: the part after the last slash or backslash. */
export function pictureName(path: string): string {
  return path.slice(Math.max(path.lastIndexOf('/'), path.lastIndexOf('\\')) + 1);
}

// Why there is nothing to show, from the saved background.
function nothingWhy(background: Background, view: ThemeView): string {
  if (background.source === 'picture') {
    if (background.mode === 'single') {
      if (background.picture.path === null) return 'No picture chosen';
    } else {
      if (background.pictureSlideshow.folder === null) return 'No folder chosen';
      if (view.pictures?.pictures === 0) return 'The folder has no pictures';
    }
  } else if (
    background.source === 'color' &&
    background.mode === 'slideshow' &&
    background.colorSlideshow.colors.length === 0
  )
    return 'No colors yet';
  return 'Nothing to show yet';
}

/** The caption under a theme's name: what the engine shows, or why it shows nothing. */
export function caption(background: Background, view: ThemeView): Caption {
  const current = view.current;
  switch (current.kind) {
    case 'own':
      return { kind: 'own' };
    case 'picture':
      return { kind: 'picture', name: pictureName(current.path), hdr: /\.jxr$/i.test(current.path) };
    case 'color':
      return { kind: 'color', value: current.value };
    default:
      return { kind: 'nothing', why: nothingWhy(background, view) };
  }
}

export type PreviewModel =
  | { kind: 'own' }
  | { kind: 'color'; value: Color }
  | { kind: 'nothing' }
  | { kind: 'picture'; fit: Fit; fill: Color; image: string | null };

/** What the preview draws; a picture's image is its own preview image, else its folder thumbnail. */
export function previewOf(
  view: ThemeView,
  thumbnails: Thumbnails | null,
  preview: PreviewImage | null = null,
): PreviewModel {
  const current = view.current;
  switch (current.kind) {
    case 'own':
      return { kind: 'own' };
    case 'color':
      return { kind: 'color', value: current.value };
    case 'picture':
      return {
        kind: 'picture',
        fit: current.fit,
        fill: current.fill,
        image:
          (preview !== null && preview.path === current.path ? preview.image : null) ??
          thumbnails?.pictures.find((picture) => picture.path === current.path)?.image ??
          null,
      };
    default:
      return { kind: 'nothing' };
  }
}

/** Whether the saved background is a slideshow. */
export const slideshowBadge = (background: Background): boolean =>
  background.source !== 'none' && background.mode === 'slideshow';

export function countText(count: PictureCount | null): string | null {
  if (count === null) return null;
  const pictures = `${count.pictures} ${count.pictures === 1 ? 'picture' : 'pictures'}`;
  return count.hdr > 0 ? `${pictures}, ${count.hdr} HDR` : pictures;
}

export const FIT_CHOICES: readonly Choice<Fit>[] = [
  { value: 'fill', label: 'Fill' },
  { value: 'fit', label: 'Fit' },
  { value: 'stretch', label: 'Stretch' },
  { value: 'tile', label: 'Tile' },
  { value: 'center', label: 'Center' },
  { value: 'span', label: 'Span' },
];

/** Whether a connected listed display has its own settings for `theme`. */
const connectedOwn = (snapshot: Snapshot, theme: Theme): boolean =>
  snapshot.displays.some(
    (display) => display.connected && (snapshot.config.displays[display.key]?.[theme] ?? null) !== null,
  );

/**
 * The fit choices of the column (`key` null) or of a display's own editor: Span needs every connected display to
 * use the column's settings, and a display with its own settings never spans (DESIGN.md §5.3, §9.5). A Span that
 * can't be chosen keeps its short label and gives the reason as its hint.
 */
export function fitChoices(snapshot: Snapshot, theme: Theme, key: string | null): Choice<Fit>[] {
  let span: Choice<Fit> | null = null;
  if (key !== null)
    span = {
      value: 'span',
      label: 'Span',
      hint: "A display with its own settings can't span",
      disabled: true,
    };
  else if (connectedOwn(snapshot, theme))
    span = {
      value: 'span',
      label: 'Span',
      hint: 'Needs every connected display to use these settings',
      disabled: true,
    };
  return FIT_CHOICES.map((choice) => (choice.value === 'span' && span !== null ? span : choice));
}

/** The note under a saved Span that shows as Fill, else null. */
export function spanNote(snapshot: Snapshot, theme: Theme, key: string | null, fit: Fit): string | null {
  if (fit !== 'span') return null;
  if (key !== null) return 'Span shows as Fill on a display with its own settings.';
  return connectedOwn(snapshot, theme)
    ? 'Span shows as Fill while a connected display has its own settings.'
    : null;
}

/** The note of a display's own settings that show HDR pictures, else null (DESIGN.md §5.3). */
export function hdrNote(background: Background, pictures: PictureCount | null): string | null {
  if (background.source !== 'picture') return null;
  const hdr =
    background.mode === 'single'
      ? background.picture.path !== null && /\.jxr$/i.test(background.picture.path)
      : (pictures?.hdr ?? 0) > 0;
  return hdr
    ? "HDR pictures (.jxr) stay HDR, so YAW can't draw this display's own fit or empty-space color into them. " +
        "They're shown with the fit and color Windows shares across displays. Other pictures use this display's settings."
    : null;
}

/** Whether a fit can leave empty space around the picture. */
export const showsEmptySpace = (fit: Fit): boolean => fit === 'fit' || fit === 'center';

export const QUICK_FILLS: readonly Color[] = [
  '#000000',
  '#1F1F1F',
  '#4C4A48',
  '#7A7574',
  '#F3F3F3',
  '#FFFFFF',
];

/** The empty-space swatches: the quick fills, plus the current fill when it is none of them. */
export function fillChoices(fill: Color): Color[] {
  return QUICK_FILLS.some((quick) => sameColor(quick, fill)) ? [...QUICK_FILLS] : [...QUICK_FILLS, fill];
}
