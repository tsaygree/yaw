import { Show } from 'solid-js';
import type { Backend } from '../backend';
import type { ProblemView } from '../contract/generated/ProblemView';
import type { Snapshot } from '../contract/generated/Snapshot';
import type { Theme } from '../contract/generated/Theme';
import { Button } from '../controls/Button';
import { Chevron } from '../controls/icons';
import { BackgroundRows } from '../theme/BackgroundRows';
import { type Caches, previewFor, thumbnailsFor } from '../theme/cache';
import { matching } from '../theme/thumbnails';
import { previewOf } from '../theme/view';
import type { NoticeBar } from '../window/notices';
import { ProblemLines } from '../window/ProblemLines';
import { customizeCommand, undoUseSharedCommand, useSharedCommand } from './commands';
import { DisplayPreview } from './DisplayPreview';
import { customizeTitle, ownBackground, rows, usedSharedText } from './view';

const THEME_NAME: Record<Theme, string> = { light: 'Light', dark: 'Dark' };

/**
 * One listed display in a theme's Displays list (DESIGN.md §9.5): its preview, label and status. A display that
 * uses the column's settings offers Customize; a display with its own settings expands to its own editor and
 * "Use the settings above again", whose notice offers Undo.
 */
export function DisplayRow(props: {
  theme: Theme;
  displayKey: string;
  snapshot: Snapshot;
  send: Backend['send'];
  caches: Caches;
  bar: NoticeBar;
  problems: readonly ProblemView[];
  open: boolean;
  setOpen: (open: boolean) => void;
}) {
  const key = props.displayKey;
  const row = () => rows(props.snapshot, props.theme).find((candidate) => candidate.key === key);
  const display = () => props.snapshot.displays.find((candidate) => candidate.key === key);
  const own = () => ownBackground(props.snapshot.config, key, props.theme);
  const column = () => props.snapshot.config[props.theme].background;
  const view = () => display()?.[props.theme] ?? props.snapshot[props.theme];
  // The setting the display follows: its own, else the column's.
  const setting = () => own() ?? column();
  const thumbnails = (folder: string | null, includeSubfolders: boolean) =>
    thumbnailsFor(props.caches, props.theme, folder, includeSubfolders);
  const model = () => {
    const slideshow = setting().pictureSlideshow;
    const current = view().current;
    return previewOf(
      view(),
      matching(thumbnails(slideshow.folder, slideshow.includeSubfolders), setting()),
      current.kind === 'picture' ? previewFor(props.caches, props.theme, current.path) : null,
    );
  };
  const customize = () => {
    void props
      .send(customizeCommand(key, props.theme))
      .then(() => props.setOpen(true))
      .catch(() => {});
  };
  const useShared = (number: number) => {
    void props
      .send(useSharedCommand(key, props.theme))
      .then(() => {
        props.setOpen(false);
        props.bar.show(usedSharedText(number, props.theme), () => {
          void props
            .send(undoUseSharedCommand(key, props.theme))
            .then(() => props.setOpen(true))
            .catch(() => {});
        });
      })
      .catch(() => {});
  };
  const name = () => (
    <>
      <DisplayPreview model={model()} size={display()?.size ?? null} />
      <span class="dname">
        <span class="b">{row()?.label}</span>
        <span class="muted small">{row()?.status}</span>
      </span>
    </>
  );
  return (
    <Show when={row()}>
      {(current) => (
        <div
          class="drow"
          classList={{ own: current().own, follows: !current().own, off: !current().connected }}
        >
          <Show
            when={current().own}
            fallback={
              <div class="drow-head">
                {name()}
                <Button small title={customizeTitle(current().number, props.theme)} onClick={customize}>
                  Customize
                </Button>
              </div>
            }
          >
            <button
              type="button"
              class="drow-head"
              aria-expanded={props.open ? 'true' : 'false'}
              data-display={`${props.theme}:${current().number}`}
              title={`${props.open ? 'Hide' : 'Show'} display ${current().number}'s own ${THEME_NAME[props.theme]} settings`}
              onClick={() => props.setOpen(!props.open)}
            >
              {name()}
              <span class="chev" classList={{ up: props.open }}>
                <Chevron size={14} />
              </span>
            </button>
          </Show>
          <Show when={!(current().own && props.open)}>
            <div class="drow-problems">
              <ProblemLines problems={props.problems} at={props.theme} send={props.send} />
            </div>
          </Show>
          <Show when={current().own && props.open}>
            <div class="dedit">
              <BackgroundRows
                theme={props.theme}
                display={key}
                snapshot={props.snapshot}
                send={props.send}
                saved={setting}
                view={view}
                thumbnails={thumbnails}
                problems={() => props.problems}
              />
              <div class="dedit-foot">
                <button type="button" class="link" onClick={() => useShared(current().number)}>
                  Use the settings above again
                </button>
              </div>
            </div>
          </Show>
        </div>
      )}
    </Show>
  );
}
