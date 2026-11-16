import { For, Show } from 'solid-js';
import type { Color } from '../contract/generated/Color';
import type { Mode } from '../contract/generated/Mode';
import { Button } from '../controls/Button';
import { sameColor } from './color';
import { type ColorPart, PALETTE } from './edit';
import { Swatch } from './Swatch';
export function Palette(props: {
  mode: Mode;
  part: ColorPart;
  recent: readonly Color[];
  onPick: (color: Color) => void;
  onCustom: () => void;
}) {
  const selected = (color: Color) =>
    props.mode === 'single'
      ? sameColor(props.part.value, color)
      : props.part.colors.some((c) => sameColor(c, color));
  const swatch = (color: Color) => (
    <Swatch
      color={color}
      selected={selected(color)}
      slideshow={props.mode === 'slideshow'}
      onPick={() => props.onPick(color)}
    />
  );
  return (
    <div class="palette">
      <div class="pal-grid">
        <For each={PALETTE}>{swatch}</For>
      </div>
      <div class="pal-foot">
        <Show when={props.recent.length}>
          <span class="muted">Recent</span>
          <For each={props.recent}>{swatch}</For>
        </Show>
        <Button small onClick={props.onCustom}>
          Custom color…
        </Button>
      </div>
    </div>
  );
}
