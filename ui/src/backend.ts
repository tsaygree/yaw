import type { Command } from './contract/generated/Command';
import type { PreviewImage } from './contract/generated/PreviewImage';
import type { Snapshot } from './contract/generated/Snapshot';
import type { Thumbnails } from './contract/generated/Thumbnails';

export interface Backend {
  /** Resolves the post-command full snapshot. */
  send(command: Command): Promise<Snapshot>;
  /** Listens for future full snapshots; returns an unsubscribe function. */
  onSnapshot(listener: (snapshot: Snapshot) => void): () => void;
  /** Listens for folder previews (`thumbnails` event); returns an unsubscribe function. */
  onThumbnails(listener: (payload: Thumbnails) => void): () => void;
  /** Listens for the current pictures' preview images (`preview` event); returns an unsubscribe function. */
  onPreview(listener: (payload: PreviewImage) => void): () => void;
}
