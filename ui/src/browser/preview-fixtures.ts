import type { PreviewImage } from '../contract/generated/PreviewImage';

const files = import.meta.glob<PreviewImage[]>('../contract/fixtures/previews/*.json', {
  eager: true,
  import: 'default',
});

/** The preview images a browser-mode fixture emits after it renders; none when it has no file. */
export function previewFixture(name: string): PreviewImage[] {
  const payloads = files[`../contract/fixtures/previews/${name}.json`];
  return payloads ? structuredClone(payloads) : [];
}
