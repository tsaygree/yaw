import { NumberInput } from '../controls/NumberInput';
import { Toggle } from '../controls/Toggle';
import { type SlideshowPart, setIntervalMinutes, setShuffle } from './edit';
import type { BackgroundEditor } from './editor';

/** A slideshow's "Change every" minutes and Shuffle. */
export function Timing(props: {
  part: SlideshowPart;
  value: number;
  shuffle: boolean;
  editor: BackgroundEditor;
}) {
  return (
    <div class="inline wrap">
      <NumberInput
        min={1}
        max={1440}
        label="Change every, in minutes"
        value={props.value}
        onCommit={(v) => {
          props.editor.edit(setIntervalMinutes(props.part, v));
        }}
      />
      <span class="muted">minutes</span>
      <span class="gap" />
      <span class="muted">Shuffle</span>
      <Toggle
        label="Shuffle"
        checked={props.shuffle}
        onChange={(next) => props.editor.edit(setShuffle(props.part, next))}
      />
    </div>
  );
}
