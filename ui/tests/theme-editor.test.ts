// A theme column's background edits on top of the window's one write queue (DESIGN.md §9.2): what the column
// shows while writes are unanswered, the commands the edits produce and their order, settings built from the
// latest background when sent, edits queued together with the color controls' edits, the Empty space custom
// color, failures and disposal. The modules are pure (no Solid, no DOM); they are imported inside each test. The
// backend below is a small deferred test double, local to this file: a successful reply applies the command's
// path-free fields to its model before the reply resolves (as App's send sets the snapshot first); a rejected
// reply applies nothing. Microtasks are flushed, no timers.
import { describe, expect, test } from 'vitest';
import type { Background } from '../src/contract/generated/Background';
import type { Command } from '../src/contract/generated/Command';
import type { Theme } from '../src/contract/generated/Theme';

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

// Every key of a JSON-like value, at any depth.
const keysOf = (value: unknown): string[] => {
  if (typeof value !== 'object' || value === null) return [];
  return Object.entries(value).flatMap(([key, inner]) => [key, ...keysOf(inner)]);
};

// The light background of theme-edit.test.ts: both display-only paths set.
const pictureBackground = (): Background => ({
  source: 'picture',
  mode: 'slideshow',
  picture: { path: 'C:/Users/you/Pictures/Single/sun.jpg', fit: 'center', fill: '#102030' },
  pictureSlideshow: {
    folder: 'C:/Users/you/Pictures/Day',
    includeSubfolders: true,
    intervalMinutes: 15,
    shuffle: true,
    fit: 'tile',
    fill: '#405060',
  },
  color: { value: '#A1B2C3' },
  colorSlideshow: { colors: ['#0A0B0C', '#123456'], intervalMinutes: 30, shuffle: true },
});

// The same background as a color, single or slideshow.
const colorBackground = (mode: 'single' | 'slideshow'): Background => ({
  ...pictureBackground(),
  source: 'color',
  mode,
});

// The deferred backend: a model with a background per theme and the recent colors.
const backend = (light: Background, dark: Background = colorBackground('single'), recent: string[] = []) => {
  const model = { light, dark, recent };
  const sent: Command[] = [];
  const replies: Deferred[] = [];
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
    sent.push(structuredClone(command));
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
  const command = (index: number): Command => {
    const found = sent[index];
    if (found === undefined) throw new Error(`no command ${index}`);
    return found;
  };
  // A successful reply: the model changes first, then the reply resolves.
  const resolve = (index: number) => {
    apply(command(index));
    reply(index).resolve({ reply: index });
  };
  const reject = (index: number) => {
    reply(index).reject(new Error(`reply ${index} rejected`));
  };
  // The settings of a sent setBackground command.
  const settings = (index: number) => {
    const found = command(index);
    if (found.type !== 'setBackground') throw new Error(`command ${index} is ${found.type}`);
    return found.settings;
  };
  const types = () => sent.map((value) => value.type);
  // No command ever carries a path or a folder.
  const expectPathFree = () => {
    for (const value of sent) {
      for (const banned of ['path', 'folder']) expect(keysOf(value)).not.toContain(banned);
    }
  };
  return {
    model,
    sent,
    send,
    resolve,
    reject,
    command,
    settings,
    types,
    expectPathFree,
    maxOpen: () => maxOpen,
    get: (theme: Theme) => () => model[theme],
  };
};

