import { For } from 'solid-js';
import { render } from 'solid-js/web';
import { App } from '../App';
import '../styles.css';
import { ColorsPage } from './colors';
import { ControlsPage } from './controls';
import { createFakeBackend } from './fake-backend';
import { fixtureFromSearch } from './fixtures';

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
} else {
  const choice = fixtureFromSearch(location.search);
  if (root)
    render(
      () =>
        'snapshot' in choice ? (
          <App backend={createFakeBackend(choice.snapshot)} />
        ) : (
          <main class="placeholder">
            <p>No fixture named "{choice.unknown}".</p>
            <ul>
              <For each={choice.names}>{(name) => <li>{name}</li>}</For>
            </ul>
          </main>
        ),
      root,
    );
}
