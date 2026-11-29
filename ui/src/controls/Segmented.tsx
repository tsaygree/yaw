import { createUniqueId, For } from 'solid-js';

/** One choice of a segmented control or dropdown. */
export interface Choice<T extends string> {
  value: T;
  label: string;
  /** A short reason a dropdown shows under the label in its open list, for an option that can't be chosen. */
  hint?: string;
  disabled?: boolean;
}

/**
 * A segmented control: a group of radio buttons, so the arrow keys move the choice natively. It shows
 * `props.value` and reports a different enabled choice once; the native checked state never runs ahead of it.
 */
export function Segmented<T extends string>(props: {
  options: readonly Choice<T>[];
  value: T;
  onChange: (value: T) => void;
  label: string;
}) {
  const name = createUniqueId();
  let group: HTMLDivElement | undefined;
  // Puts every radio's checked state back to the value given.
  const restore = () => {
    for (const input of group?.querySelectorAll('input') ?? []) input.checked = input.value === props.value;
  };
  return (
    <div class="seg" role="radiogroup" aria-label={props.label} ref={group}>
      <For each={props.options}>
        {(option) => (
          <label>
            <input
              type="radio"
              name={name}
              value={option.value}
              checked={option.value === props.value}
              disabled={option.disabled === true}
              onChange={() => {
                if (option.disabled !== true && option.value !== props.value) props.onChange(option.value);
                restore();
              }}
            />
            {option.label}
          </label>
        )}
      </For>
    </div>
  );
}
