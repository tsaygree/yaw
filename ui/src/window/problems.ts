// Where the settings window shows each problem (DESIGN.md §9.1). Pure: no Solid, no DOM.
import type { Background } from '../contract/generated/Background';
import type { Command } from '../contract/generated/Command';
import type { ProblemAction } from '../contract/generated/ProblemAction';
import type { ProblemActionKind } from '../contract/generated/ProblemActionKind';
import type { ProblemKind } from '../contract/generated/ProblemKind';
import type { ProblemView } from '../contract/generated/ProblemView';
import type { Theme } from '../contract/generated/Theme';

/** The place of a problem in the window. */
export type ProblemAt = 'window' | 'schedule' | 'startWithWindows' | Theme;

/** The problems of a snapshot by place; `notices` are the window's own. */
export interface Placed {
  notices: ProblemView[];
  schedule: ProblemView[];
  startWithWindows: ProblemView[];
  light: ProblemView[];
  dark: ProblemView[];
}

/** A theme column's problems: under its Background row, and at its Picture or Folder field. */
export interface ThemeFields {
  background: ProblemView[];
  path: ProblemView[];
}

const LIST: Record<ProblemAt, keyof Placed> = {
  window: 'notices',
  schedule: 'schedule',
  startWithWindows: 'startWithWindows',
  light: 'light',
  dark: 'dark',
};

// A table over every kind, so a new kind fails the typecheck until it is placed.
const FIELD: Record<ProblemKind, 'path' | 'background'> = {
  themeNotApplied: 'background',
  wallpaperNotApplied: 'background',
  folderMissing: 'path',
  folderUnreadable: 'path',
  folderEmpty: 'path',
  pictureMissing: 'path',
  pictureNotApplied: 'path',
  picturesSkipped: 'path',
  hdrNeedsNewerWindows: 'path',
  webpDecoderMissing: 'path',
  webpDecoderFailsToStart: 'path',
  spotlightWasOn: 'background',
  ownPictureMissing: 'background',
  startWithWindowsFailed: 'background',
  invalidValue: 'background',
  sameStartTimes: 'background',
  darkBeforeLight: 'background',
  configUnreadable: 'background',
  configFromNewerYaw: 'background',
  stateReset: 'background',
  internalErrorRecovered: 'background',
  filesNotAccessible: 'background',
};

const ACTION: Record<ProblemActionKind, Command> = {
  openBackgroundSettings: { type: 'openBackgroundSettings' },
};

export function problemAt(problem: ProblemView): ProblemAt {
  const { at } = problem;
  return at.kind === 'background' ? at.theme : at.kind;
}

/** Puts each problem into the one list of its place, keeping the order. */
export function place(problems: readonly ProblemView[]): Placed {
  const placed: Placed = { notices: [], schedule: [], startWithWindows: [], light: [], dark: [] };
  for (const problem of problems) placed[LIST[problemAt(problem)]].push(problem);
  return placed;
}

/** Splits a theme's problems: path problems go to the field only while the column shows a picture background. */
export function themeFields(problems: readonly ProblemView[], shown: Background): ThemeFields {
  const fields: ThemeFields = { background: [], path: [] };
  for (const problem of problems) {
    const atField = FIELD[problem.kind] === 'path' && shown.source === 'picture';
    fields[atField ? 'path' : 'background'].push(problem);
  }
  return fields;
}

/** The command of a problem's action button. */
export function actionCommand(action: ProblemAction): Command {
  return { ...ACTION[action.kind] };
}
