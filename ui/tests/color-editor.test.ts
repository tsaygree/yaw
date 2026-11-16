// A theme's color edits on top of the write queue (DESIGN.md §9.2): what the theme shows while writes are
// unanswered, the commands the edits produce and their order, settings built from the latest background when sent,
// the custom color's background and recent writes, failures, and disposal. The modules are pure (no Solid, no
// DOM); they are imported inside each test. The backend below is a small deferred test double, local to this file:
// a successful reply applies the command's path-free fields to its model before the reply resolves (as App's send
// sets the snapshot first); a rejected reply applies nothing. Microtasks are flushed, no timers.
import { describe, expect, test } from 'vitest';
import type { Background } from '../src/contract/generated/Background';
import type { Command } from '../src/contract/generated/Command';
import type { Theme } from '../src/contract/generated/Theme';

const A = '#A1B2C3';
const B = '#0A0B0C';
const C = '#123456';
const D = '#FEDCBA';
const X = '#708090';
const Y = '#1E3A8A';

interface Deferred {
  promise: Promise<unknown>;
  resolve: (value: unknown) => void;
  reject: (reason: unknown) => void;
}

const deferred = (): Deferred => {
  let resolve: (value: unknown) => void = () => {};
  let reject: (reason: unknown) => void = () => {};
  const promise = new Promise<unknown>((ok, fail) => {
    resolve = ok;
    reject = fail;
  });
  return { promise, resolve, reject };
};

// Lets settled replies reach the queue and the editors; enough microtask turns for a few promise chains.
const flush = async () => {
  for (let i = 0; i < 20; i++) await Promise.resolve();
};

// A synthetic background with both display-only paths set.
const background = (mode: 'single' | 'slideshow', value: string, colors: string[]): Background => ({
  source: 'color',
  mode,
  picture: { path: 'C:\\Users\\you\\Pictures\\Single\\sun.jpg', fit: 'center', fill: '#102030' },
  pictureSlideshow: {
    folder: 'C:\\Users\\you\\Pictures\\Day',
    includeSubfolders: true,
    intervalMinutes: 15,
    shuffle: true,
    fit: 'tile',
    fill: '#405060',
  },
  color: { value },
  colorSlideshow: { colors, intervalMinutes: 30, shuffle: true },
});

// `base` with only its color fields replaced.
const withColors = (base: Background, value: string, colors: string[]): Background => ({
  ...base,
  color: { value },
  colorSlideshow: { ...base.colorSlideshow, colors },
});

// Every key of a JSON-like value, at any depth.
const keysOf = (value: unknown): string[] => {
  if (typeof value !== 'object' || value === null) return [];
  return Object.entries(value).flatMap(([key, inner]) => [key, ...keysOf(inner)]);
};

const append = (color: string) => (part: { readonly value: string; readonly colors: readonly string[] }) => ({
  value: part.value,
  colors: [...part.colors, color],
});

// The deferred backend: a model with a background per theme and the recent colors.
const backend = (light: Background, dark: Background, recent: string[] = []) => {
  const model = { light, dark, recent };
  const sent: Command[] = [];
  const replies: Deferred[] = [];
  const answered = new Set<number>();
  let open = 0;
  let maxOpen = 0;

  const apply = (command: Command) => {
    if (command.type === 'setBackground') {
      const old = model[command.theme];
      const { settings } = command;
      model[command.theme] = {
        source: settings.source,
        mode: settings.mode,
        picture: { ...settings.picture, path: old.picture.path },
        pictureSlideshow: { ...settings.pictureSlideshow, folder: old.pictureSlideshow.folder },
        color: { ...settings.color },
        colorSlideshow: { ...settings.colorSlideshow, colors: [...settings.colorSlideshow.colors] },
      };
    } else if (command.type === 'addRecentColor') {
      const color = command.color.toUpperCase();
      model.recent = [color, ...model.recent.filter((old) => old.toUpperCase() !== color)].slice(0, 8);
    }
  };

  const send = (command: Command): PromiseLike<unknown> => {
    const copy: Command = structuredClone(command);
    sent.push(copy);
    const reply = deferred();
    replies.push(reply);
    open++;
    maxOpen = Math.max(maxOpen, open);
    return reply.promise.then(
      (value) => {
        open--;
        return value;
      },
      (reason: unknown) => {
        open--;
        throw reason;
      },
    );
  };

  const reply = (index: number): Deferred => {
    const found = replies[index];
    if (found === undefined) throw new Error(`no reply ${index}`);
    return found;
  };
  // A successful reply: the model changes first, then the reply resolves.
  const resolve = (index: number) => {
    const command = sent[index];
    if (command === undefined) throw new Error(`no command ${index}`);
    answered.add(index);
    apply(command);
    reply(index).resolve({ reply: index });
  };
  const reject = (index: number) => {
    answered.add(index);
    reply(index).reject(new Error(`reply ${index} rejected`));
  };
  // Answers every unanswered reply in order, flushing after each, until nothing is left.
  const drain = async () => {
    await flush();
    for (let index = 0; index < sent.length; index++) {
      if (index >= replies.length) break;
      if (answered.has(index)) continue;
      resolve(index);
      await flush();
    }
  };
  const types = () => sent.map((command) => command.type);
  const colorsSent = (index: number) => {
    const command = sent[index];
    return command?.type === 'setBackground' ? command.settings.colorSlideshow.colors : undefined;
  };
  return {
    model,
    sent,
    send,
    resolve,
    reject,
    drain,
    types,
    colorsSent,
    maxOpen: () => maxOpen,
    get: (theme: Theme) => () => model[theme],
  };
};

