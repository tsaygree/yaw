// The browser-mode fake backend's thumbnails (DESIGN.md §4.3): `onThumbnails` registrations receive what
// `emitThumbnails` publishes, each its own copy, so the caller and every listener stay apart; thumbnails
// never change the fake's snapshot, and the fake never emits them by itself. The `thumbnails` fixture the
// core writes for the normal snapshot can be delivered.
//
// The module is loaded inside each test and the payloads are built here; the fixture is found with a glob,
// which is empty while the core has not written it yet. So this file runs before the new methods exist.
import { expect, test, vi } from 'vitest';
import normalJson from '../src/contract/fixtures/normal.json';
import type { Snapshot } from '../src/contract/generated/Snapshot';
import type { Thumbnails } from '../src/contract/generated/Thumbnails';

const normal = (): Snapshot => structuredClone(normalJson) as Snapshot;

const thumbnails = (): Thumbnails => ({
  theme: 'light',
  folder: 'C:/Synthetic/Day',
  includeSubfolders: false,
  pictures: [
    { path: 'C:/Synthetic/Day/a.jpg', hdr: false, image: 'data:image/png;base64,AQID' },
    { path: 'C:/Synthetic/Day/c.jxr', hdr: true, image: null },
  ],
});

const fixtures = import.meta.glob<unknown>('../src/contract/fixtures/thumbnails/*.json', {
  eager: true,
  import: 'default',
});

test('thumbnail_events_are_copied_per_registration_and_do_not_change_the_snapshot', async () => {
  const { createFakeBackend } = await import('../src/browser/fake-backend');
  const fake = createFakeBackend(normal());
  expect(typeof fake.onThumbnails).toBe('function');
  expect(typeof fake.emitThumbnails).toBe('function');

  const seen: Thumbnails[][] = [[], []];
  const snapshots = vi.fn<(snapshot: Snapshot) => void>();
  fake.onSnapshot(snapshots);
  const unsubscribeFirst = fake.onThumbnails((payload) => {
    seen[0]?.push(payload);
    // A listener that changes what it got changes nobody else's copy.
    payload.pictures.length = 0;
    payload.folder = 'C:/Synthetic/Changed';
  });
  fake.onThumbnails((payload) => {
    seen[1]?.push(payload);
  });

  const source = thumbnails();
  fake.emitThumbnails(source);
  // Changing the emitted object afterwards changes no delivered copy.
  source.theme = 'dark';
  source.pictures.push({ path: 'C:/Synthetic/Day/z.jpg', hdr: false, image: null });

  expect(seen[0]).toHaveLength(1);
  expect(seen[1]).toEqual([thumbnails()]);
  expect(seen[1]?.[0]).not.toBe(seen[0]?.[0]);
  expect(seen[0]?.[0]?.pictures).toEqual([]);

  // Unsubscribing one registration leaves the other.
  unsubscribeFirst();
  fake.emitThumbnails(thumbnails());
  expect(seen[0]).toHaveLength(1);
  expect(seen[1]).toEqual([thumbnails(), thumbnails()]);

  // Thumbnails are not snapshots: no snapshot event, and the fake's snapshot is unchanged.
  expect(snapshots).not.toHaveBeenCalled();
  await expect(fake.send({ type: 'getSnapshot' })).resolves.toEqual(normal());
});

test('normal_thumbnail_fixture_can_be_delivered', async () => {
  const { createFakeBackend } = await import('../src/browser/fake-backend');
  const fake = createFakeBackend(normal());
  expect(typeof fake.onThumbnails).toBe('function');
  expect(typeof fake.emitThumbnails).toBe('function');

  const events = fixtures['../src/contract/fixtures/thumbnails/normal.json'];
  expect(Array.isArray(events), 'thumbnails/normal.json is an array of events').toBe(true);

  const seen: Thumbnails[] = [];
  fake.onThumbnails((payload) => seen.push(payload));
  for (const event of events as Thumbnails[]) fake.emitThumbnails(event);

  expect(seen).toHaveLength(1);
  const [light] = seen;
  expect(light?.theme).toBe('light');
  expect(light?.folder).toBe(normal().config.light.background.pictureSlideshow.folder);
  expect(light?.includeSubfolders).toBe(false);
  expect(light?.pictures.map((picture) => picture.path.split('/').at(-1))).toEqual([
    'a.jpg',
    'b.jpg',
    'c.jxr',
  ]);
  expect(light?.pictures.map((picture) => picture.hdr)).toEqual([false, false, true]);
  for (const picture of light?.pictures ?? []) {
    expect(picture.image).toMatch(/^data:image\/png;base64,[A-Za-z0-9+/]+=*$/);
  }
});
