import { For } from 'solid-js';
import { render } from 'solid-js/web';
import { App } from '../App';
import '../styles.css';
import { createFakeBackend } from './fake-backend';
import { fixtureFromSearch } from './fixtures';

const choice = fixtureFromSearch(location.search);
const root = document.getElementById('root');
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
