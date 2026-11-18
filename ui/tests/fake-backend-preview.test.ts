// The browser-mode fake backend's preview images (DESIGN.md §4.3): `onPreview` registrations receive what
// `emitPreview` publishes, each its own copy, so the caller and every listener stay apart; preview images never
// change the fake's snapshot or its sent commands, and the fake never emits them by itself.
//
// The module is loaded inside each test and the payloads are built here, so this file runs before the new
// methods and the generated type exist.
import { expect, test, vi } from 'vitest';
import normalJson from '../src/contract/fixtures/normal.json';
import type { PreviewImage } from '../src/contract/generated/PreviewImage';
import type { Snapshot } from '../src/contract/generated/Snapshot';

const normal = (): Snapshot => structuredClone(normalJson) as Snapshot;

const preview = (): PreviewImage => ({
  theme: 'light',
  path: 'C:/Synthetic/Day/a.jpg',
  image: 'data:image/png;base64,AQID',
});

test('preview_images_are_copied_per_registration_and_do_not_change_the_snapshot', async () => {
  const { createFakeBackend } = await import('../src/browser/fake-backend');
  const fake = createFakeBackend(normal());
  expect(typeof fake.onPreview).toBe('function');
  expect(typeof fake.emitPreview).toBe('function');

  // Emitting with no listeners is fine.
  expect(() => fake.emitPreview(preview())).not.toThrow();

  const seen: PreviewImage[][] = [[], []];
  const snapshots = vi.fn<(snapshot: Snapshot) => void>();
  fake.onSnapshot(snapshots);
  const unsubscribeFirst = fake.onPreview((payload) => {
    seen[0]?.push(payload);
    // A listener that changes what it got changes nobody else's copy.
    payload.path = 'C:/Synthetic/Changed.jpg';
    payload.image = null;
  });
  fake.onPreview((payload) => {
    seen[1]?.push(payload);
  });

  const source = preview();
  fake.emitPreview(source);
  // Changing the emitted object afterwards changes no delivered copy.
  source.theme = 'dark';
  source.image = null;

  expect(seen[0]).toHaveLength(1);
  expect(seen[1]).toEqual([preview()]);
  expect(seen[0]?.[0]).not.toBe(source);
  expect(seen[1]?.[0]).not.toBe(source);
  expect(seen[1]?.[0]).not.toBe(seen[0]?.[0]);
  expect(seen[0]?.[0]?.image).toBeNull();

  // Unsubscribing one registration leaves the other.
  unsubscribeFirst();
  fake.emitPreview(preview());
  expect(seen[0]).toHaveLength(1);
  expect(seen[1]).toEqual([preview(), preview()]);

  // Preview images are not snapshots: no snapshot event, nothing sent, and the fake's snapshot is unchanged.
  expect(snapshots).not.toHaveBeenCalled();
  expect(fake.sent).toEqual([]);
  await expect(fake.send({ type: 'getSnapshot' })).resolves.toEqual(normal());
});
