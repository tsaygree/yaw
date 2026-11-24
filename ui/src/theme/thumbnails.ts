import type { Background } from '../contract/generated/Background';
import type { Current } from '../contract/generated/Current';
import type { PictureCount } from '../contract/generated/PictureCount';
import type { Thumbnails } from '../contract/generated/Thumbnails';
import { pictureName } from './view';

/** The payload when it belongs to the saved picture slideshow's folder and subfolder choice, else null. */
export function matching(payload: Thumbnails | null, background: Background): Thumbnails | null {
  const slideshow = background.pictureSlideshow;
  return payload !== null &&
    background.source === 'picture' &&
    background.mode === 'slideshow' &&
    slideshow.folder !== null &&
    payload.folder === slideshow.folder &&
    payload.includeSubfolders === slideshow.includeSubfolders
    ? payload
    : null;
}

export interface StripItem {
  path: string;
  name: string;
  hdr: boolean;
  image: string | null;
  current: boolean;
}
export interface Strip {
  items: StripItem[];
  more: number;
}

/** The thumbnail strip: the payload's pictures in order, the current one marked, and how many more there are. */
export function strip(payload: Thumbnails | null, count: PictureCount | null, current: Current): Strip {
  if (payload === null) return { items: [], more: 0 };
  const items = payload.pictures.map(
    (picture): StripItem => ({
      path: picture.path,
      name: pictureName(picture.path),
      hdr: picture.hdr,
      image: picture.image,
      current: current.kind === 'picture' && current.path === picture.path,
    }),
  );
  const more = count === null ? 0 : count.pictures - items.length;
  return { items, more: Math.max(more, 0) };
}
