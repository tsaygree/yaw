// Browser mode's fixture registry (DESIGN.md §4.3): every Rust fixture by name, chosen with `?fixture=<name>`.
import { describe, expect, test } from 'vitest';
import brokenConfigJson from '../src/contract/fixtures/broken-config.json';
import manualSwitchJson from '../src/contract/fixtures/manual-switch.json';
import missingFolderJson from '../src/contract/fixtures/missing-folder.json';
import normalJson from '../src/contract/fixtures/normal.json';
import pausedJson from '../src/contract/fixtures/paused.json';

const NAMES = [
  'broken-config',
  'displays-all-own',
  'displays-disconnected',
  'displays-single-own',
  'displays-span',
  'displays-span-spread',
  'displays-three',
  'displays-two',
  'displays-two-shared',
  'manual-switch',
  'missing-folder',
  'normal',
  'paused',
  'problems',
];

describe('browser fixtures', () => {
  test('registry contains every Rust fixture in sorted order', async () => {
    const { FIXTURES } = await import('../src/browser/fixtures');
    expect([...FIXTURES.keys()]).toStrictEqual(NAMES);
    expect(FIXTURES.size).toBe(14);
    expect(FIXTURES.get('broken-config')).toStrictEqual(brokenConfigJson);
    expect(FIXTURES.get('manual-switch')).toStrictEqual(manualSwitchJson);
    expect(FIXTURES.get('missing-folder')).toStrictEqual(missingFolderJson);
    expect(FIXTURES.get('normal')).toStrictEqual(normalJson);
    expect(FIXTURES.get('paused')).toStrictEqual(pausedJson);
    const { default: problemsJson } = await import('../src/contract/fixtures/problems.json');
    expect(FIXTURES.get('problems')).toStrictEqual(problemsJson);
  });

  test('missing and empty selections use normal', async () => {
    const { DEFAULT_FIXTURE, fixtureFromSearch } = await import('../src/browser/fixtures');
    expect(DEFAULT_FIXTURE).toBe('normal');
    for (const search of ['', '?fixture=', '?other=1']) {
      const choice = fixtureFromSearch(search);
      expect(choice, search).toStrictEqual({ name: 'normal', snapshot: normalJson });
      expect(choice, search).not.toHaveProperty('unknown');
    }
  });

  test('known selections use decoded URL names', async () => {
    const { fixtureFromSearch } = await import('../src/browser/fixtures');
    expect(fixtureFromSearch('?fixture=paused')).toStrictEqual({ name: 'paused', snapshot: pausedJson });
    expect(fixtureFromSearch('?fixture=manual-switch')).toStrictEqual({
      name: 'manual-switch',
      snapshot: manualSwitchJson,
    });
    expect(fixtureFromSearch('?fixture=%6Eormal')).toStrictEqual({ name: 'normal', snapshot: normalJson });
    expect(fixtureFromSearch('?fixture=paused&fixture=normal')).toStrictEqual({
      name: 'paused',
      snapshot: pausedJson,
    });
  });

  test('unknown names return the complete sorted choices', async () => {
    const { fixtureFromSearch } = await import('../src/browser/fixtures');
    for (const name of ['nope', '__proto__', 'toString']) {
      const choice = fixtureFromSearch(`?fixture=${name}`);
      expect(choice, name).toStrictEqual({ unknown: name, names: NAMES });
      expect(choice, name).not.toHaveProperty('snapshot');
    }
  });
});
