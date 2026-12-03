import { createSignal, Match, Show, Switch } from 'solid-js';
import type { Backend } from '../backend';
import type { Snapshot } from '../contract/generated/Snapshot';
import type { Theme } from '../contract/generated/Theme';
import { Button } from '../controls/Button';
import { Moon, Sun } from '../controls/icons';
import { DisplaysList } from '../displays/DisplaysList';
import { splitDisplayProblems } from '../displays/problems';
import { notUsedNow, notUsedText, showList } from '../displays/view';
import type { NoticeBar } from '../window/notices';
import { ProblemRow } from '../window/ProblemLines';
import { place } from '../window/problems';
import { BackgroundRows } from './BackgroundRows';
import { type Caches, previewFor, thumbnailsFor } from './cache';
import { switchCommand } from './edit';
import { Preview } from './Preview';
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

/**
 * One theme's column (DESIGN.md §9.2, §9.5): the preview, the caption and the switch button, then the background
 * settings, then the Displays list while it shows. Edits show at once and go through the window's one write queue;
 * while no connected display uses its settings, they are locked.
 */
export function ThemeCard(props: {
  theme: Theme;
  snapshot: Snapshot;
  send: Backend['send'];
  caches: Caches;
  bar: NoticeBar;
}) {
  const saved = () => props.snapshot.config[props.theme].background;
  const view = () => props.snapshot[props.theme];
  const active = () => props.snapshot.status.theme === props.theme;
  const matched = () => {
    const slideshow = saved().pictureSlideshow;
    return matching(
      thumbnailsFor(props.caches, props.theme, slideshow.folder, slideshow.includeSubfolders),
      saved(),
    );
  };
  const preview = () => {
    const current = view().current;
    return current.kind === 'picture' ? previewFor(props.caches, props.theme, current.path) : null;
  };
  const action = () => switchAction(props.snapshot.status, props.theme);
  const cap = () => caption(saved(), view());
  // Which display rows are expanded; kept here so a row reopens after Undo even when the list was hidden.
  const [open, setOpen] = createSignal<ReadonlySet<string>>(new Set());
  const setRowOpen = (key: string, value: boolean) =>
    setOpen((keys) => {
      const next = new Set(keys);
      if (value) next.add(key);
      else next.delete(key);
      return next;
    });
  const split = () => splitDisplayProblems(place(props.snapshot.problems)[props.theme], props.snapshot);
  // The column's rows are locked while no connected display uses its settings (DESIGN.md §9.5).
  const locked = () => notUsedNow(props.snapshot, props.theme);
  return (
    <section class="card theme" classList={{ active: active() }}>
      <div class="th-top">
        <Preview
          theme={props.theme}
          model={previewOf(view(), matched(), preview())}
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
      <Show when={locked()}>
        <div class="scope">
          <span class="tag">Not used now</span>
          <span class="muted">{notUsedText(props.theme)}</span>
        </div>
        <ProblemRow at={props.theme} problems={split().column} send={props.send} />
      </Show>
      <BackgroundRows
        theme={props.theme}
        display={null}
        snapshot={props.snapshot}
        send={props.send}
        saved={saved}
        view={view}
        thumbnails={(folder, include) => thumbnailsFor(props.caches, props.theme, folder, include)}
        problems={() => (locked() ? [] : split().column)}
        locked={locked()}
      />
      <Show when={showList(props.snapshot)}>
        <DisplaysList
          theme={props.theme}
          snapshot={props.snapshot}
          send={props.send}
          caches={props.caches}
          bar={props.bar}
          problems={split().rows}
          open={open()}
          setOpen={setRowOpen}
        />
      </Show>
    </section>
  );
}
