import type { Command } from './contract/generated/Command';
import type { Snapshot } from './contract/generated/Snapshot';

export interface Backend {
  /** Resolves the post-command full snapshot. */
  send(command: Command): Promise<Snapshot>;
  /** Listens for future full snapshots; returns an unsubscribe function. */
  onSnapshot(listener: (snapshot: Snapshot) => void): () => void;
}
