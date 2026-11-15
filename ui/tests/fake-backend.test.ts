// The browser-mode fake backend (DESIGN.md §4.3): it serves a fixture snapshot, records every command and
// publishes emitted snapshots, with copies that keep the fixture, the caller and every listener apart.
import { describe, expect, test } from 'vitest';
import normalJson from '../src/contract/fixtures/normal.json';
import pausedJson from '../src/contract/fixtures/paused.json';
import type { Command } from '../src/contract/generated/Command';
import type { Snapshot } from '../src/contract/generated/Snapshot';

// The fixtures are written by the Rust core in the generated Snapshot shape; each call gives a fresh copy.
const fixture = (json: unknown): Snapshot => structuredClone(json) as Snapshot;
const normal = (): Snapshot => fixture(normalJson);
const paused = (): Snapshot => fixture(pausedJson);

type SetBackground = Extract<Command, { type: 'setBackground' }>;

const setBackground = (): SetBackground => ({
  type: 'setBackground',
  target: { kind: 'shared' },
  theme: 'light',
  settings: {
    source: 'color',
    mode: 'single',
    picture: { fit: 'fill', fill: '#FFFFFF' },
    pictureSlideshow: {
      includeSubfolders: false,
      intervalMinutes: 5,
      shuffle: false,
      fit: 'fill',
      fill: '#FFFFFF',
    },
    color: { value: '#123456' },
    colorSlideshow: { colors: ['#123456'], intervalMinutes: 5, shuffle: false },
  },
});

// Every command type of the contract, each pause kind once; no command carries a path.
const everyCommand = (): Command[] => [
  { type: 'getSnapshot' },
  { type: 'setSchedule', lightStart: '08:00', darkStart: '17:00' },
  setBackground(),
  { type: 'choosePicture', target: { kind: 'shared' }, theme: 'light' },
  { type: 'chooseFolder', target: { kind: 'shared' }, theme: 'light' },
  { type: 'switchNow', theme: 'light' },
  { type: 'backToSchedule' },
  { type: 'nextBackground' },
  { type: 'pause', kind: 'oneHour' },
  { type: 'pause', kind: 'nextSwitch' },
  { type: 'pause', kind: 'untilResumed' },
  { type: 'resume' },
  { type: 'setStartWithWindows', on: true },
  { type: 'resetAll' },
  { type: 'copyDetails' },
  { type: 'openBackgroundSettings' },
];

describe('fake backend', () => {
  test('getSnapshot returns fresh snapshots and isolates its input', async () => {
    const { createFakeBackend } = await import('../src/browser/fake-backend');
    const input = normal();
    const backend = createFakeBackend(input);
    input.status.text = 'changed after construction';
    input.config.schedule.lightStart = '00:00';

    const first = await backend.send({ type: 'getSnapshot' });
    expect(first).toStrictEqual(normalJson);
    expect(first).not.toBe(input);
    expect(first.status).not.toBe(input.status);
    expect(first.config).not.toBe(input.config);

    first.status.text = 'changed by the UI';
    first.config.schedule.darkStart = '23:59';
    const second = await backend.send({ type: 'getSnapshot' });
    expect(second).toStrictEqual(normalJson);
    expect(second).not.toBe(first);
    expect(second.status).not.toBe(first.status);
    expect(second.config).not.toBe(first.config);

    expect(backend.sent).toStrictEqual([{ type: 'getSnapshot' }, { type: 'getSnapshot' }]);
  });

  test('every command is recorded in order without simulating the engine', async () => {
    const { createFakeBackend } = await import('../src/browser/fake-backend');
    const backend = createFakeBackend(normal());
    let notified = 0;
    backend.onSnapshot(() => {
      notified += 1;
    });

    const commands = everyCommand();
    expect(new Set(commands.map((c) => c.type)).size).toBe(14);
    for (const command of commands) {
      const reply = await backend.send(command);
      expect(reply).toStrictEqual(normalJson);
      expect(reply.status.paused).toBe(false);
    }

    expect(backend.sent).toStrictEqual(everyCommand());
    expect(notified).toBe(0);
  });

  test('recorded commands are independent copies', async () => {
    const { createFakeBackend } = await import('../src/browser/fake-backend');
    const backend = createFakeBackend(normal());
    const command = setBackground();
    await backend.send(command);

    command.settings.colorSlideshow.colors.push('#654321');
    command.settings.picture.fit = 'tile';

    expect(backend.sent).toStrictEqual([setBackground()]);
    const recorded = backend.sent[0];
    if (recorded?.type !== 'setBackground') throw new Error('expected the recorded setBackground command');
    expect(recorded).not.toBe(command);
    expect(recorded.settings).not.toBe(command.settings);
    expect(recorded.settings.colorSlideshow.colors).not.toBe(command.settings.colorSlideshow.colors);
    expect(recorded.settings.picture).not.toBe(command.settings.picture);

    expect(await backend.send({ type: 'getSnapshot' })).toStrictEqual(normalJson);
  });

  test('emit replaces current state and isolates every listener', async () => {
    const { createFakeBackend } = await import('../src/browser/fake-backend');
    const backend = createFakeBackend(normal());
    const firstSeen: Snapshot[] = [];
    const secondSeen: Snapshot[] = [];
    backend.onSnapshot((snapshot: Snapshot) => {
      firstSeen.push(snapshot);
      snapshot.status.text = 'changed by the first listener';
      snapshot.config.schedule.lightStart = '00:00';
    });
    backend.onSnapshot((snapshot: Snapshot) => {
      secondSeen.push(snapshot);
    });
    expect(firstSeen).toHaveLength(0);
    expect(secondSeen).toHaveLength(0);

    const input = paused();
    backend.emit(input);
    expect(firstSeen).toHaveLength(1);
    expect(secondSeen).toHaveLength(1);
    expect(input).toStrictEqual(pausedJson);
    expect(secondSeen[0]).toStrictEqual(pausedJson);
    expect(secondSeen[0]).not.toBe(input);
    expect(secondSeen[0]).not.toBe(firstSeen[0]);
    expect(backend.sent).toStrictEqual([]);

    input.status.text = 'changed by the caller';
    input.config.schedule.darkStart = '23:59';
    expect(secondSeen[0]).toStrictEqual(pausedJson);

    const reply = await backend.send({ type: 'getSnapshot' });
    expect(reply).toStrictEqual(pausedJson);
    expect(backend.sent).toStrictEqual([{ type: 'getSnapshot' }]);
  });

  test('unsubscribe removes only its own registration', async () => {
    const { createFakeBackend } = await import('../src/browser/fake-backend');
    const backend = createFakeBackend(normal());
    let shared = 0;
    let other = 0;
    const sharedListener = () => {
      shared += 1;
    };
    const firstOff = backend.onSnapshot(sharedListener);
    const secondOff = backend.onSnapshot(sharedListener);
    backend.onSnapshot(() => {
      other += 1;
    });
    expect([shared, other]).toStrictEqual([0, 0]);

    backend.emit(normal());
    expect([shared, other]).toStrictEqual([2, 1]);

    firstOff();
    firstOff();
    backend.emit(paused());
    expect([shared, other]).toStrictEqual([3, 2]);

    secondOff();
    backend.emit(normal());
    expect([shared, other]).toStrictEqual([3, 3]);
  });
});
