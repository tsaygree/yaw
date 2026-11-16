import type { Command } from '../contract/generated/Command';
export type Send = (command: Command) => PromiseLike<unknown>;
export interface Writes {
  push(build: () => Command): void;
  busy(): boolean;
  onBusy(listener: (busy: boolean) => void): () => void;
}
export function createWrites(send: Send): Writes {
  const queue: (() => Command)[] = [];
  const listeners = new Set<(busy: boolean) => void>();
  let busy = false;
  const notify = (value: boolean) => {
    busy = value;
    for (const listener of listeners) listener(value);
  };
  const next = () => {
    const build = queue.shift();
    if (!build) {
      notify(false);
      return;
    }
    try {
      Promise.resolve(send(build())).then(next, next);
    } catch {
      next();
    }
  };
  return {
    push(build) {
      queue.push(build);
      if (!busy) {
        notify(true);
        next();
      }
    },
    busy: () => busy,
    onBusy(listener) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
  };
}
const queues = new WeakMap<Send, Writes>();
export function writesFor(send: Send): Writes {
  let writes = queues.get(send);
  if (!writes) {
    writes = createWrites(send);
    queues.set(send, writes);
  }
  return writes;
}
