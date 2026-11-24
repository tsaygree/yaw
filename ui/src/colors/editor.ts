import type { Background } from '../contract/generated/Background';
import type { Color } from '../contract/generated/Color';
import type { Target } from '../contract/generated/Target';
import type { Theme } from '../contract/generated/Theme';
import { addRecentColorCommand, type ColorPart, partOf, pickCustom, setBackgroundCommand } from './edit';
import type { Writes } from './writes';
export interface ColorEditor {
  shown(): ColorPart;
  edit(change: (part: ColorPart) => ColorPart | null): void;
  done(color: Color): void;
  dispose(): void;
}
export function createColorEditor(options: {
  theme: Theme;
  background: () => Background;
  writes: Writes;
  onChange: () => void;
  /** Where the edits go; the shared settings by default. */
  target?: Target;
}): ColorEditor {
  let projection: ColorPart | null = null;
  let disposed = false;
  const unsubscribe = options.writes.onBusy((busy) => {
    if (!busy && projection !== null) {
      projection = null;
      if (!disposed) options.onChange();
    }
  });
  const shown = () => projection ?? partOf(options.background());
  const edit = (change: (part: ColorPart) => ColorPart | null) => {
    if (disposed) return;
    const part = change(shown());
    if (part === null) return;
    projection = part;
    options.onChange();
    options.writes.push(() =>
      setBackgroundCommand(options.theme, options.background(), part, options.target),
    );
  };
  return {
    shown,
    edit,
    done(color) {
      if (disposed) return;
      edit((part) => pickCustom(options.background().mode, part, color));
      options.writes.push(() => addRecentColorCommand(color));
    },
    dispose() {
      disposed = true;
      unsubscribe();
    },
  };
}
