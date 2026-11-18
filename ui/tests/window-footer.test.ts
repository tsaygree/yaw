// The settings window's footer (DESIGN.md §9.1, F10, F11): the Start with Windows toggle, Reset all with its
// confirmation text and the bar's message after the reply, and About with the version and Copy details. Every
// command is path-free and a new object. The module is pure (no Solid, no DOM); it is imported inside each test.
import { describe, expect, test } from 'vitest';
import brokenConfigJson from '../src/contract/fixtures/broken-config.json';
import normalJson from '../src/contract/fixtures/normal.json';
import type { Command } from '../src/contract/generated/Command';
import type { Snapshot } from '../src/contract/generated/Snapshot';

const normal = normalJson as Snapshot;
const brokenConfig = brokenConfigJson as Snapshot;

const DONE = 'All settings are back to their defaults.';

describe('window footer', () => {
  test('the Start with Windows toggle sends the other value', async () => {
    const { FOOTER, startCommand } = await import('../src/window/footer');
    expect(normal.config.startWithWindows).toBe(true);
    expect(startCommand(!normal.config.startWithWindows)).toStrictEqual({
      type: 'setStartWithWindows',
      on: false,
    });
    expect(startCommand(true)).toStrictEqual({ type: 'setStartWithWindows', on: true });
    expect(FOOTER).toStrictEqual({
      start: 'Start with Windows',
      saved: 'Changes are saved automatically.',
      reset: 'Reset all…',
      about: 'About YAW',
    });
  });

  test('Reset all sends exactly resetAll, then says so', async () => {
    const { RESET_DONE, confirmReset } = await import('../src/window/footer');
    const sent: Command[] = [];
    let reply: (snapshot: Snapshot) => void = () => {};
    const send = (command: Command) => {
      sent.push(command);
      return new Promise<Snapshot>((resolve) => {
        reply = resolve;
      });
    };
    const shown: string[] = [];
    const show = (text: string) => {
      shown.push(text);
    };
    const done = confirmReset(send, show);
    expect(sent).toStrictEqual([{ type: 'resetAll' }]);
    expect(shown).toStrictEqual([]);
    reply(normal);
    await done;
    expect(shown).toStrictEqual([DONE]);
    expect(RESET_DONE).toBe(DONE);
  });

  test('a failed Reset all shows nothing', async () => {
    const { confirmReset } = await import('../src/window/footer');
    const send = (_command: Command): Promise<Snapshot> => Promise.reject(new Error('bridge'));
    const shown: string[] = [];
    const show = (text: string) => {
      shown.push(text);
    };
    await expect(confirmReset(send, show)).resolves.toBeUndefined();
    expect(shown).toStrictEqual([]);
  });

  test('the Reset dialog names the real defaults', async () => {
    const { RESET, resetCommand } = await import('../src/window/footer');
    const c = brokenConfig.config;
    expect(c.schedule).toStrictEqual({ lightStart: '07:00', darkStart: '19:00' });
    expect(c.light.background.source).toBe('none');
    expect(c.dark.background.source).toBe('none');
    expect(RESET.body).toContain(`Light at ${c.schedule.lightStart}`);
    expect(RESET.body).toContain(`Dark at ${c.schedule.darkStart}`);
    expect(RESET.body).toContain("“Don't change” for both themes");
    expect(RESET).toStrictEqual({
      title: 'Reset all settings?',
      body: "The schedule and the backgrounds go back to their defaults: Light at 07:00, Dark at 19:00, and “Don't change” for both themes, so your own background comes back.",
      keeps: 'Start with Windows and your recent colors stay as they are.',
      confirm: 'Reset',
      cancel: 'Cancel',
    });
    expect(resetCommand()).toStrictEqual({ type: 'resetAll' });
  });

  test('About shows the version and what Copy details copies', async () => {
    const { ABOUT, aboutVersion, copyDetailsCommand } = await import('../src/window/footer');
    expect(aboutVersion(normal)).toBe('Version 0.1.0');
    expect(aboutVersion(normal)).toBe(`Version ${normal.version}`);
    expect(ABOUT).toStrictEqual({
      title: 'About YAW',
      name: 'YAW (Yet Another Wallpaper)',
      note: 'Copy details copies the version, the Windows build, current problems and your settings to the clipboard, for a bug report. Picture and folder paths are replaced by placeholders.',
      copy: 'Copy details',
      close: 'Close',
    });
    expect(copyDetailsCommand()).toStrictEqual({ type: 'copyDetails' });
    expect(Object.keys(copyDetailsCommand())).toStrictEqual(['type']);
  });

  test('commands are new objects', async () => {
    const { copyDetailsCommand, resetCommand, startCommand } = await import('../src/window/footer');
    (startCommand(true) as Record<string, unknown>).extra = 1;
    (resetCommand() as Record<string, unknown>).extra = 1;
    (copyDetailsCommand() as Record<string, unknown>).extra = 1;
    expect(startCommand(true)).toStrictEqual({ type: 'setStartWithWindows', on: true });
    expect(resetCommand()).toStrictEqual({ type: 'resetAll' });
    expect(copyDetailsCommand()).toStrictEqual({ type: 'copyDetails' });
  });
});
