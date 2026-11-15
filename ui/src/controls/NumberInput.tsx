import { createEffect, createSignal, on, onCleanup } from 'solid-js';
import { createDraft, TYPING_DELAY_MS } from './draft';
import { parseWhole, stepWhole } from './number';

/**
 * A whole-number input (DESIGN.md §9.6): the typed text is a draft; a valid changed value is sent 300 ms after
 * typing stops or on release (Enter, or focus leaving), and an invalid one is marked and never sent.
 */
export function NumberInput(props: {
  value: number;
  min: number;
  max: number;
  label: string;
  onCommit: (value: number) => undefined | PromiseLike<unknown>;
}) {
  const [revision, setRevision] = createSignal(0);
  const draft = createDraft<number>({
    value: props.value,
    parse: (text) => parseWhole(text, props.min, props.max),
    format: String,
    commit: (value) => props.onCommit(value),
    delayMs: TYPING_DELAY_MS,
    onChange: () => setRevision((count) => count + 1),
  });
  createEffect(
    on(
      () => props.value,
      (value) => draft.sync(value),
      { defer: true },
    ),
  );
  onCleanup(() => draft.dispose());
  const text = () => {
    revision();
    return draft.text();
  };
  const invalid = () => {
    revision();
    return draft.invalid();
  };
  const step = (delta: number) =>
    draft.input(String(stepWhole(draft.text(), props.value, delta, props.min, props.max)));
  return (
    <input
      type="text"
      class="field num"
      inputmode="numeric"
      aria-label={props.label}
      aria-invalid={invalid() ? 'true' : 'false'}
      spellcheck={false}
      autocomplete="off"
      value={text()}
      onInput={(event) => draft.input(event.currentTarget.value)}
      onBlur={() => draft.release()}
      onKeyDown={(event) => {
        if (event.key === 'Enter') draft.release();
        else if (event.key === 'Escape') draft.cancel();
        else if (event.key === 'ArrowUp' || event.key === 'ArrowDown') {
          event.preventDefault();
          step(event.key === 'ArrowUp' ? 1 : -1);
        }
      }}
    />
  );
}
