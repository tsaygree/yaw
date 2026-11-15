import type { JSX } from 'solid-js';

/** A push button: plain, small (`small`) or the accent action (`accent`). */
export function Button(props: {
  children: JSX.Element;
  onClick?: () => void;
  accent?: boolean;
  small?: boolean;
  disabled?: boolean;
  title?: string;
}) {
  return (
    <button
      type="button"
      class="btn"
      classList={{ accent: props.accent === true, sm: props.small === true }}
      disabled={props.disabled === true}
      title={props.title}
      onClick={() => props.onClick?.()}
    >
      {props.children}
    </button>
  );
}
