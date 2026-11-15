import type { Snapshot } from '../contract/generated/Snapshot';

const files = import.meta.glob<Snapshot>('../contract/fixtures/*.json', { eager: true, import: 'default' });
export const FIXTURES: ReadonlyMap<string, Snapshot> = new Map(
  Object.entries(files)
    .map(([file, snapshot]): [string, Snapshot] => [file.slice(file.lastIndexOf('/') + 1, -5), snapshot])
    .sort(([a], [b]) => a.localeCompare(b)),
);
export const DEFAULT_FIXTURE = 'normal';
export type FixtureChoice = { name: string; snapshot: Snapshot } | { unknown: string; names: string[] };

export function fixtureFromSearch(search: string): FixtureChoice {
  const name = new URLSearchParams(search).get('fixture') || DEFAULT_FIXTURE;
  const snapshot = FIXTURES.get(name);
  return snapshot ? { name, snapshot } : { unknown: name, names: [...FIXTURES.keys()] };
}
