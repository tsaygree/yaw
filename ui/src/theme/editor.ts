import { sameColor } from '../colors/color';
import { addRecentColorCommand } from '../colors/edit';
import type { Writes } from '../colors/writes';
import type { Background } from '../contract/generated/Background';
import type { Color } from '../contract/generated/Color';
import type { Target } from '../contract/generated/Target';
import type { Theme } from '../contract/generated/Theme';
import { backgroundCommand, type Patch, type PicturePart, setFill, settingsFrom, withSettings } from './edit';

export interface BackgroundEditor {
  shown(): Background;
  edit(patch: Patch): void;
  fill(part: PicturePart, color: Color): void;
  dispose(): void;
}

/**
 * One theme's background edits. Each edit shows at once and is queued on the window's writes; the command is
 * built from the newest background when it is sent, so quick edits build on each other. The edits stay shown
 * until the writes are idle.
 */
export function createBackgroundEditor(options: {
  theme: Theme;
  background: () => Background;
  writes: Writes;
  onChange: () => void;
  /** Where the edits go; the shared settings by default. */
  target?: Target;
}): BackgroundEditor {
  let pending: Patch[] = [];
  let disposed = false;
  const unsubscribe = options.writes.onBusy((busy) => {
    if (!busy && pending.length > 0) {
      pending = [];
      if (!disposed) options.onChange();
    }
  });
  const shown = (): Background => {
    const background = options.background();
    if (pending.length === 0) return background;
    return withSettings(
      background,
      pending.reduce((settings, patch) => patch(settings), settingsFrom(background)),
    );
  };
  const edit = (patch: Patch) => {
    if (disposed) return;
    const before = settingsFrom(shown());
    const after = patch(before);
    if (JSON.stringify(after) === JSON.stringify(before)) return;
    pending = [...pending, patch];
    options.onChange();
    options.writes.push(() =>
      backgroundCommand(options.theme, patch(settingsFrom(options.background())), options.target),
    );
  };
  return {
    shown,
    edit,
    fill(part, color) {
      if (disposed) return;
      if (!sameColor(shown()[part].fill, color)) edit(setFill(part, color));
      options.writes.push(() => addRecentColorCommand(color));
    },
    dispose() {
      disposed = true;
      unsubscribe();
    },
  };
}
