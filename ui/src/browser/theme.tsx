import { App } from '../App';
import normal from '../contract/fixtures/normal.json';
import type { Snapshot } from '../contract/generated/Snapshot';
import { createFakeBackend } from './fake-backend';

/** The theme page of the visual check: a single picture with Fit and an empty-space color, and Don't change. */
export function ThemePage() {
  const snapshot = structuredClone(normal) as Snapshot;
  const path = 'C:/Users/you/Pictures/Day/b.jpg';
  const light = snapshot.config.light.background;
  light.source = 'picture';
  light.mode = 'single';
  light.picture.path = path;
  light.picture.fit = 'fit';
  light.picture.fill = '#D6ECFF';
  snapshot.light.current = { kind: 'picture', path, fit: 'fit', fill: '#D6ECFF' };
  snapshot.light.pictures = null;
  snapshot.config.dark.background.source = 'none';
  snapshot.dark.current = { kind: 'own' };
  snapshot.dark.pictures = null;
  const backend = createFakeBackend(snapshot);
  return <App backend={backend} />;
}
