import type { JSX } from 'solid-js';
import { Show, splitProps } from 'solid-js';
import { CloseIcon, InfoIcon, WarningIcon } from './icons';

/**
 * An info bar (DESIGN.md §9.6): an info or warning icon, the text, its buttons, and × when `onClose` is given. Other
 * attributes (a class, role, data attributes, event handlers) go to the bar itself.
 */
export function InfoBar(
  props: {
    kind: 'info' | 'warning';
    text: string;
    children?: JSX.Element;
    onClose?: () => void;
    class?: string;
  } & Omit<JSX.HTMLAttributes<HTMLDivElement>, 'children' | 'class' | 'classList'>,
) {
  const [own, rest] = splitProps(props, ['kind', 'text', 'children', 'onClose', 'class']);
  return (
    <div {...rest} class={`infobar ${own.kind}${own.class ? ` ${own.class}` : ''}`}>
      <Show when={own.kind === 'info'} fallback={<WarningIcon />}>
        <InfoIcon />
      </Show>
      <span class="grow">{own.text}</span>
      {own.children}
      <Show when={own.onClose}>
        {(close) => (
          <button type="button" class="bar-close" aria-label="Close" title="Close" onClick={() => close()()}>
            <CloseIcon />
          </button>
        )}
      </Show>
    </div>
  );
}
