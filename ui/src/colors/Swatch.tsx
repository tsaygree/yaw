import { Show } from 'solid-js';
import type { Color } from '../contract/generated/Color';
import { inkFor } from './color';
export function Swatch(props: { color: Color; selected: boolean; slideshow: boolean; onPick: () => void }) {
  const label = () =>
    props.color + (props.slideshow ? (props.selected ? ', click to remove' : ', click to add') : '');
  return (
    <button
      type="button"
      class="sw"
      classList={{ sel: !props.slideshow && props.selected }}
      title={label()}
      aria-label={label()}
      aria-pressed={props.selected}
      onClick={props.onPick}
    >
      <svg viewBox="0 0 26 26" aria-hidden="true">
        <rect width="26" height="26" fill={props.color} />
        <Show when={props.slideshow && props.selected}>
          <path d="m7 13 4 4 8-9" fill="none" stroke={inkFor(props.color)} stroke-width="2" />
        </Show>
      </svg>
    </button>
  );
}
