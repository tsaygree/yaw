import { For, Show } from 'solid-js';
import type { Strip } from './thumbnails';

/** The folder's first thumbnails, the current picture outlined, HDR ones badged, then "+N". */
export function ThumbStrip(props: { strip: Strip }) {
  return (
    <div class="thumbs">
      <For each={props.strip.items}>
        {(item) => (
          <span
            class="thumb"
            classList={{ cur: item.current, hdr: item.hdr, none: item.image === null }}
            title={item.name}
          >
            <Show when={item.image}>{(image) => <img src={image()} alt="" />}</Show>
          </span>
        )}
      </For>
      <Show when={props.strip.more > 0}>
        <span class="muted small">+{props.strip.more}</span>
      </Show>
    </div>
  );
}
