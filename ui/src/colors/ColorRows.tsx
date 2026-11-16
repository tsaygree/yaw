import { createSignal, onCleanup, Show } from 'solid-js';
import type { Backend } from '../backend';
import type { Snapshot } from '../contract/generated/Snapshot';
import type { Theme } from '../contract/generated/Theme';
import { ColorList } from './ColorList';
import { ColorPicker } from './ColorPicker';
import { pickerStart, pickSwatch } from './edit';
import { createColorEditor } from './editor';
import { Palette } from './Palette';
import { writesFor } from './writes';
export function ColorRows(props: { theme: Theme; snapshot: Snapshot; send: Backend['send'] }) {
  const [revision, setRevision] = createSignal(0);
  const background = () => props.snapshot.config[props.theme].background;
  const editor = createColorEditor({
    theme: props.theme,
    background,
    writes: writesFor(props.send),
    onChange: () => setRevision((n) => n + 1),
  });
  onCleanup(() => editor.dispose());
  const part = () => {
    revision();
    return editor.shown();
  };
  const [start, setStart] = createSignal<string>();
  const [returnFocus, setReturnFocus] = createSignal<HTMLElement>();
  const close = () => {
    setStart(undefined);
    const target = returnFocus();
    if (target?.isConnected) target.focus();
  };
  return (
    <>
      <Show when={background().mode === 'slideshow'}>
        <div class="row">
          <div class="lbl">Colors</div>
          <ColorList part={part()} current={props.snapshot[props.theme].current} onEdit={editor.edit} />
        </div>
      </Show>
      <div class="row full">
        <Palette
          mode={background().mode}
          part={part()}
          recent={props.snapshot.config.recentColors}
          onPick={(color) => editor.edit((shown) => pickSwatch(background().mode, shown, color))}
          onCustom={() => {
            if (document.activeElement instanceof HTMLElement) setReturnFocus(document.activeElement);
            setStart(
              background().mode === 'single'
                ? part().value
                : pickerStart(background(), props.snapshot[props.theme].current),
            );
          }}
        />
      </div>
      <Show when={start()}>
        {(value) => (
          <ColorPicker
            start={value()}
            action={background().mode === 'single' ? 'done' : 'add'}
            onDone={(color) => {
              editor.done(color);
              close();
            }}
            onCancel={close}
          />
        )}
      </Show>
    </>
  );
}
