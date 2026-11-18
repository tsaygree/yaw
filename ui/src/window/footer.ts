// The texts and commands of the window's footer (DESIGN.md §9.1, F10, F11). Pure: no Solid, no DOM.
import type { Backend } from '../backend';
import type { Command } from '../contract/generated/Command';
import type { Snapshot } from '../contract/generated/Snapshot';

export const FOOTER = {
  start: 'Start with Windows',
  saved: 'Changes are saved automatically.',
  reset: 'Reset all…',
  about: 'About YAW',
} as const;

export const RESET = {
  title: 'Reset all settings?',
  body: "The schedule and the backgrounds go back to their defaults: Light at 07:00, Dark at 19:00, and “Don't change” for both themes, so your own background comes back.",
  keeps: 'Start with Windows and your recent colors stay as they are.',
  confirm: 'Reset',
  cancel: 'Cancel',
} as const;

export const RESET_DONE = 'All settings are back to their defaults.';

export const ABOUT = {
  title: 'About YAW',
  name: 'YAW (Yet Another Wallpaper)',
  note: 'Copy details copies the version, the Windows build, current problems and your settings to the clipboard, for a bug report. Picture and folder paths are replaced by placeholders.',
  copy: 'Copy details',
  close: 'Close',
} as const;

export function startCommand(on: boolean): Command {
  return { type: 'setStartWithWindows', on };
}

export function resetCommand(): Command {
  return { type: 'resetAll' };
}

export function copyDetailsCommand(): Command {
  return { type: 'copyDetails' };
}

export function aboutVersion(snapshot: Snapshot): string {
  return `Version ${snapshot.version}`;
}

/** Sends Reset all and, after its reply, shows the result. A failed send shows nothing and never rejects. */
export function confirmReset(send: Backend['send'], show: (text: string) => void): Promise<void> {
  return send(resetCommand()).then(
    () => show(RESET_DONE),
    () => {},
  );
}

/**
 * What a press of Copy details does: sends the command, unless the last press's request is still running. A failed
 * send is silent (DESIGN.md §4.5), and the next press sends again. The returned promise never rejects.
 */
export function createCopyDetails(send: Backend['send']): () => Promise<void> {
  let running = false;
  return async () => {
    if (running) return;
    running = true;
    try {
      await send(copyDetailsCommand());
    } catch {
      // Silent: the window keeps the last snapshot.
    } finally {
      running = false;
    }
  };
}
