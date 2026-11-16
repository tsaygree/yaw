import { createSignal, createUniqueId, For, onCleanup, onMount, Show } from 'solid-js';
import type { Theme } from '../contract/generated/Theme';
import { Moon, Sun } from '../controls/icons';
import type { ScheduleEdit } from './edit';
import { formatTime, parseTime } from './time';
import { dragGap, labelOffsets, lightSegments, percentOf, pointerMinutes, TICKS } from './timeline';

export function Timeline(props: {
  edit: ScheduleEdit;
  revision: number;
  time: string;
  paused: boolean;
  finishTyping(): void;
}) {
  const id = createUniqueId();
  let root: SVGSVGElement | undefined;
  let active: number | null = null;
  const at = (theme: Theme) => {
    props.revision;
    return props.edit.at(theme);
  };
  const cancel = (event: PointerEvent) => {
    if (event.pointerId !== active) return;
    active = null;
    props.edit.cancelDrag();
  };
  const [width, setWidth] = createSignal(0);
  const measure = () => root?.getBoundingClientRect().width ?? 0;
  onMount(() => {
    setWidth(measure());
    if (typeof ResizeObserver !== 'function' || !root) return;
    const observer = new ResizeObserver(() => setWidth(measure()));
    observer.observe(root);
    onCleanup(() => observer.disconnect());
  });
  const offsets = () => labelOffsets(at('light'), at('dark'), width());
  onCleanup(() => {
    active = null;
    props.edit.cancelDrag();
  });
  return (
    <svg ref={root} class="tl" classList={{ dim: props.paused }} aria-hidden="true">
      <defs>
        <linearGradient id={`${id}-day`}>
          <stop offset="0" stop-color="#ffcb63" />
          <stop offset=".5" stop-color="#ffe9a6" />
          <stop offset="1" stop-color="#ffcb63" />
        </linearGradient>
        <clipPath id={`${id}-bar`}>
          <rect x="0" y="28" width="100%" height="14" rx="7" />
        </clipPath>
      </defs>
      <rect class="tl-bar" x="0" y="28" width="100%" height="14" rx="7" />
      <g clip-path={`url(#${id}-bar)`}>
        <For each={lightSegments(at('light'), at('dark'))}>
          {(segment) => (
            <rect
              class="tl-seg"
              x={percentOf(segment.from)}
              y="28"
              width={percentOf(segment.to - segment.from)}
              height="14"
              fill={`url(#${id}-day)`}
            />
          )}
        </For>
      </g>
      <Show when={parseTime(props.time) !== null}>
        <svg class="tl-now" x={percentOf(parseTime(props.time) ?? 0)}>
          <title>Now</title>
          <rect x="-1" y="24" width="2" height="22" rx="1" />
          <path d="M-5 18h10l-5 5z" />
        </svg>
      </Show>
      <For each={['light', 'dark'] as const}>
        {(theme) => (
          <svg
            class="tl-handle"
            x={percentOf(at(theme))}
            onPointerDown={(event) => {
              if (!event.isPrimary || event.button !== 0 || active !== null) return;
              props.finishTyping();
              props.edit.beginDrag(theme, dragGap(measure()));
              active = event.pointerId;
              try {
                event.currentTarget.setPointerCapture(event.pointerId);
              } catch {
                active = null;
                props.edit.cancelDrag();
              }
            }}
            onPointerMove={(event) => {
              if (active !== event.pointerId || !root) return;
              const rect = root.getBoundingClientRect();
              props.edit.drag(pointerMinutes(event.clientX, rect.left, rect.width));
            }}
            onPointerUp={(event) => {
              if (active !== event.pointerId) return;
              active = null;
              props.edit.endDrag();
            }}
            onPointerCancel={cancel}
            onLostPointerCapture={cancel}
          >
            <title>{`Drag to change when ${theme} starts`}</title>
            <circle class="ring" cy="35" r="15.5" />
            <circle class="disc" cy="35" r="14" />
            <g transform="translate(-8 27)">
              <Show when={theme === 'light'} fallback={<Moon />}>
                <Sun />
              </Show>
            </g>
            <text class="lbl" x={offsets()[theme]} y="16" text-anchor="middle">
              {formatTime(at(theme))}
            </text>
          </svg>
        )}
      </For>
      <g class="tl-ticks">
        <For each={TICKS}>
          {(tick) => (
            <text x={percentOf(tick.minutes)} y="66" text-anchor="middle">
              {tick.label}
            </text>
          )}
        </For>
      </g>
    </svg>
  );
}
