import { createEffect, createSignal, createUniqueId, For, onCleanup, Show } from 'solid-js';
import type { PauseKind } from '../contract/generated/PauseKind';
import { Button } from '../controls/Button';
import { Chevron } from '../controls/icons';
import { PauseIcon, PlayIcon } from './icons';
import { menuButtonKey, menuKey, moveIndex, PAUSE_CHOICES } from './menu';

export function PauseMenu(props: {
  paused: boolean;
  onPause(kind: PauseKind): void;
  onResume(): void;
  defaultOpen?: boolean;
}) {
  const id = createUniqueId();
  const [open, setOpen] = createSignal(props.defaultOpen === true);
  let root: HTMLDivElement | undefined;
  let button: HTMLButtonElement | undefined;
  const items: HTMLButtonElement[] = [];
  let index = 0;
  const focus = (move: 'first' | 'last' | 'next' | 'previous') => {
    index = moveIndex(PAUSE_CHOICES.length, index, move);
    items[index]?.focus();
  };
  const show = (move: 'first' | 'last') => {
    setOpen(true);
    focus(move);
  };
  const close = (restore = false) => {
    setOpen(false);
    if (restore) button?.focus();
  };
  createEffect(() => {
    if (props.paused) close();
  });
  createEffect(() => {
    if (!open()) return;
    const outside = (event: PointerEvent) => {
      if (!(event.target instanceof Node) || !root?.contains(event.target)) close();
    };
    document.addEventListener('pointerdown', outside);
    onCleanup(() => document.removeEventListener('pointerdown', outside));
  });
  return (
    <Show
      when={!props.paused}
      fallback={
        <Button accent onClick={props.onResume}>
          <PlayIcon />
          Resume
        </Button>
      }
    >
      <div class="pause-wrap" ref={root}>
        <button
          type="button"
          class="btn"
          ref={button}
          aria-haspopup="menu"
          aria-expanded={open() ? 'true' : 'false'}
          aria-controls={id}
          onClick={() => (open() ? close() : show('first'))}
          onKeyDown={(event) => {
            const move = menuButtonKey(event.key);
            if (move !== null) {
              event.preventDefault();
              show(move);
            }
          }}
        >
          <PauseIcon />
          Pause
          <Chevron />
        </button>
        <div
          class="flyout menu"
          id={id}
          role="menu"
          hidden={!open()}
          onKeyDown={(event) => {
            const action = menuKey(event.key);
            if (action === null) return;
            if (action !== 'tab') event.preventDefault();
            if (action === 'close') close(true);
            else if (action === 'tab') close();
            else focus(action);
          }}
        >
          <For each={PAUSE_CHOICES}>
            {(choice, itemIndex) => (
              <button
                type="button"
                role="menuitem"
                tabIndex={-1}
                ref={(element) => {
                  items[itemIndex()] = element;
                }}
                onFocus={() => {
                  index = itemIndex();
                }}
                onClick={() => {
                  close(true);
                  props.onPause(choice.kind);
                }}
              >
                {choice.label}
              </button>
            )}
          </For>
        </div>
      </div>
    </Show>
  );
}
