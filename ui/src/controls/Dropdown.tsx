import { createEffect, createSignal, createUniqueId, For, onCleanup } from 'solid-js';
import { Chevron } from './icons';
import { listboxAction, moveHighlight, openHighlight } from './listbox';
import type { Choice } from './Segmented';

/**
 * YAW's own dropdown: a combobox box with a listbox below it. It shows `props.value` and reports a different
 * enabled choice; only whether the list is open and which option is highlighted are its own. DOM focus stays on
 * the box; the highlighted option is its active descendant. An option's hint shows on a line under its label in
 * the open list only. A disabled dropdown takes no focus and doesn't open.
 */
export function Dropdown<T extends string>(props: {
  options: readonly Choice<T>[];
  value: T;
  onChange: (value: T) => void;
  label: string;
  defaultOpen?: boolean;
  /** While true the box takes no focus, ignores clicks and keys, and its list stays closed. */
  disabled?: boolean;
}) {
  const id = createUniqueId();
  const listId = `${id}-list`;
  const optionId = (index: number) => `${id}-option-${index}`;
  const optionDisabled = () => props.options.map((option) => option.disabled === true);
  const off = () => props.disabled === true;
  const selected = () => props.options.findIndex((option) => option.value === props.value);
  const [open, setOpen] = createSignal(false);
  const [highlight, setHighlight] = createSignal(-1);
  let root: HTMLDivElement | undefined;
  let box: HTMLDivElement | undefined;

  const show = () => {
    setHighlight(openHighlight(optionDisabled(), selected()));
    setOpen(true);
  };
  const close = () => setOpen(false);
  const choose = (index: number) => {
    const option = props.options[index];
    if (option === undefined || option.disabled === true) return;
    close();
    box?.focus();
    if (option.value !== props.value) props.onChange(option.value);
  };
  const onKeyDown = (event: KeyboardEvent) => {
    if (off()) return;
    const action = listboxAction(open(), event.key, event.altKey);
    if (action === null) return;
    if (event.key !== 'Tab') event.preventDefault();
    if (action === 'open') show();
    else if (action === 'close') {
      close();
      if (event.key !== 'Tab') box?.focus();
    } else if (action === 'choose') choose(highlight());
    else setHighlight(moveHighlight(optionDisabled(), highlight(), action));
  };

  if (props.defaultOpen === true && !off()) show();

  // A dropdown that becomes disabled closes its list.
  createEffect(() => {
    if (off()) close();
  });

  // While open only: a pointer press outside the dropdown closes the list without a change.
  createEffect(() => {
    if (!open()) return;
    const outside = (event: PointerEvent) => {
      if (!(event.target instanceof Node) || !root?.contains(event.target)) close();
    };
    document.addEventListener('pointerdown', outside);
    onCleanup(() => document.removeEventListener('pointerdown', outside));
  });

  return (
    <div class="sel" ref={root}>
      <div
        ref={box}
        class="field"
        role="combobox"
        tabIndex={off() ? undefined : 0}
        aria-disabled={off() ? 'true' : undefined}
        aria-label={props.label}
        aria-haspopup="listbox"
        aria-expanded={open() ? 'true' : 'false'}
        aria-controls={listId}
        aria-activedescendant={open() && highlight() >= 0 ? optionId(highlight()) : undefined}
        onClick={() => {
          if (off()) return;
          if (open()) close();
          else show();
        }}
        onKeyDown={onKeyDown}
      >
        {props.options[selected()]?.label ?? ''}
        <Chevron />
      </div>
      <div
        class="menu"
        id={listId}
        role="listbox"
        aria-label={props.label}
        hidden={!open()}
        onPointerDown={(event) => event.preventDefault()}
      >
        <For each={props.options}>
          {(option, index) => (
            <div
              id={optionId(index())}
              role="option"
              tabIndex={-1}
              aria-selected={option.value === props.value ? 'true' : 'false'}
              aria-disabled={option.disabled === true ? 'true' : 'false'}
              classList={{ highlight: highlight() === index(), hinted: option.hint !== undefined }}
              onPointerMove={() => {
                if (option.disabled !== true) setHighlight(index());
              }}
              onClick={() => choose(index())}
              onKeyDown={onKeyDown}
            >
              {option.label}
              {option.hint !== undefined && <span class="hint">{option.hint}</span>}
            </div>
          )}
        </For>
      </div>
    </div>
  );
}