describe('theme background editor', () => {
  test('shows the snapshot and ignores edits that change nothing', async () => {
    const { createBackgroundEditor } = await import('../src/theme/editor');
    const { setFit, setSubfolders } = await import('../src/theme/edit');
    const { createWrites } = await import('../src/colors/writes');
    const server = backend(pictureBackground());
    let changes = 0;
    const editor = createBackgroundEditor({
      theme: 'light',
      background: server.get('light'),
      writes: createWrites(server.send),
      onChange: () => {
        changes++;
      },
    });
    expect(editor.shown()).toEqual(server.model.light);

    editor.edit(setFit('pictureSlideshow', 'tile'));
    editor.edit(setSubfolders(true));
    await flush();
    expect(server.sent).toEqual([]);
    expect(changes).toBe(0);
    editor.dispose();
    server.expectPathFree();
  });

  test('shows rapid edits at once and sends one at a time, each built when sent', async () => {
    const { createBackgroundEditor } = await import('../src/theme/editor');
    const { setFit, setIntervalMinutes, setShuffle } = await import('../src/theme/edit');
    const { createWrites } = await import('../src/colors/writes');
    const server = backend(pictureBackground());
    let changes = 0;
    const editor = createBackgroundEditor({
      theme: 'light',
      background: server.get('light'),
      writes: createWrites(server.send),
      onChange: () => {
        changes++;
      },
    });

    editor.edit(setFit('pictureSlideshow', 'center'));
    editor.edit(setShuffle('pictureSlideshow', false));
    editor.edit(setIntervalMinutes('pictureSlideshow', 45));
    const shown = editor.shown();
    expect(shown.pictureSlideshow.fit).toBe('center');
    expect(shown.pictureSlideshow.shuffle).toBe(false);
    expect(shown.pictureSlideshow.intervalMinutes).toBe(45);
    expect(shown.picture.path).toBe(server.model.light.picture.path);
    expect(shown.pictureSlideshow.folder).toBe(server.model.light.pictureSlideshow.folder);
    expect(changes).toBe(3);
    expect(server.sent.length).toBe(1);
    expect(server.settings(0).pictureSlideshow).toStrictEqual({
      includeSubfolders: true,
      intervalMinutes: 15,
      shuffle: true,
      fit: 'center',
      fill: '#405060',
    });

    // The first reply's snapshot carries a change made outside the column.
    server.resolve(0);
    server.model.light = {
      ...server.model.light,
      colorSlideshow: { ...server.model.light.colorSlideshow, intervalMinutes: 99 },
    };
    await flush();
    expect(server.sent.length).toBe(2);
    expect(server.settings(1).pictureSlideshow.fit).toBe('center');
    expect(server.settings(1).pictureSlideshow.shuffle).toBe(false);
    expect(server.settings(1).pictureSlideshow.intervalMinutes).toBe(15);
    expect(server.settings(1).colorSlideshow.intervalMinutes).toBe(99);

    server.resolve(1);
    await flush();
    expect(server.sent.length).toBe(3);
    expect(server.settings(2).pictureSlideshow.fit).toBe('center');
    expect(server.settings(2).pictureSlideshow.shuffle).toBe(false);
    expect(server.settings(2).pictureSlideshow.intervalMinutes).toBe(45);
    expect(server.settings(2).colorSlideshow.intervalMinutes).toBe(99);

    server.resolve(2);
    await flush();
    expect(server.model.light.pictureSlideshow.fit).toBe('center');
    expect(server.model.light.pictureSlideshow.shuffle).toBe(false);
    expect(server.model.light.pictureSlideshow.intervalMinutes).toBe(45);
    expect(editor.shown()).toEqual(server.model.light);
    expect(changes).toBe(4);
    expect(server.maxOpen()).toBe(1);
    for (const index of [0, 1, 2]) {
      const command = server.command(index);
      expect(command.type).toBe('setBackground');
      if (command.type === 'setBackground') {
        expect(command.theme).toBe('light');
        expect(command.target).toStrictEqual({ kind: 'shared' });
      }
    }
    editor.dispose();
    server.expectPathFree();
  });

  test('queues with color edits on the same writes and keeps both', async () => {
    const { createBackgroundEditor } = await import('../src/theme/editor');
    const { setIntervalMinutes, setShuffle } = await import('../src/theme/edit');
    const { createWrites } = await import('../src/colors/writes');
    const { createColorEditor } = await import('../src/colors/editor');
    const { partOf } = await import('../src/colors/edit');
    const NEW = '#ABCDEF';
    const append = (part: { readonly value: string; readonly colors: readonly string[] }) => ({
      value: part.value,
      colors: [...part.colors, NEW],
    });
    const setup = () => {
      const server = backend(colorBackground('slideshow'));
      const writes = createWrites(server.send);
      const options = {
        theme: 'light' as const,
        background: server.get('light'),
        writes,
        onChange: () => {},
      };
      return { server, background: createBackgroundEditor(options), colors: createColorEditor(options) };
    };

    // (a) The background edit first, then a color edit.
    {
      const { server, background, colors } = setup();
      background.edit(setIntervalMinutes('colorSlideshow', 45));
      colors.edit(append);
      await flush();
      expect(server.sent.length).toBe(1);
      expect(server.settings(0).colorSlideshow).toStrictEqual({
        colors: ['#0A0B0C', '#123456'],
        intervalMinutes: 45,
        shuffle: true,
      });
      server.resolve(0);
      await flush();
      expect(server.settings(1).colorSlideshow).toStrictEqual({
        colors: ['#0A0B0C', '#123456', NEW],
        intervalMinutes: 45,
        shuffle: true,
      });
      server.resolve(1);
      await flush();
      expect(server.model.light.colorSlideshow).toStrictEqual({
        colors: ['#0A0B0C', '#123456', NEW],
        intervalMinutes: 45,
        shuffle: true,
      });
      expect(background.shown()).toEqual(server.model.light);
      expect(colors.shown()).toEqual(partOf(server.model.light));
      expect(server.maxOpen()).toBe(1);
      background.dispose();
      colors.dispose();
      server.expectPathFree();
    }

    // (b) The color edit first, then a background edit.
    {
      const { server, background, colors } = setup();
      colors.edit(append);
      background.edit(setShuffle('colorSlideshow', false));
      await flush();
      expect(server.sent.length).toBe(1);
      server.resolve(0);
      await flush();
      expect(server.settings(1).colorSlideshow).toStrictEqual({
        colors: ['#0A0B0C', '#123456', NEW],
        intervalMinutes: 30,
        shuffle: false,
      });
      server.resolve(1);
      await flush();
      expect(server.model.light.colorSlideshow).toStrictEqual({
        colors: ['#0A0B0C', '#123456', NEW],
        intervalMinutes: 30,
        shuffle: false,
      });
      expect(server.maxOpen()).toBe(1);
      background.dispose();
      colors.dispose();
      server.expectPathFree();
    }
  });

  test('empty space custom color sends the fill then the recent color', async () => {
    const { createBackgroundEditor } = await import('../src/theme/editor');
    const { createWrites } = await import('../src/colors/writes');
    const server = backend(pictureBackground(), colorBackground('single'), ['#123456']);
    const editor = createBackgroundEditor({
      theme: 'light',
      background: server.get('light'),
      writes: createWrites(server.send),
      onChange: () => {},
    });

    editor.fill('pictureSlideshow', '#ABCDEF');
    expect(editor.shown().pictureSlideshow.fill).toBe('#ABCDEF');
    await flush();
    expect(server.types()).toEqual(['setBackground']);
    expect(server.settings(0).pictureSlideshow.fill).toBe('#ABCDEF');
    server.resolve(0);
    await flush();
    expect(server.command(1)).toStrictEqual({ type: 'addRecentColor', color: '#ABCDEF' });
    server.resolve(1);
    await flush();
    expect(server.model.recent[0]).toBe('#ABCDEF');

    // The same color in another case: only the recent color.
    editor.fill('pictureSlideshow', '#abcdef');
    await flush();
    expect(server.types()).toEqual(['setBackground', 'addRecentColor', 'addRecentColor']);
    expect(server.command(2)).toStrictEqual({ type: 'addRecentColor', color: '#abcdef' });
    server.resolve(2);
    await flush();
    editor.dispose();
    server.expectPathFree();
  });

  test('a rejected write keeps later writes and the projection until idle', async () => {
    const { createBackgroundEditor } = await import('../src/theme/editor');
    const { setFit, setShuffle } = await import('../src/theme/edit');
    const { createWrites } = await import('../src/colors/writes');
    const server = backend(pictureBackground());
    const editor = createBackgroundEditor({
      theme: 'light',
      background: server.get('light'),
      writes: createWrites(server.send),
      onChange: () => {},
    });

    editor.edit(setFit('pictureSlideshow', 'center'));
    editor.edit(setShuffle('pictureSlideshow', false));
    await flush();
    server.reject(0);
    await flush();
    expect(server.sent.length).toBe(2);
    expect(server.settings(1).pictureSlideshow).toStrictEqual({
      includeSubfolders: true,
      intervalMinutes: 15,
      shuffle: false,
      fit: 'tile',
      fill: '#405060',
    });
    expect(editor.shown().pictureSlideshow.fit).toBe('center');
    expect(editor.shown().pictureSlideshow.shuffle).toBe(false);

    server.resolve(1);
    await flush();
    expect(editor.shown()).toEqual(server.model.light);
    expect(editor.shown().pictureSlideshow.shuffle).toBe(false);
    expect(editor.shown().pictureSlideshow.fit).toBe('tile');
    editor.dispose();
    server.expectPathFree();
  });

  test('disposal stops later edits but keeps accepted writes', async () => {
    const { createBackgroundEditor } = await import('../src/theme/editor');
    const { setFit, setShuffle, setMode } = await import('../src/theme/edit');
    const { createWrites } = await import('../src/colors/writes');
    const server = backend(pictureBackground());
    let changes = 0;
    const editor = createBackgroundEditor({
      theme: 'light',
      background: server.get('light'),
      writes: createWrites(server.send),
      onChange: () => {
        changes++;
      },
    });

    editor.edit(setFit('pictureSlideshow', 'center'));
    editor.edit(setShuffle('pictureSlideshow', false));
    await flush();
    expect(server.sent.length).toBe(1);

    editor.dispose();
    const atDispose = changes;
    editor.edit(setMode('single'));
    editor.fill('pictureSlideshow', '#ABCDEF');
    server.resolve(0);
    await flush();
    expect(server.sent.length).toBe(2);
    expect(server.settings(1).pictureSlideshow.shuffle).toBe(false);
    server.resolve(1);
    await flush();
    expect(server.types()).toEqual(['setBackground', 'setBackground']);
    expect(server.model.light.mode).toBe('slideshow');
    expect(server.model.recent).toEqual([]);
    expect(changes).toBe(atDispose);
    server.expectPathFree();
  });
});
