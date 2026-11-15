// Whole-number parsing and stepping for the number input (DESIGN.md §9.6): only ASCII digits in range are a
// value; Up and Down step by 1 from the typed digits, or from the current value, and stay within the range.
import { describe, expect, test } from 'vitest';

describe('whole numbers', () => {
  test('parseWhole accepts whole ASCII numbers in range', async () => {
    const { parseWhole } = await import('../src/controls/number');
    expect(parseWhole('1', 1, 1440)).toBe(1);
    expect(parseWhole('1440', 1, 1440)).toBe(1440);
    expect(parseWhole('30', 1, 1440)).toBe(30);
    expect(parseWhole(' 30 ', 1, 1440)).toBe(30);
    expect(parseWhole('\t30\n', 1, 1440)).toBe(30);
    expect(parseWhole('007', 1, 1440)).toBe(7);
  });

  test('parseWhole rejects malformed and out-of-range input', async () => {
    const { parseWhole } = await import('../src/controls/number');
    const rejected = [
      '',
      '  ',
      '0',
      '1441',
      '-1',
      '+5',
      '1.5',
      '1e3',
      '12a',
      '١٢', // Arabic-Indic digits 12
      '9007199254740993',
    ];
    for (const text of rejected) {
      expect(parseWhole(text, 1, 1440), JSON.stringify(text)).toBeNull();
    }
    // Within a wide range the magnitude alone is no reason: an unsafe integer is rejected as unsafe.
    expect(parseWhole('9007199254740993', 1, Number.MAX_VALUE)).toBeNull();
    expect(parseWhole('9007199254740991', 1, Number.MAX_VALUE)).toBe(Number.MAX_SAFE_INTEGER);
  });

  test('stepWhole steps typed values and clamps at boundaries', async () => {
    const { stepWhole } = await import('../src/controls/number');
    expect(stepWhole('40', 30, 1, 1, 1440)).toBe(41);
    expect(stepWhole('40', 30, -1, 1, 1440)).toBe(39);
    expect(stepWhole('1', 30, -1, 1, 1440)).toBe(1);
    expect(stepWhole('1440', 30, 1, 1, 1440)).toBe(1440);
  });

  test('stepWhole uses current for non-digit text', async () => {
    const { stepWhole } = await import('../src/controls/number');
    for (const text of ['abc', '', '1.5']) {
      expect(stepWhole(text, 30, 1, 1, 1440), JSON.stringify(text)).toBe(31);
      expect(stepWhole(text, 30, -1, 1, 1440), JSON.stringify(text)).toBe(29);
    }
  });

  test('stepWhole clamps a step from out-of-range digit text', async () => {
    const { stepWhole } = await import('../src/controls/number');
    expect(stepWhole('2000', 30, -1, 1, 1440)).toBe(1440);
    expect(stepWhole('0', 30, 1, 1, 1440)).toBe(1);
  });
});
