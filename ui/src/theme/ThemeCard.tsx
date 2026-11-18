import { createSignal, Match, onCleanup, Show, Switch } from 'solid-js';
import type { Backend } from '../backend';
import { ColorRows } from '../colors/ColorRows';
import { writesFor } from '../colors/writes';
import type { Mode } from '../contract/generated/Mode';
import type { PreviewImage } from '../contract/generated/PreviewImage';
import type { Snapshot } from '../contract/generated/Snapshot';
import type { Source } from '../contract/generated/Source';
import type { Theme } from '../contract/generated/Theme';
import type { Thumbnails } from '../contract/generated/Thumbnails';
import { Button } from '../controls/Button';
import { Moon, Sun } from '../controls/icons';
import type { Choice } from '../controls/Segmented';
import { Segmented } from '../controls/Segmented';
import { ProblemRow } from '../window/ProblemLines';
import { place, themeFields } from '../window/problems';
import { setMode, setSource, switchCommand } from './edit';
import { createBackgroundEditor } from './editor';
import { PictureRows } from './PictureRows';
import { Preview } from './Preview';
import { Timing } from './Timing';
import { matching } from './thumbnails';
import {
  type Caption,
  caption,
  previewOf,
  rangeText,
  slideshowBadge,
  switchAction,
  switchLabel,
} from './view';

// The caption when it is of the given kind, else undefined.
function only<K extends Caption['kind']>(value: Caption, kind: K): Extract<Caption, { kind: K }> | undefined {
  return value.kind === kind ? (value as Extract<Caption, { kind: K }>) : undefined;
}

const SOURCES: readonly Choice<Source>[] = [
  { value: 'none', label: "Don't change" },
  { value: 'picture', label: 'Picture' },
  { value: 'color', label: 'Color' },
];
const MODES: readonly Choice<Mode>[] = [
  { value: 'single', label: 'Single' },
  { value: 'slideshow', label: 'Slideshow' },
];

/**
 * One theme's column (DESIGN.md §9.2): the preview, the caption and the switch button, then the background
 * settings. Edits show at once and go through the window's one write queue.
 */
export function ThemeCard(props: {
  theme: Theme;
  snapshot: Snapshot;
  send: Backend['send'];
  thumbnails: Thumbnails | null;
  preview: PreviewImage | null;
}) {
  const saved = () => props.snapshot.config[props.theme].background;
  const view = () => props.snapshot[props.theme];
  const active = () => props.snapshot.status.theme === props.theme;
  const [revision, setRevision] = createSignal(0);
  const editor = createBackgroundEditor({
    theme: props.theme,
    background: saved,
    writes: writesFor(props.send),
    onChange: () => setRevision((n) => n + 1),
  });
  onCleanup(() => editor.dispose());
  const shown = () => {
    revision();
    return editor.shown();
  };
  const matched = () => matching(props.thumbnails, saved());
  const action = () => switchAction(props.snapshot.status, props.theme);
  const cap = () => caption(saved(), view());
  const placed = () => themeFields(place(props.snapshot.problems)[props.theme], shown());
  return (
    <section class="card theme" classList={{ active: active() }}>
      <div class="th-top">
        <Preview
          theme={props.theme}
          model={previewOf(view(), matched(), props.preview)}
          badge={slideshowBadge(saved())}
        />
        <div class="th-info">
          <h2 class="th-name">
            {props.theme === 'light' ? <Sun size={20} /> : <Moon size={20} />}
            {props.theme === 'light' ? 'Light' : 'Dark'}
            <Show when={active()}>
              <span class="pill" classList={{ grey: props.snapshot.status.paused }}>
                {props.snapshot.status.paused ? 'On now, paused' : 'On now'}
              </span>
            </Show>
          </h2>
          <Show when={rangeText(props.snapshot.config.schedule, props.theme)}>
            {(text) => <div class="muted">{text()}</div>}
          </Show>
          <div class="pv-cap">
            <Switch>
              <Match when={cap().kind === 'own'}>Your own background</Match>
              <Match when={only(cap(), 'picture')}>
                {(picture) => (
                  <>
                    <span class="ell">{picture().name}</span>
                    <Show when={picture().hdr}>
                      <span class="tag">HDR</span>
                    </Show>
                  </>
                )}
              </Match>
              <Match when={only(cap(), 'color')}>
                {(color) => (
                  <>
                    <svg class="sw" viewBox="0 0 12 12" width="12" height="12" aria-hidden="true">
                      <rect width="12" height="12" fill={color().value} />
                    </svg>
                    {color().value}
                  </>
                )}
              </Match>
              <Match when={only(cap(), 'nothing')}>
                {(nothing) => <span class="warn">{nothing().why}</span>}
              </Match>
            </Switch>
          </div>
          <Button
            small
            disabled={action() === 'on'}
            onClick={() => {
              const value = action();
              if (value !== 'on') void props.send(switchCommand(value, props.theme)).catch(() => {});
            }}
          >
            {switchLabel(action(), props.theme)}
          </Button>
        </div>
      </div>
      <div class="rows">
        <div class="row">
          <div class="lbl">Background</div>
          <div>
            <Segmented
              label="Background"
              options={SOURCES}
              value={shown().source}
              onChange={(v) => editor.edit(setSource(v))}
            />
          </div>
        </div>
        <ProblemRow at={props.theme} problems={placed().background} send={props.send} />
        <Show when={shown().source !== 'none'}>
          <div class="row">
            <div class="lbl">Type</div>
            <div>
              <Segmented
                label="Type"
                options={MODES}
                value={shown().mode}
                onChange={(v) => editor.edit(setMode(v))}
              />
            </div>
          </div>
        </Show>
        <Switch>
          <Match when={shown().source === 'none'}>
            <div class="row full">
              <p class="note">
                YAW leaves the background to you in this period. When it starts, YAW puts back the background
                you had before YAW changed it. If you change the background yourself during this period, YAW
                keeps your change.
              </p>
            </div>
          </Match>
          <Match when={shown().source === 'picture'}>
            <PictureRows
              theme={props.theme}
              shown={shown}
              editor={editor}
              view={view()}
              matched={matched()}
              send={props.send}
              problems={placed().path}
            />
          </Match>
          <Match when={shown().source === 'color'}>
            <ColorRows theme={props.theme} snapshot={props.snapshot} send={props.send} />
            <Show when={shown().mode === 'slideshow'}>
              <div class="row">
                <div class="lbl">Change every</div>
                <Timing
                  part="colorSlideshow"
                  value={shown().colorSlideshow.intervalMinutes}
                  shuffle={shown().colorSlideshow.shuffle}
                  editor={editor}
                />
              </div>
            </Show>
          </Match>
        </Switch>
      </div>
    </section>
  );
}
