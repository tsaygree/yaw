import { Show } from 'solid-js';

/** A toggle switch showing `checked`; a click reports the other state. `stateText` adds On or Off before it. */
export function Toggle(props: {
  checked: boolean;
  onChange: (next: boolean) => void;
  label: string;
  stateText?: boolean;
  disabled?: boolean;
}) {
  return (
    <button
      type="button"
      role="switch"
      class="tog"
      classList={{ on: props.checked }}
      aria-checked={props.checked ? 'true' : 'false'}
      aria-label={props.label}
      disabled={props.disabled === true}
      onClick={() => {
        if (props.disabled !== true) props.onChange(!props.checked);
      }}
    >
      <Show when={props.stateText === true}>
        <span>{props.checked ? 'On' : 'Off'}</span>
      </Show>
      <i />
    </button>
  );
}
