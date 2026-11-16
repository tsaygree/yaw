import type { JSX } from 'solid-js';
import { createEffect, createSignal, createUniqueId, on, onCleanup, onMount, Show } from 'solid-js';
import type { Color } from '../contract/generated/Color';
import { Button } from '../controls/Button';
import { createDraft } from '../controls/draft';
import { NumberInput } from '../controls/NumberInput';
import { hsvToRgb, parseHex, toHex } from './color';
import {
  atBrightness,
  atSpectrum,
  brightnessKey,
  dimOpacity,
  fraction,
  pickerColor,
  pickerFrom,
  spectrumKey,
  thumbAt,
  trackEnd,
  withChannel,
  withRgb,
} from './picker';
export function ColorPicker(props: {
  start: Color;
  action: 'done' | 'add';
  defaultMore?: boolean;
  onDone: (color: Color) => void;
  onCancel: () => void;
}) {
  const [state, setState] = createSignal(pickerFrom(props.start));
  const [more, setMore] = createSignal(props.defaultMore === true);
  const [revision, setRevision] = createSignal(0);
  const id = createUniqueId();
  let dialog: HTMLDialogElement | undefined;
  let finished = false;
  const previous = document.activeElement;
  const finish = (done: boolean) => {
    if (finished) return;
    finished = true;
    dialog?.close();
    if (done) props.onDone(pickerColor(state()));
    else props.onCancel();
  };
  const draft = createDraft({
    value: hsvToRgb(state()),
    parse: parseHex,
    format: toHex,
    equal: (a, b) => a.every((v, i) => v === b[i]),
    commit: (rgb) => {
      setState((old) => withRgb(old, rgb));
    },
    onChange: () => setRevision((n) => n + 1),
  });
  createEffect(
    on(
      () => state(),
      (value) => draft.sync(hsvToRgb(value)),
    ),
  );
  const text = () => {
    revision();
    return draft.text();
  };
  const invalid = () => {
    revision();
    return draft.invalid();
  };
  const captures = new Map<HTMLElement, number>();
  const release = (element: HTMLElement) => {
    const pointer = captures.get(element);
    if (pointer === undefined) return;
    captures.delete(element);
    if (element.hasPointerCapture(pointer)) element.releasePointerCapture(pointer);
  };
  const pointer = (
    spectrum: boolean,
  ): Pick<
    JSX.HTMLAttributes<HTMLDivElement>,
    'onPointerDown' | 'onPointerMove' | 'onPointerUp' | 'onPointerCancel' | 'onLostPointerCapture'
  > => {
    const update = (event: PointerEvent & { currentTarget: HTMLDivElement }) => {
      const box = event.currentTarget.getBoundingClientRect();
      const x = fraction(event.clientX, box.left, box.width);
      setState((old) =>
        spectrum ? atSpectrum(old, x, fraction(event.clientY, box.top, box.height)) : atBrightness(old, x),
      );
    };
    return {
      onPointerDown: (event) => {
        if (event.button !== 0 || captures.has(event.currentTarget)) return;
        event.preventDefault();
        event.currentTarget.focus();
        captures.set(event.currentTarget, event.pointerId);
        event.currentTarget.setPointerCapture(event.pointerId);
        update(event);
      },
      onPointerMove: (event) => {
        if (captures.get(event.currentTarget) === event.pointerId) update(event);
      },
      onPointerUp: (event) => {
        if (captures.get(event.currentTarget) === event.pointerId) {
          update(event);
          release(event.currentTarget);
        }
      },
      onPointerCancel: (event) => {
        if (captures.get(event.currentTarget) === event.pointerId) release(event.currentTarget);
      },
      onLostPointerCapture: (event) => {
        if (captures.get(event.currentTarget) === event.pointerId) captures.delete(event.currentTarget);
      },
    };
  };
  onMount(() => dialog?.showModal());
  onCleanup(() => {
    draft.dispose();
    for (const element of captures.keys()) release(element);
    finished = true;
    dialog?.close();
    if (previous instanceof HTMLElement && previous.isConnected) previous.focus();
  });
  return (
    <dialog
      ref={dialog}
      class="dialog"
      aria-label="Pick a custom color"
      onClose={() => finish(false)}
      onCancel={(event) => {
        event.preventDefault();
        finish(false);
      }}
    >
      <div class="dlg-body">
        <h2 class="dlg-title">Pick a custom color</h2>
        <div class="cp">
          <div
            class="cp-spec"
            role="slider"
            tabIndex={0}
            aria-label="Color spectrum"
            aria-valuemin={0}
            aria-valuemax={360}
            aria-valuenow={state().h}
            aria-valuetext={`Hue ${Math.round(state().h)} degrees, saturation ${Math.round(state().s * 100)} percent`}
            {...pointer(true)}
            onKeyDown={(event) => {
              const next = spectrumKey(state(), event.key);
              if (next) {
                event.preventDefault();
                setState(next);
              }
            }}
          >
            <svg width="100%" height="100%" aria-hidden="true">
              <defs>
                <linearGradient id={`${id}-hue`}>
                  <stop offset="0" stop-color="#FF0000" />
                  <stop offset="16.6667%" stop-color="#FFFF00" />
                  <stop offset="33.3333%" stop-color="#00FF00" />
                  <stop offset="50%" stop-color="#00FFFF" />
                  <stop offset="66.6667%" stop-color="#0000FF" />
                  <stop offset="83.3333%" stop-color="#FF00FF" />
                  <stop offset="100%" stop-color="#FF0000" />
                </linearGradient>
                <linearGradient id={`${id}-white`} x1="0" y1="0" x2="0" y2="1">
                  <stop offset="0" stop-color="#FFFFFF" stop-opacity="0" />
                  <stop offset="1" stop-color="#FFFFFF" />
                </linearGradient>
              </defs>
              <rect width="100%" height="100%" fill={`url(#${id}-hue)`} />
              <rect width="100%" height="100%" fill={`url(#${id}-white)`} />
              <rect width="100%" height="100%" fill="#000000" fill-opacity={dimOpacity(state())} />
              <circle
                cx={`${thumbAt(state()).x * 100}%`}
                cy={`${thumbAt(state()).y * 100}%`}
                r="8"
                fill="none"
                stroke="#000000"
                stroke-width="4"
              />
              <circle
                cx={`${thumbAt(state()).x * 100}%`}
                cy={`${thumbAt(state()).y * 100}%`}
                r="8"
                fill="none"
                stroke="#FFFFFF"
                stroke-width="2"
              />
            </svg>
          </div>
          <svg class="cp-prev" height="236" aria-label="New color above starting color">
            <title>New color above starting color</title>
            <rect width="100%" height="50%" fill={pickerColor(state())} />
            <rect y="50%" width="100%" height="50%" fill={props.start} />
          </svg>
        </div>
        <div
          class="cp-val"
          role="slider"
          tabIndex={0}
          aria-label="Brightness"
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={Math.round(state().v * 100)}
          aria-valuetext={`${Math.round(state().v * 100)} percent`}
          {...pointer(false)}
          onKeyDown={(event) => {
            const next = brightnessKey(state(), event.key);
            if (next) {
              event.preventDefault();
              setState(next);
            }
          }}
        >
          <svg width="100%" height="24" aria-hidden="true">
            <defs>
              <linearGradient id={`${id}-brightness`}>
                <stop offset="0" stop-color="#000000" />
                <stop offset="1" stop-color={trackEnd(state())} />
              </linearGradient>
            </defs>
            <rect y="4" width="100%" height="16" rx="8" fill={`url(#${id}-brightness)`} />
            <circle
              cx={`${state().v * 100}%`}
              cy="12"
              r="10"
              fill="var(--card-solid)"
              stroke="var(--stroke2)"
            />
            <circle cx={`${state().v * 100}%`} cy="12" r="6" fill="var(--accent)" />
          </svg>
        </div>
        <button
          type="button"
          class="cp-more-btn"
          aria-expanded={more()}
          onClick={() => setMore((value) => !value)}
        >
          <svg width="12" height="12" viewBox="0 0 12 12" aria-hidden="true">
            <path d={more() ? 'm2 8 4-4 4 4' : 'm2 4 4 4 4-4'} fill="none" stroke="currentColor" />
          </svg>
          {more() ? 'Less' : 'More'}
        </button>
        <Show when={more()}>
          <div class="cp-fields">
            <label for={`${id}-hex`}>Hex</label>
            <input
              id={`${id}-hex`}
              class="field"
              type="text"
              maxlength={7}
              value={text()}
              aria-invalid={invalid() ? 'true' : 'false'}
              spellcheck={false}
              autocomplete="off"
              onInput={(event) => draft.input(event.currentTarget.value)}
              onBlur={() => draft.release()}
              onKeyDown={(event) => {
                if (event.key === 'Enter') {
                  event.preventDefault();
                  draft.release();
                } else if (event.key === 'Escape') {
                  event.preventDefault();
                  event.stopPropagation();
                  draft.cancel();
                }
              }}
            />
            <span>Red</span>
            <NumberInput
              label="Red"
              min={0}
              max={255}
              value={hsvToRgb(state())[0]}
              onCommit={(value) => {
                setState((old) => withChannel(old, 0, value));
              }}
            />
            <span>Green</span>
            <NumberInput
              label="Green"
              min={0}
              max={255}
              value={hsvToRgb(state())[1]}
              onCommit={(value) => {
                setState((old) => withChannel(old, 1, value));
              }}
            />
            <span>Blue</span>
            <NumberInput
              label="Blue"
              min={0}
              max={255}
              value={hsvToRgb(state())[2]}
              onCommit={(value) => {
                setState((old) => withChannel(old, 2, value));
              }}
            />
          </div>
        </Show>
      </div>
      <div class="dlg-foot">
        <Button
          accent
          onClick={() => {
            draft.release();
            finish(true);
          }}
        >
          {props.action === 'done' ? 'Done' : 'Add'}
        </Button>
        <Button onClick={() => finish(false)}>Cancel</Button>
      </div>
    </dialog>
  );
}
