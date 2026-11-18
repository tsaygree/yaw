import type { Backend } from '../backend';
import type { Command } from '../contract/generated/Command';
import type { PreviewImage } from '../contract/generated/PreviewImage';
import type { Snapshot } from '../contract/generated/Snapshot';
import type { Thumbnails } from '../contract/generated/Thumbnails';

export interface FakeBackend extends Backend {
  readonly sent: readonly Command[];
  emit(snapshot: Snapshot): void;
  emitThumbnails(payload: Thumbnails): void;
  emitPreview(payload: PreviewImage): void;
}

/** A fixture source and event double, without engine behavior. */
export function createFakeBackend(snapshot: Snapshot): FakeBackend {
  let current = structuredClone(snapshot);
  const sent: Command[] = [];
  const registrations = new Set<{ listener: (snapshot: Snapshot) => void }>();
  const thumbnails = new Set<{ listener: (payload: Thumbnails) => void }>();
  const previews = new Set<{ listener: (payload: PreviewImage) => void }>();
  return {
    sent,
    async send(command) {
      sent.push(structuredClone(command));
      return structuredClone(current);
    },
    onSnapshot(listener) {
      const registration = { listener };
      registrations.add(registration);
      return () => {
        registrations.delete(registration);
      };
    },
    onThumbnails(listener) {
      const registration = { listener };
      thumbnails.add(registration);
      return () => {
        thumbnails.delete(registration);
      };
    },
    emitThumbnails(value) {
      const copy = structuredClone(value);
      for (const { listener } of thumbnails) listener(structuredClone(copy));
    },
    onPreview(listener) {
      const registration = { listener };
      previews.add(registration);
      return () => {
        previews.delete(registration);
      };
    },
    emitPreview(value) {
      const copy = structuredClone(value);
      for (const { listener } of previews) listener(structuredClone(copy));
    },
    emit(value) {
      current = structuredClone(value);
      for (const { listener } of registrations) listener(structuredClone(current));
    },
  };
}
