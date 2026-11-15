import type { Backend } from '../backend';
import type { Command } from '../contract/generated/Command';
import type { Snapshot } from '../contract/generated/Snapshot';

export interface FakeBackend extends Backend {
  readonly sent: readonly Command[];
  emit(snapshot: Snapshot): void;
}

/** A fixture source and event double, without engine behavior. */
export function createFakeBackend(snapshot: Snapshot): FakeBackend {
  let current = structuredClone(snapshot);
  const sent: Command[] = [];
  const registrations = new Set<{ listener: (snapshot: Snapshot) => void }>();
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
    emit(value) {
      current = structuredClone(value);
      for (const { listener } of registrations) listener(structuredClone(current));
    },
  };
}
