import { createSignal, For, Show } from 'solid-js';
import { ColorPicker } from '../colors/ColorPicker';
import { sameColor } from '../colors/color';
import { Swatch } from '../colors/Swatch';
import type { Color } from '../contract/generated/Color';
import { Button } from '../controls/Button';
import { type PicturePart, setFill } from './edit';
import type { BackgroundEditor } from './editor';
import { fillChoices } from './view';

/** The color around a picture that doesn't cover the screen: quick swatches and Custom…. */
export function EmptySpace(props: { part: PicturePart; fill: Color; editor: BackgroundEditor }) {
  const [start, setStart] = createSignal<Color>();
  const [returnFocus, setReturnFocus] = createSignal<HTMLElement>();
  const close = () => {
    setStart(undefined);
    const target = returnFocus();
    if (target?.isConnected) target.focus();
  };
  return (
    <div class="inline wrap" title="The color around the picture when it doesn't cover the screen">
      <For each={fillChoices(props.fill)}>
        {(color) => (
          <Swatch
            color={color}
            slideshow={false}
            selected={sameColor(color, props.fill)}
            onPick={() => props.editor.edit(setFill(props.part, color))}
          />
        )}
      </For>
      <Button
        small
        onClick={() => {
          if (document.activeElement instanceof HTMLElement) setReturnFocus(document.activeElement);
          setStart(props.fill);
        }}
      >
        Custom…
      </Button>
      <Show when={start()}>
        {(value) => (
          <ColorPicker
            start={value()}
            action="done"
            onDone={(color) => {
              props.editor.fill(props.part, color);
              close();
            }}
            onCancel={close}
          />
        )}
      </Show>
    </div>
  );
}
