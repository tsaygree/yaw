// Copy details in About (DESIGN.md §9.1, F11): the button stays enabled, so it keeps keyboard focus while the request
// runs, and a press during the request sends nothing. Failures stay silent (§4.5). The module is imported inside each
// test.
import { describe, expect, test } from 'vitest';
import normalJson from '../src/contract/fixtures/normal.json';
import type { Command } from '../src/contract/generated/Command';
import type { Snapshot } from '../src/contract/generated/Snapshot';

const normal = normalJson as Snapshot;

// A send whose replies the test settles by hand, in order.
function handSend() {
  const sent: Command[] = [];
  const replies: { resolve: (snapshot: Snapshot) => void; reject: (reason: Error) => void }[] = [];
  const send = (command: Command) => {
    sent.push(command);
    return new Promise<Snapshot>((resolve, reject) => {
      replies.push({ resolve, reject });
    });
  };
  return { send, sent, replies };
}

describe('Copy details', () => {
  test('one press sends exactly copyDetails, at once', async () => {
    const { createCopyDetails } = await import('../src/window/footer');
    const { send, sent, replies } = handSend();
    const done = createCopyDetails(send)();
    expect(sent).toStrictEqual([{ type: 'copyDetails' }]);
    replies[0]?.resolve(normal);
    await expect(done).resolves.toBeUndefined();
    expect(sent).toHaveLength(1);
  });

  test('a press while the request runs sends nothing and resolves at once', async () => {
    const { createCopyDetails } = await import('../src/window/footer');
    const { send, sent, replies } = handSend();
    const press = createCopyDetails(send);
    const first = press();
    await expect(press()).resolves.toBeUndefined();
    expect(sent).toHaveLength(1);
    replies[0]?.resolve(normal);
    await first;
    expect(sent).toHaveLength(1);
  });

  test('after the reply a press sends again', async () => {
    const { createCopyDetails } = await import('../src/window/footer');
    const { send, sent, replies } = handSend();
    const press = createCopyDetails(send);
    const first = press();
    replies[0]?.resolve(normal);
    await first;
    const second = press();
    expect(sent).toStrictEqual([{ type: 'copyDetails' }, { type: 'copyDetails' }]);
    expect(sent[1]).not.toBe(sent[0]);
    replies[1]?.resolve(normal);
    await second;
  });

  test('after a rejected send a press sends again', async () => {
    const { createCopyDetails } = await import('../src/window/footer');
    const { send, sent, replies } = handSend();
    const press = createCopyDetails(send);
    const first = press();
    replies[0]?.reject(new Error('bridge'));
    await expect(first).resolves.toBeUndefined();
    const second = press();
    expect(sent).toHaveLength(2);
    replies[1]?.resolve(normal);
    await second;
  });

  test('after a send that throws a press sends again', async () => {
    const { createCopyDetails } = await import('../src/window/footer');
    const sent: Command[] = [];
    const send = (command: Command) => {
      sent.push(command);
      if (sent.length === 1) throw new Error('bridge');
      return Promise.resolve(normal);
    };
    const press = createCopyDetails(send);
    await expect(press()).resolves.toBeUndefined();
    await expect(press()).resolves.toBeUndefined();
    expect(sent).toHaveLength(2);
  });

  test('each dialog has its own running request', async () => {
    const { createCopyDetails } = await import('../src/window/footer');
    const { send, sent, replies } = handSend();
    const first = createCopyDetails(send)();
    const second = createCopyDetails(send)();
    expect(sent).toHaveLength(2);
    replies[0]?.resolve(normal);
    replies[1]?.resolve(normal);
    await Promise.all([first, second]);
  });
});
