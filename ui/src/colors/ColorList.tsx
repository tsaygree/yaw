import { createSignal, For, Show } from 'solid-js';
import type { Current } from '../contract/generated/Current';
import { type ColorPart, isOnScreen, moveColor, removeAt } from './edit';
export function ColorList(props: {
  part: ColorPart;
  current: Current;
  onEdit: (change: (part: ColorPart) => ColorPart | null) => void;
  disabled?: boolean;
}) {
  const [drag, setDrag] = createSignal<number | null>(null);
  let chips: HTMLDivElement | undefined;
  const focusHandle = (index: number) => {
    const handles = chips?.querySelectorAll<HTMLButtonElement>('.chip-handle');
    if (!handles?.length) return;
    handles[Math.max(0, Math.min(index, handles.length - 1))]?.focus();
  };
  return (
    <div>
      <div class="chips" ref={chips}>
        <For each={props.part.colors}>
          {(color, index) => (
            <fieldset
              aria-label={color}
              class="chip"
              classList={{ cur: isOnScreen(props.current, color), dragging: drag() === index() }}
              draggable={props.disabled === true ? 'false' : 'true'}
              onDragStart={(event) => {
                setDrag(index());
                if (event.dataTransfer) {
                  event.dataTransfer.effectAllowed = 'move';
                  event.dataTransfer.setData('text/plain', color);
                }
              }}
              onDragEnd={() => setDrag(null)}
              onDragOver={(event) => {
                if (drag() !== null) event.preventDefault();
              }}
              onDrop={(event) => {
                const from = drag();
                setDrag(null);
                if (from === null) return;
                event.preventDefault();
                props.onEdit((part) => moveColor(part, from, index()));
              }}
            >
              <button
                type="button"
                class="chip-handle"
                onKeyDown={(event) => {
                  if (event.target instanceof Element && event.target.closest('.x')) return;
                  if (event.key === 'Delete' || event.key === 'Backspace') {
                    event.preventDefault();
                    const at = index();
                    props.onEdit((part) => removeAt(part, at));
                    focusHandle(at);
                  } else if (event.ctrlKey && (event.key === 'ArrowLeft' || event.key === 'ArrowRight')) {
                    event.preventDefault();
                    const from = index();
                    const to = from + (event.key === 'ArrowLeft' ? -1 : 1);
                    props.onEdit((part) => moveColor(part, from, to));
                    focusHandle(to);
                  }
                }}
                aria-label={`${color}, Ctrl+Left or Right to move, Delete to remove`}
              >
                <svg class="chip-color" viewBox="0 0 22 22" aria-hidden="true">
                  <rect width="22" height="22" fill={color} />
                </svg>
              </button>
              <button
                type="button"
                class="x"
                title={`Remove ${color}`}
                aria-label={`Remove ${color}`}
                onClick={() => {
                  const at = index();
                  props.onEdit((part) => removeAt(part, at));
                  focusHandle(at);
                }}
              >
                ×
              </button>
            </fieldset>
          )}
        </For>
      </div>
      <Show when={props.part.colors.length < 2}>
        <p class="warn color-warning">Add at least 2 colors</p>
      </Show>
    </div>
  );
}
