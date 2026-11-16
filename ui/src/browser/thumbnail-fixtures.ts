import type { Thumbnails } from '../contract/generated/Thumbnails';

const files = import.meta.glob<Thumbnails[]>('../contract/fixtures/thumbnails/*.json', {
  eager: true,
  import: 'default',
});

/** The thumbnails payloads a browser-mode fixture emits after it renders; none when it has no file. */
export function thumbnailFixture(name: string): Thumbnails[] {
  const payloads = files[`../contract/fixtures/thumbnails/${name}.json`];
  return payloads ? structuredClone(payloads) : [];
}
