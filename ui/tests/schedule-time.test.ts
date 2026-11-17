// Start times of the schedule card (DESIGN.md §9.1): a typed time is lenient (8:30, 8.30, 0830), the field shows
// strict HH:MM, and light and dark can't start at the same time. Pure: no Solid, no DOM.
import { describe, expect, test } from 'vitest';

describe('schedule times', () => {
  test('parses the supported time spellings', async () => {
    const { parseTime } = await import('../src/schedule/time');
    for (const text of ['08:30', '8:30', '8.30', '0830', '830', ' 8:30 ']) {
      expect(parseTime(text), text).toBe(510);
    }
    expect(parseTime('0:00')).toBe(0);
    expect(parseTime('23:59')).toBe(1439);
  });

  test('rejects incomplete and out of range times', async () => {
    const { parseTime } = await import('../src/schedule/time');
    const rejected = [
      '24:00',
      '8:60',
      '8:5',
      '8',
      'abc',
      '',
      '08:30:00',
      '-1:00',
      '8 :30',
      '٨:٣٠', // Arabic-Indic digits 8:30
      '８:３０', // full-width digits 8:30
    ];
    for (const text of rejected) {
      expect(parseTime(text), text).toBeNull();
    }
  });

  test('formats minutes as strict HH:MM', async () => {
    const { formatTime } = await import('../src/schedule/time');
    expect(formatTime(0)).toBe('00:00');
    expect(formatTime(5)).toBe('00:05');
    expect(formatTime(480)).toBe('08:00');
    expect(formatTime(510)).toBe('08:30');
    expect(formatTime(1439)).toBe('23:59');
  });

  test('checks format and unequal starts', async () => {
    const { checkStart } = await import('../src/schedule/time');
    expect(checkStart('bad', 1020)).toStrictEqual({ problem: 'format' });
    expect(checkStart('17:00', 1020)).toStrictEqual({ problem: 'same' });
    expect(checkStart('9:30', 1020)).toStrictEqual({ minutes: 570 });
  });

  test('provides the time field problem texts', async () => {
    const { PROBLEM_TEXT } = await import('../src/schedule/time');
    expect(PROBLEM_TEXT).toStrictEqual({
      format: 'Use HH:MM, for example 08:00',
      same: "Light and dark can't start at the same time",
      order: 'Light must start before dark',
    });
  });
});
