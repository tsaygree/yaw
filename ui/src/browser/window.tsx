import { onMount } from 'solid-js';
import { App } from '../App';
import normal from '../contract/fixtures/normal.json';
import type { Snapshot } from '../contract/generated/Snapshot';
import { FOOTER, RESET } from '../window/footer';
import { createFakeBackend } from './fake-backend';

const RETRY_MS = 20;
const RETRIES = 100;

// Clicks the button with this label as soon as it exists, as a user would.
function clickWhenReady(selector: string, label: string, then?: () => void, retries = RETRIES) {
  const button = [...document.querySelectorAll<HTMLButtonElement>(selector)].find(
    (candidate) => candidate.textContent?.trim() === label,
  );
  if (button) {
    button.click();
    then?.();
  } else if (retries > 0) setTimeout(() => clickWhenReady(selector, label, then, retries - 1), RETRY_MS);
}

/** The window pages of the visual check: the Reset dialog, About, and the bar after a reset. */
export function WindowPage(props: { page: string }) {
  onMount(() => {
    if (props.page === 'about') clickWhenReady('.footer button', FOOTER.about);
    else if (props.page === 'reset') clickWhenReady('.footer button', FOOTER.reset);
    else if (props.page === 'reset-done')
      clickWhenReady('.footer button', FOOTER.reset, () =>
        clickWhenReady('dialog[open] button', RESET.confirm),
      );
  });
  return <App backend={createFakeBackend(structuredClone(normal) as Snapshot)} />;
}