type Server = ReturnType<typeof backend>;

describe('color editor', () => {
  test('shows the snapshot and ignores no op edits', async () => {
    const { createColorEditor } = await import('../src/colors/editor');
    const { createWrites } = await import('../src/colors/writes');
    const server = backend(background('slideshow', X, [A, B]), background('single', Y, []));
    const writes = createWrites(server.send);
    let changes = 0;
    const editor = createColorEditor({
      theme: 'light',
      background: server.get('light'),
      writes,
      onChange: () => {
        changes++;
      },
    });
    expect(editor.shown()).toEqual({ value: X, colors: [A, B] });

    editor.edit(() => null);
    await flush();
    expect(server.sent).toEqual([]);
    expect(changes).toBe(0);
    expect(writes.busy()).toBe(false);

    // With no edit waiting, the theme shows the snapshot as it changes.
    server.model.light = withColors(server.model.light, D, [C]);
    expect(editor.shown()).toEqual({ value: D, colors: [C] });
    editor.dispose();
  });

  test('retains two rapid slideshow edits until the last reply', async () => {
    const { createColorEditor } = await import('../src/colors/editor');
    const { createWrites } = await import('../src/colors/writes');
    const server = backend(background('slideshow', X, []), background('single', Y, []));
    const writes = createWrites(server.send);
    let changes = 0;
    const editor = createColorEditor({
      theme: 'light',
      background: server.get('light'),
      writes,
      onChange: () => {
        changes++;
      },
    });

    editor.edit(append(A));
    expect(editor.shown().colors).toEqual([A]);
    expect(changes).toBeGreaterThan(0);
    editor.edit(append(B));
    expect(editor.shown().colors).toEqual([A, B]);
    await flush();
    expect(server.sent.length).toBe(1);
    expect(server.colorsSent(0)).toEqual([A]);

    // The first reply's snapshot has only A; the theme keeps showing both.
    server.resolve(0);
    await flush();
    expect(server.model.light.colorSlideshow.colors).toEqual([A]);
    expect(editor.shown().colors).toEqual([A, B]);
    expect(server.sent.length).toBe(2);
    expect(server.colorsSent(1)).toEqual([A, B]);
    expect(writes.busy()).toBe(true);

    server.resolve(1);
    await flush();
    expect(server.model.light.colorSlideshow.colors).toEqual([A, B]);
    expect(editor.shown().colors).toEqual([A, B]);
    expect(writes.busy()).toBe(false);
    expect(server.maxOpen()).toBe(1);

    // The edits are answered: the theme follows the snapshot again.
    server.model.light = withColors(server.model.light, X, [C]);
    expect(editor.shown().colors).toEqual([C]);
    editor.dispose();
  });

  test('retains three rapid edits and serializes both theme editors', async () => {
    const { createColorEditor } = await import('../src/colors/editor');
    const { writesFor } = await import('../src/colors/writes');
    const lightStart = background('slideshow', X, []);
    const darkStart = background('slideshow', Y, []);
    const server = backend(lightStart, darkStart);
    const options = (theme: Theme) => ({
      theme,
      background: server.get(theme),
      writes: writesFor(server.send),
      onChange: () => {},
    });
    const light = createColorEditor(options('light'));
    const dark = createColorEditor(options('dark'));

    light.edit(append(A));
    light.edit(append(B));
    light.edit(append(C));
    dark.edit(append(D));
    expect(light.shown()).toEqual({ value: X, colors: [A, B, C] });
    expect(dark.shown()).toEqual({ value: Y, colors: [D] });
    await flush();
    expect(server.sent.length).toBe(1);

    await server.drain();
    expect(
      server.sent.map((command) => (command.type === 'setBackground' ? command.theme : command.type)),
    ).toEqual(['light', 'light', 'light', 'dark']);
    expect([0, 1, 2, 3].map(server.colorsSent)).toEqual([[A], [A, B], [A, B, C], [D]]);
    expect(server.maxOpen()).toBe(1);
    expect(server.model.light).toEqual(withColors(lightStart, X, [A, B, C]));
    expect(server.model.dark).toEqual(withColors(darkStart, Y, [D]));
    expect(light.shown()).toEqual({ value: X, colors: [A, B, C] });
    expect(dark.shown()).toEqual({ value: Y, colors: [D] });
    for (const command of server.sent) {
      for (const banned of ['path', 'folder']) expect(keysOf(command)).not.toContain(banned);
    }
    light.dispose();
    dark.dispose();
  });

  test('builds queued settings from the latest background', async () => {
    const { createColorEditor } = await import('../src/colors/editor');
    const { createWrites } = await import('../src/colors/writes');
    const { addRecentColorCommand } = await import('../src/colors/edit');
    const server = backend(background('slideshow', X, [A]), background('single', Y, []));
    const writes = createWrites(server.send);
    const editor = createColorEditor({
      theme: 'light',
      background: server.get('light'),
      writes,
      onChange: () => {},
    });

    writes.push(() => addRecentColorCommand(D));
    editor.edit(append(B));
    await flush();
    expect(server.types()).toEqual(['addRecentColor']);

    // Before the held write is answered, the snapshot changes its other fields (and even its list).
    const latest: Background = {
      ...server.model.light,
      picture: { ...server.model.light.picture, fit: 'span', fill: '#111111' },
      pictureSlideshow: {
        ...server.model.light.pictureSlideshow,
        includeSubfolders: false,
        intervalMinutes: 45,
        shuffle: false,
        fit: 'stretch',
        fill: '#222222',
      },
      colorSlideshow: { colors: [C], intervalMinutes: 60, shuffle: false },
    };
    server.model.light = latest;
    server.resolve(0);
    await flush();

    expect(server.types()).toEqual(['addRecentColor', 'setBackground']);
    expect(server.sent[1]).toStrictEqual({
      type: 'setBackground',
      target: { kind: 'shared' },
      theme: 'light',
      settings: {
        source: 'color',
        mode: 'slideshow',
        picture: { fit: 'span', fill: '#111111' },
        pictureSlideshow: {
          includeSubfolders: false,
          intervalMinutes: 45,
          shuffle: false,
          fit: 'stretch',
          fill: '#222222',
        },
        color: { value: X },
        colorSlideshow: { colors: [A, B], intervalMinutes: 60, shuffle: false },
      },
    });
    expect(keysOf(server.sent[1])).not.toContain('path');
    expect(keysOf(server.sent[1])).not.toContain('folder');
    await server.drain();
    editor.dispose();
  });

  test('queues custom background before recents and skips a no op background', async () => {
    const { createColorEditor } = await import('../src/colors/editor');
    const { createWrites } = await import('../src/colors/writes');
    const setup = (start: Background, recent: string[]) => {
      const server: Server = backend(start, background('single', D, []), recent);
      const editor = createColorEditor({
        theme: 'light',
        background: server.get('light'),
        writes: createWrites(server.send),
        onChange: () => {},
      });
      return { server, editor };
    };

    // A new single color: its background first, the recent color only after that reply.
    {
      const { server, editor } = setup(background('single', X, []), [C]);
      editor.done(Y);
      expect(editor.shown().value).toBe(Y);
      await flush();
      expect(server.types()).toEqual(['setBackground']);
      const first = server.sent[0];
      expect(first?.type === 'setBackground' ? first.settings.color.value : null).toBe(Y);
      server.resolve(0);
      await flush();
      expect(server.sent[1]).toStrictEqual({ type: 'addRecentColor', color: Y });
      server.resolve(1);
      await flush();
      expect(server.model.light.color.value).toBe(Y);
      expect(server.model.recent).toEqual([Y, C]);
      expect(server.types()).toEqual(['setBackground', 'addRecentColor']);
      editor.dispose();
    }

    // The single color it already is (in another case): only the recent color.
    {
      const { server, editor } = setup(background('single', X, []), [C]);
      editor.done(X.toLowerCase());
      await server.drain();
      expect(server.types()).toEqual(['addRecentColor']);
      expect(server.model.recent).toEqual([X, C]);
      editor.dispose();
    }

    // A color already in the slideshow: only the recent color.
    {
      const { server, editor } = setup(background('slideshow', X, [A, B]), []);
      editor.done(A);
      await server.drain();
      expect(server.types()).toEqual(['addRecentColor']);
      expect(server.model.light.colorSlideshow.colors).toEqual([A, B]);
      expect(server.model.recent).toEqual([A]);
      editor.dispose();
    }

    // A new slideshow color: appended once, before its recent write.
    {
      const { server, editor } = setup(background('slideshow', X, [A, B]), []);
      editor.done(C);
      expect(editor.shown().colors).toEqual([A, B, C]);
      await flush();
      expect(server.types()).toEqual(['setBackground']);
      expect(server.colorsSent(0)).toEqual([A, B, C]);
      await server.drain();
      expect(server.types()).toEqual(['setBackground', 'addRecentColor']);
      expect(server.model.light.colorSlideshow.colors).toEqual([A, B, C]);
      expect(server.model.recent).toEqual([C]);
      editor.dispose();
    }
  });

  test('survives rejection and clears failed projection on idle', async () => {
    const { createColorEditor } = await import('../src/colors/editor');
    const { createWrites } = await import('../src/colors/writes');

    // The first of two edits is rejected; the second still carries both and saves them.
    {
      const server = backend(background('slideshow', X, []), background('single', Y, []));
      const writes = createWrites(server.send);
      const editor = createColorEditor({
        theme: 'light',
        background: server.get('light'),
        writes,
        onChange: () => {},
      });
      editor.edit(append(A));
      editor.edit(append(B));
      await flush();
      server.reject(0);
      await flush();
      expect(server.model.light.colorSlideshow.colors).toEqual([]);
      expect(editor.shown().colors).toEqual([A, B]);
      expect(server.colorsSent(1)).toEqual([A, B]);
      server.resolve(1);
      await flush();
      expect(server.model.light.colorSlideshow.colors).toEqual([A, B]);
      expect(editor.shown().colors).toEqual([A, B]);
      expect(writes.busy()).toBe(false);
      editor.dispose();
    }

    // A custom color whose background and recent writes are both rejected: the snapshot shows again.
    {
      const server = backend(background('single', X, []), background('single', Y, []), [C]);
      const writes = createWrites(server.send);
      let changes = 0;
      const editor = createColorEditor({
        theme: 'light',
        background: server.get('light'),
        writes,
        onChange: () => {
          changes++;
        },
      });
      editor.done(D);
      expect(editor.shown().value).toBe(D);
      await flush();
      expect(server.types()).toEqual(['setBackground']);
      server.reject(0);
      await flush();
      expect(server.types()).toEqual(['setBackground', 'addRecentColor']);
      expect(writes.busy()).toBe(true);
      const before = changes;
      server.reject(1);
      await flush();
      expect(writes.busy()).toBe(false);
      expect(editor.shown()).toEqual({ value: X, colors: [] });
      expect(changes).toBeGreaterThan(before);
      expect(server.model.light.color.value).toBe(X);
      expect(server.model.recent).toEqual([C]);
      editor.dispose();
    }
  });

  test('disposal preserves accepted writes and stops later activity', async () => {
    const { createColorEditor } = await import('../src/colors/editor');
    const { createWrites } = await import('../src/colors/writes');
    const server = backend(background('slideshow', X, []), background('single', Y, []));
    const writes = createWrites(server.send);
    let changes = 0;
    const editor = createColorEditor({
      theme: 'light',
      background: server.get('light'),
      writes,
      onChange: () => {
        changes++;
      },
    });
    editor.edit(append(A));
    editor.edit(append(B));
    await flush();
    expect(server.sent.length).toBe(1);

    editor.dispose();
    const atDispose = changes;
    editor.edit(append(C));
    editor.done(D);
    await server.drain();

    expect(server.types()).toEqual(['setBackground', 'setBackground']);
    expect([0, 1].map(server.colorsSent)).toEqual([[A], [A, B]]);
    expect(server.model.light.colorSlideshow.colors).toEqual([A, B]);
    expect(server.model.recent).toEqual([]);
    expect(writes.busy()).toBe(false);
    expect(changes).toBe(atDispose);
  });
});
