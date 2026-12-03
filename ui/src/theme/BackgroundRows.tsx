import { createSignal, Match, onCleanup, Show, Switch } from 'solid-js';
import type { Backend } from '../backend';
import { ColorRows } from '../colors/ColorRows';
import { writesFor } from '../colors/writes';
import type { Background } from '../contract/generated/Background';
import type { Mode } from '../contract/generated/Mode';
import type { ProblemView } from '../contract/generated/ProblemView';
import type { Snapshot } from '../contract/generated/Snapshot';
import type { Source } from '../contract/generated/Source';
import type { Target } from '../contract/generated/Target';
import type { Theme } from '../contract/generated/Theme';
import type { ThemeView } from '../contract/generated/ThemeView';
import type { Thumbnails } from '../contract/generated/Thumbnails';
import type { Choice } from '../controls/Segmented';
import { Segmented } from '../controls/Segmented';
import { ProblemRow } from '../window/ProblemLines';
import { themeFields } from '../window/problems';
import { setMode, setSource } from './edit';
import { createBackgroundEditor } from './editor';
import { PictureRows } from './PictureRows';
import { Timing } from './Timing';
import { matching } from './thumbnails';
import { fitChoices, hdrNote, spanNote } from './view';

const SOURCES: readonly Choice<Source>[] = [
  { value: 'none', label: "Don't change" },
  { value: 'picture', label: 'Picture' },
  { value: 'color', label: 'Color' },
];
const MODES: readonly Choice<Mode>[] = [
  { value: 'single', label: 'Single' },
  { value: 'slideshow', label: 'Slideshow' },
];

const COLUMN_NONE_NOTE =
  'YAW leaves the background to you in this period. When it starts, YAW puts back the background you had before ' +
  'YAW changed it. If you change the background yourself during this period, YAW keeps your change.';
const OWN_NONE_NOTE =
  'YAW leaves the background to you in this period. When it starts, YAW puts back the background you had on this ' +
  'display before YAW changed it. If you change the background yourself during this period, YAW keeps your change.';

/**
 * The background settings of one setting (DESIGN.md §9.2, §9.5): the column's shared settings (`display` null) or
 * a display's own. Edits show at once and go through the window's one write queue, to the setting's target.
 */
export function BackgroundRows(props: {
  theme: Theme;
  /** The display whose own settings these are; null for the column. */
  display: string | null;
  snapshot: Snapshot;
  send: Backend['send'];
  saved: () => Background;
  view: () => ThemeView;
  thumbnails: (folder: string | null, includeSubfolders: boolean) => Thumbnails | null;
  problems: () => readonly ProblemView[];
  /** Dims and locks the rows (DESIGN.md §9.5): the column's, while no connected display uses them. */
  locked?: boolean;
}) {
  const target: Target =
    props.display === null ? { kind: 'shared' } : { kind: 'display', key: props.display };
  const [revision, setRevision] = createSignal(0);
  const editor = createBackgroundEditor({
    theme: props.theme,
    background: props.saved,
    writes: writesFor(props.send),
    onChange: () => setRevision((n) => n + 1),
    target,
  });
  onCleanup(() => editor.dispose());
  const shown = () => {
    revision();
    return editor.shown();
  };
  const matched = () => {
    const slideshow = props.saved().pictureSlideshow;
    return matching(props.thumbnails(slideshow.folder, slideshow.includeSubfolders), props.saved());
  };
  const placed = () => themeFields(props.problems(), shown());
  return (
    <fieldset class="rows" classList={{ dim: props.locked === true }} disabled={props.locked === true}>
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
            <p class="note">{props.display === null ? COLUMN_NONE_NOTE : OWN_NONE_NOTE}</p>
          </div>
        </Match>
        <Match when={shown().source === 'picture'}>
          <PictureRows
            theme={props.theme}
            target={target}
            shown={shown}
            editor={editor}
            view={props.view()}
            matched={matched()}
            send={props.send}
            problems={placed().path}
            locked={props.locked === true}
            fitChoices={fitChoices(props.snapshot, props.theme, props.display)}
            notes={(fit) => [
              spanNote(props.snapshot, props.theme, props.display, fit),
              props.display === null ? null : hdrNote(shown(), props.view().pictures),
            ]}
          />
        </Match>
        <Match when={shown().source === 'color'}>
          <ColorRows
            theme={props.theme}
            background={props.saved}
            current={() => props.view().current}
            recent={props.snapshot.config.recentColors}
            send={props.send}
            target={target}
            locked={props.locked === true}
          />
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
    </fieldset>
  );
}
