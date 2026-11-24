import { For } from 'solid-js';
import { render } from 'solid-js/web';
import { App } from '../App';
import '../styles.css';
import { ColorsPage } from './colors';
import { ControlsPage } from './controls';
import { DisplaysPage } from './displays';
import { createFakeBackend } from './fake-backend';
import { fixtureFromSearch } from './fixtures';
import { previewFixture } from './preview-fixtures';
import { ThemePage } from './theme';
import { thumbnailFixture } from './thumbnail-fixtures';
import { WindowPage } from './window';

const root = document.getElementById('root');
if (root && new URLSearchParams(location.search).get('page') === 'controls')
  render(() => <ControlsPage />, root);
else if (
  root &&
  ['colors', 'color-picker'].includes(new URLSearchParams(location.search).get('page') ?? '')
) {
  const page = new URLSearchParams(location.search).get('page') ?? 'colors';
  root.dataset.page = page;
  render(() => <ColorsPage picker={page === 'color-picker'} />, root);
} else if (root && new URLSearchParams(location.search).get('page') === 'theme') {
  root.dataset.page = 'theme';
  render(() => <ThemePage />, root);
} else if (
  root &&
  ['reset', 'about', 'reset-done'].includes(new URLSearchParams(location.search).get('page') ?? '')
) {
  const page = new URLSearchParams(location.search).get('page') ?? 'reset';
  root.dataset.page = page;
  render(() => <WindowPage page={page} />, root);
} else if (
  root &&
  ['displays-open', 'displays-undo'].includes(new URLSearchParams(location.search).get('page') ?? '')
) {
  const page = new URLSearchParams(location.search).get('page') ?? 'displays-open';
  root.dataset.page = page;
  render(() => <DisplaysPage page={page} />, root);
} else {
  const choice = fixtureFromSearch(location.search);
  const backend = 'snapshot' in choice ? createFakeBackend(choice.snapshot) : null;
  if (root) {
    render(
      () =>
        backend !== null ? (
          <App backend={backend} />
        ) : (
          <main class="placeholder">
            <p>No fixture named "{'unknown' in choice ? choice.unknown : ''}".</p>
            <ul>
              <For each={'names' in choice ? choice.names : []}>{(name) => <li>{name}</li>}</For>
            </ul>
          </main>
        ),
      root,
    );
    if (backend !== null && 'name' in choice) {
      for (const payload of thumbnailFixture(choice.name)) backend.emitThumbnails(payload);
      for (const payload of previewFixture(choice.name)) backend.emitPreview(payload);
    }
  }
}
