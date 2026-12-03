import { createSignal, onCleanup, Show } from 'solid-js';
import type { Backend } from '../backend';
import type { Background } from '../contract/generated/Background';
import type { Color } from '../contract/generated/Color';
import type { Current } from '../contract/generated/Current';
import type { Target } from '../contract/generated/Target';
import type { Theme } from '../contract/generated/Theme';
import { ColorList } from './ColorList';
import { ColorPicker } from './ColorPicker';
import { pickerStart, pickSwatch } from './edit';
import { createColorEditor } from './editor';
import { Palette } from './Palette';
import { writesFor } from './writes';

/** The rows of a color background of one setting: the column's (target shared) or a display's own. */
export function ColorRows(props: {
  theme: Theme;
  background: () => Background;
  current: () => Current;
  recent: readonly Color[];
  send: Backend['send'];
  target: Target;
  locked?: boolean;
}) {
  const [revision, setRevision] = createSignal(0);
  const background = () => props.background();
  const editor = createColorEditor({
    theme: props.theme,
    background,
    writes: writesFor(props.send),
    onChange: () => setRevision((n) => n + 1),
    target: props.target,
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
          <ColorList
            part={part()}
            current={props.current()}
            onEdit={editor.edit}
            disabled={props.locked === true}
          />
        </div>
      </Show>
      <div class="row full">
        <Palette
          mode={background().mode}
          part={part()}
          recent={[...props.recent]}
          onPick={(color) => editor.edit((shown) => pickSwatch(background().mode, shown, color))}
          onCustom={() => {
            if (document.activeElement instanceof HTMLElement) setReturnFocus(document.activeElement);
            setStart(
              background().mode === 'single' ? part().value : pickerStart(background(), props.current()),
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
