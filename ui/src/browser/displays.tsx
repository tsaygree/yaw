import { onMount } from 'solid-js';
import { App } from '../App';
import two from '../contract/fixtures/displays-two.json';
import twoShared from '../contract/fixtures/displays-two-shared.json';
import type { Snapshot } from '../contract/generated/Snapshot';
import { createFakeBackend } from './fake-backend';
import { previewFixture } from './preview-fixtures';
import { thumbnailFixture } from './thumbnail-fixtures';

const RETRY_MS = 20;
const RETRIES = 100;

// Clicks the first element that matches as soon as it exists, as a user would; `label` narrows to that text.
function clickWhenReady(selector: string, label: string | null, then?: () => void, retries = RETRIES) {
  const element = [...document.querySelectorAll<HTMLElement>(selector)].find(
    (candidate) => label === null || candidate.textContent?.trim() === label,
  );
  if (element) {
    element.click();
    then?.();
  } else if (retries > 0) setTimeout(() => clickWhenReady(selector, label, then, retries - 1), RETRY_MS);
}

/**
 * The display pages of the visual check (DESIGN.md §9.5), on the displays-two fixture: display 2's own Light
 * settings expanded, and the notice after "Use the settings above again". The fake answers like the engine by
 * emitting the displays-two-shared fixture; nothing is derived here.
 */
export function DisplaysPage(props: { page: string }) {
  const fake = createFakeBackend(structuredClone(two) as Snapshot);
  const backend: typeof fake = {
    ...fake,
    send(command) {
      if (command.type === 'useSharedSettings') fake.emit(structuredClone(twoShared) as Snapshot);
      return fake.send(command);
    },
  };
  onMount(() => {
    for (const payload of thumbnailFixture('displays-two')) fake.emitThumbnails(payload);
    for (const payload of previewFixture('displays-two')) fake.emitPreview(payload);
    clickWhenReady('button[data-display="light:2"]', null, () => {
      if (props.page === 'displays-undo')
        clickWhenReady('.dedit button.link', 'Use the settings above again');
    });
  });
  return <App backend={backend} />;
}
