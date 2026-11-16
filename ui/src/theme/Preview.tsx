import { createUniqueId, Match, Show, Switch } from 'solid-js';
import type { Fit } from '../contract/generated/Fit';
import type { Theme } from '../contract/generated/Theme';
import type { PreviewModel } from './view';

// Where an image goes in the 160 × 90 preview for each fit (tile has its own pattern). Center and the rest are
// approximate: a thumbnail doesn't carry the picture's size.
const PLACEMENT: Record<
  Exclude<Fit, 'tile'>,
  {
    x: number;
    y: number;
    w: number;
    h: number;
    aspect: 'xMidYMid slice' | 'xMidYMid meet' | 'none';
  }
> = {
  fill: { x: 0, y: 0, w: 160, h: 90, aspect: 'xMidYMid slice' },
  span: { x: 0, y: 0, w: 160, h: 90, aspect: 'xMidYMid slice' },
  fit: { x: 0, y: 0, w: 160, h: 90, aspect: 'xMidYMid meet' },
  stretch: { x: 0, y: 0, w: 160, h: 90, aspect: 'none' },
  center: { x: 40, y: 22.5, w: 80, h: 45, aspect: 'xMidYMid meet' },
};

// The model when it is of the given kind, else undefined.
function only<K extends PreviewModel['kind']>(
  model: PreviewModel,
  kind: K,
): Extract<PreviewModel, { kind: K }> | undefined {
  return model.kind === kind ? (model as Extract<PreviewModel, { kind: K }>) : undefined;
}

/** A small picture of the desktop: the background, a window and the taskbar in the theme's colors. */
export function Preview(props: { theme: Theme; model: PreviewModel; badge: boolean }) {
  const gradient = createUniqueId();
  const pattern = createUniqueId();
  const scheme = () => (props.theme === 'light' ? 't-light' : 't-dark');
  return (
    <div class="pv">
      <svg class="bg" viewBox="0 0 160 90" preserveAspectRatio="none" aria-hidden="true">
        <Switch>
          <Match when={props.model.kind === 'own'}>
            <defs>
              <radialGradient id={gradient}>
                <stop offset="0" stop-color="#8FD3FF" />
                <stop offset=".22" stop-color="#2F86D8" />
                <stop offset=".48" stop-color="#123F8F" />
                <stop offset=".75" stop-color="#071A42" />
                <stop offset="1" stop-color="#030B1F" />
              </radialGradient>
            </defs>
            <rect width="160" height="90" fill={`url(#${gradient})`} />
          </Match>
          <Match when={only(props.model, 'color')}>
            {(model) => <rect width="160" height="90" fill={model().value} />}
          </Match>
          <Match when={only(props.model, 'picture')}>
            {(model) => (
              <>
                <rect width="160" height="90" fill={model().fill} />
                <Show
                  when={model().image}
                  fallback={
                    <g fill="none" stroke="#8A8A8A" stroke-width="1.5" stroke-linejoin="round">
                      <rect x="118" y="30" width="24" height="18" rx="2" />
                      <circle cx="125" cy="36" r="2" />
                      <path d="m120 46 7-7 5 5 3-3 5 5" />
                    </g>
                  }
                >
                  {(image) => {
                    const place = () => {
                      const fit = model().fit;
                      return PLACEMENT[fit === 'tile' ? 'fill' : fit];
                    };
                    return (
                      <Show
                        when={model().fit === 'tile'}
                        fallback={
                          <image
                            href={image()}
                            x={place().x}
                            y={place().y}
                            width={place().w}
                            height={place().h}
                            preserveAspectRatio={place().aspect}
                          />
                        }
                      >
                        <defs>
                          <pattern id={pattern} patternUnits="userSpaceOnUse" width="40" height="22.5">
                            <image
                              href={image()}
                              width="40"
                              height="22.5"
                              preserveAspectRatio="xMidYMid slice"
                            />
                          </pattern>
                        </defs>
                        <rect width="160" height="90" fill={`url(#${pattern})`} />
                      </Show>
                    );
                  }}
                </Show>
              </>
            )}
          </Match>
          <Match when={props.model.kind === 'nothing'}>
            <rect width="160" height="90" fill="#3A3A3A" />
          </Match>
        </Switch>
      </svg>
      <div class={`mini-win ${scheme()}`} aria-hidden="true">
        <span class="mt" />
        <span class="ml" />
        <span class="ml short" />
        <span class="ml" />
      </div>
      <div class={`mini-tb ${scheme()}`} aria-hidden="true">
        <i />
        <i />
        <i />
        <i />
        <i />
      </div>
      <Show when={props.badge}>
        <span class="pv-badge" aria-hidden="true">
          Slideshow preview
        </span>
      </Show>
    </div>
  );
}
