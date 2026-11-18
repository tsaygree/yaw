import { onMount } from 'solid-js';
import { App } from '../App';
import normal from '../contract/fixtures/normal.json';
import type { Snapshot } from '../contract/generated/Snapshot';
import { createFakeBackend } from './fake-backend';
import { thumbnailFixture } from './thumbnail-fixtures';

/**
 * The theme page of the visual check: a single picture with Fit and an empty-space color, and Don't change;
 * its picture's preview image is the normal fixture's thumbnail of b.jpg.
 */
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
  const image =
    thumbnailFixture('normal')[0]?.pictures.find((picture) => picture.path === path)?.image ?? null;
  onMount(() => backend.emitPreview({ theme: 'light', path, image }));
  return <App backend={backend} />;
}
