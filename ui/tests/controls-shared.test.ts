// One dialog shell, one info bar and one line-icon wrapper (DESIGN.md §9.6): the window's dialogs, bars and line icons
// come from ui/src/controls. The components are read as text. Vitest reads style sheets as empty, so where the rules
// live is checked apart from these tests.
import { describe, expect, test } from 'vitest';

const sources = import.meta.glob<string>('../src/**/*.tsx', {
  query: '?raw',
  import: 'default',
  eager: true,
});
const files = Object.entries(sources).map(([file, text]) => ({ file: file.replace('../src/', ''), text }));
const holding = (pattern: RegExp) => files.filter(({ text }) => pattern.test(text)).map(({ file }) => file);
const text = (file: string) => files.find((entry) => entry.file === file)?.text ?? '';

describe('shared controls', () => {
  test('only the dialog shell builds a dialog', () => {
    expect(holding(/<dialog\b|\bdlg-(?:body|title|foot)\b/)).toEqual(['controls/Dialog.tsx']);
  });

  test('only the info bar builds a bar', () => {
    expect(holding(/\binfobar\b/)).toEqual(['controls/InfoBar.tsx']);
  });

  test('only controls/icons.tsx draws the line-icon wrapper', () => {
    expect(holding(/stroke-width="1\.25"/)).toEqual(['controls/icons.tsx']);
  });

  test('the three dialogs and the window bars use them', () => {
    const uses = (file: string, control: string) => text(file).includes(`from '../controls/${control}'`);
    expect({
      colorPicker: uses('colors/ColorPicker.tsx', 'Dialog'),
      reset: uses('window/ResetDialog.tsx', 'Dialog'),
      about: uses('window/AboutDialog.tsx', 'Dialog'),
      notices: uses('window/WindowNotices.tsx', 'InfoBar'),
    }).toEqual({ colorPicker: true, reset: true, about: true, notices: true });
  });
});
