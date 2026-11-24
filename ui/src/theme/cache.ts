import type { PreviewImage } from '../contract/generated/PreviewImage';
import type { Snapshot } from '../contract/generated/Snapshot';
import type { Theme } from '../contract/generated/Theme';
import type { Thumbnails } from '../contract/generated/Thumbnails';

/** How many payloads that arrived before the snapshot asking for them a cache keeps (DESIGN.md §4.3). */
export const EARLY_KEPT = 8;

/** One theme × kind cache: the shown snapshot's demand, the entries it uses, and unmatched early entries. */
export interface PayloadCache<P> {
  readonly demand: readonly string[];
  readonly used: ReadonlyMap<string, P>;
  /** Newest first, at most EARLY_KEPT. */
  readonly early: readonly (readonly [string, P])[];
}

export function emptyCache<P>(): PayloadCache<P> {
  return { demand: [], used: new Map(), early: [] };
}

/** A payload for `id`: used when the shown snapshot asks for it, else the newest early entry. */
export function receive<P>(cache: PayloadCache<P>, id: string, payload: P): PayloadCache<P> {
  if (cache.demand.includes(id)) {
    const used = new Map(cache.used);
    used.set(id, payload);
    return { demand: cache.demand, used, early: cache.early };
  }
  const early: (readonly [string, P])[] = [[id, payload], ...cache.early.filter(([old]) => old !== id)];
  return { demand: cache.demand, used: cache.used, early: early.slice(0, EARLY_KEPT) };
}

/** A new shown demand: used entries it no longer asks for are dropped; early entries it asks for are used. */
export function show<P>(cache: PayloadCache<P>, demand: readonly string[]): PayloadCache<P> {
  const used = new Map<string, P>();
  for (const [id, payload] of cache.used) if (demand.includes(id)) used.set(id, payload);
  const early: (readonly [string, P])[] = [];
  for (const entry of cache.early) {
    if (demand.includes(entry[0])) used.set(entry[0], entry[1]);
    else early.push(entry);
  }
  return { demand: [...demand], used, early };
}

/** The used payload of `id`, else null. */
export function lookup<P>(cache: PayloadCache<P>, id: string): P | null {
  return cache.used.get(id) ?? null;
}

/** A folder preview's identity: its folder and its subfolder choice. */
export function folderId(folder: string, includeSubfolders: boolean): string {
  return JSON.stringify([folder, includeSubfolders]);
}

function unique(ids: (string | null)[]): string[] {
  const out: string[] = [];
  for (const id of ids) if (id !== null && !out.includes(id)) out.push(id);
  return out;
}

/** The folder previews `snapshot` asks for in `theme`: the column's picture slideshow, then each listed display's own. */
export function thumbnailDemand(snapshot: Snapshot, theme: Theme): string[] {
  const own = snapshot.displays.map(
    (display) => snapshot.config.displays[display.key]?.[theme]?.background ?? null,
  );
  return unique(
    [snapshot.config[theme].background, ...own].map((background) => {
      if (background === null || background.source !== 'picture' || background.mode !== 'slideshow')
        return null;
      const slideshow = background.pictureSlideshow;
      return slideshow.folder === null ? null : folderId(slideshow.folder, slideshow.includeSubfolders);
    }),
  );
}

/** The current pictures `snapshot` previews in `theme`: the column's, then each listed display's. */
export function previewDemand(snapshot: Snapshot, theme: Theme): string[] {
  return unique(
    [snapshot[theme].current, ...snapshot.displays.map((display) => display[theme].current)].map((current) =>
      current.kind === 'picture' ? current.path : null,
    ),
  );
}

export interface Caches {
  readonly thumbnails: Readonly<Record<Theme, PayloadCache<Thumbnails>>>;
  readonly previews: Readonly<Record<Theme, PayloadCache<PreviewImage>>>;
}

export const NO_CACHES: Caches = Object.freeze({
  thumbnails: Object.freeze({ light: emptyCache<Thumbnails>(), dark: emptyCache<Thumbnails>() }),
  previews: Object.freeze({ light: emptyCache<PreviewImage>(), dark: emptyCache<PreviewImage>() }),
});

/** The caches after `snapshot` is shown. */
export function showSnapshot(caches: Caches, snapshot: Snapshot): Caches {
  return {
    thumbnails: {
      light: show(caches.thumbnails.light, thumbnailDemand(snapshot, 'light')),
      dark: show(caches.thumbnails.dark, thumbnailDemand(snapshot, 'dark')),
    },
    previews: {
      light: show(caches.previews.light, previewDemand(snapshot, 'light')),
      dark: show(caches.previews.dark, previewDemand(snapshot, 'dark')),
    },
  };
}

export function receiveThumbnails(caches: Caches, payload: Thumbnails): Caches {
  const id = folderId(payload.folder, payload.includeSubfolders);
  return {
    thumbnails: {
      ...caches.thumbnails,
      [payload.theme]: receive(caches.thumbnails[payload.theme], id, payload),
    },
    previews: caches.previews,
  };
}

export function receivePreview(caches: Caches, payload: PreviewImage): Caches {
  return {
    thumbnails: caches.thumbnails,
    previews: {
      ...caches.previews,
      [payload.theme]: receive(caches.previews[payload.theme], payload.path, payload),
    },
  };
}

/** The shown thumbnails of a folder in `theme`, else null. */
export function thumbnailsFor(
  caches: Caches,
  theme: Theme,
  folder: string | null,
  includeSubfolders: boolean,
): Thumbnails | null {
  return folder === null ? null : lookup(caches.thumbnails[theme], folderId(folder, includeSubfolders));
}

/** The shown preview image of a picture in `theme`, else null. */
export function previewFor(caches: Caches, theme: Theme, path: string): PreviewImage | null {
  return lookup(caches.previews[theme], path);
}
