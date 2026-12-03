import { For, Show } from 'solid-js';
import type { Backend } from '../backend';
import type { Background } from '../contract/generated/Background';
import type { Fit } from '../contract/generated/Fit';
import type { ProblemView } from '../contract/generated/ProblemView';
import type { Target } from '../contract/generated/Target';
import type { Theme } from '../contract/generated/Theme';
import type { ThemeView } from '../contract/generated/ThemeView';
import type { Thumbnails } from '../contract/generated/Thumbnails';
import { Button } from '../controls/Button';
import { Dropdown } from '../controls/Dropdown';
import type { Choice } from '../controls/Segmented';
import { ProblemRow } from '../window/ProblemLines';
import { Checkbox } from './Checkbox';
import { EmptySpace } from './EmptySpace';
import { chooseCommand, setFit, setSubfolders } from './edit';
import type { BackgroundEditor } from './editor';
import { ThumbStrip } from './ThumbStrip';
import { Timing } from './Timing';
import { strip } from './thumbnails';
import { countText, showsEmptySpace } from './view';

// A path field: the chosen path (or "Not chosen") and Browse…, which asks Rust to open the dialog.
function PathField(props: { path: string | null; onBrowse: () => void }) {
  return (
    <div class="path">
      <span class="path-text" title={props.path ?? undefined}>
        <Show when={props.path} fallback={<span class="muted">Not chosen</span>}>
          {(path) => path()}
        </Show>
      </span>
      <Button onClick={props.onBrowse}>Browse…</Button>
    </div>
  );
}

/**
 * The rows of a picture background of one setting (the column's, or a display's own): the picture or folder, the
 * folder's pictures, timing, fit with its notes, and empty space.
 */
export function PictureRows(props: {
  theme: Theme;
  target: Target;
  shown: () => Background;
  editor: BackgroundEditor;
  view: ThemeView;
  matched: Thumbnails | null;
  send: Backend['send'];
  problems: readonly ProblemView[];
  fitChoices: readonly Choice<Fit>[];
  notes: (fit: Fit) => (string | null)[];
  locked: boolean;
}) {
  const part = () => (props.shown().mode === 'single' ? 'picture' : 'pictureSlideshow');
  const browse = (kind: 'picture' | 'folder') => {
    void props.send(chooseCommand(props.theme, kind, props.target)).catch(() => {});
  };
  return (
    <>
      <Show
        when={props.shown().mode === 'slideshow'}
        fallback={
          <>
            <div class="row">
              <div class="lbl">Picture</div>
              <PathField path={props.shown().picture.path} onBrowse={() => browse('picture')} />
            </div>
            <ProblemRow at={props.theme} problems={props.problems} send={props.send} />
          </>
        }
      >
        <div class="row">
          <div class="lbl">Folder</div>
          <PathField path={props.shown().pictureSlideshow.folder} onBrowse={() => browse('folder')} />
        </div>
        <ProblemRow at={props.theme} problems={props.problems} send={props.send} />
        <div class="row">
          <div class="lbl" />
          <div>
            <div class="folder-meta">
              <Show when={countText(props.view.pictures)}>
                {(text) => <span class="muted">{text()}</span>}
              </Show>
              <Checkbox
                label="Include subfolders"
                checked={props.shown().pictureSlideshow.includeSubfolders}
                onChange={(on) => props.editor.edit(setSubfolders(on))}
              />
            </div>
            <ThumbStrip strip={strip(props.matched, props.view.pictures, props.view.current)} />
          </div>
        </div>
        <div class="row">
          <div class="lbl">Change every</div>
          <Timing
            part="pictureSlideshow"
            value={props.shown().pictureSlideshow.intervalMinutes}
            shuffle={props.shown().pictureSlideshow.shuffle}
            editor={props.editor}
          />
        </div>
      </Show>
      <div class="row">
        <div class="lbl">Fit</div>
        <div>
          <Dropdown
            label="Fit"
            options={props.fitChoices}
            value={props.shown()[part()].fit}
            onChange={(v) => props.editor.edit(setFit(part(), v))}
            disabled={props.locked}
          />
        </div>
      </div>
      <For each={props.notes(props.shown()[part()].fit).filter((note): note is string => note !== null)}>
        {(note) => (
          <div class="row">
            <div class="lbl" />
            <p class="note">{note}</p>
          </div>
        )}
      </For>
      <Show when={showsEmptySpace(props.shown()[part()].fit)}>
        <div class="row">
          <div class="lbl">Empty space</div>
          <EmptySpace part={part()} fill={props.shown()[part()].fill} editor={props.editor} />
        </div>
      </Show>
    </>
  );
}
