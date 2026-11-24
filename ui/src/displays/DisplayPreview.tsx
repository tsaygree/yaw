import { Match, Show, Switch } from 'solid-js';
import type { DisplaySize } from '../contract/generated/DisplaySize';
import type { Fit } from '../contract/generated/Fit';
import type { PreviewModel } from '../theme/view';
import { previewBox } from './preview';

const ASPECT: Record<Fit, 'xMidYMid slice' | 'xMidYMid meet' | 'none'> = {
  fill: 'xMidYMid slice',
  span: 'xMidYMid slice',
  tile: 'xMidYMid slice',
  fit: 'xMidYMid meet',
  center: 'xMidYMid meet',
  stretch: 'none',
};

/** A display row's small preview (DESIGN.md §9.5): what the display shows, in the display's shape. */
export function DisplayPreview(props: { model: PreviewModel; size: DisplaySize | null }) {
  const box = () => previewBox(props.size);
  const picture = () => (props.model.kind === 'picture' ? props.model : undefined);
  const color = () => (props.model.kind === 'color' ? props.model : undefined);
  return (
    <svg
      class="dpv"
      width={box().width}
      height={box().height}
      viewBox={`0 0 ${box().width} ${box().height}`}
      preserveAspectRatio="none"
      aria-hidden="true"
    >
      <Switch>
        <Match when={props.model.kind === 'own'}>
          <rect width={box().width} height={box().height} fill="#123F8F" />
        </Match>
        <Match when={color()}>
          {(model) => <rect width={box().width} height={box().height} fill={model().value} />}
        </Match>
        <Match when={picture()}>
          {(model) => (
            <>
              <rect width={box().width} height={box().height} fill={model().fill} />
              <Show when={model().image}>
                {(image) => (
                  <image
                    href={image()}
                    width={box().width}
                    height={box().height}
                    preserveAspectRatio={ASPECT[model().fit]}
                  />
                )}
              </Show>
            </>
          )}
        </Match>
        <Match when={props.model.kind === 'nothing'}>
          <rect width={box().width} height={box().height} fill="#3A3A3A" />
        </Match>
      </Switch>
    </svg>
  );
}
