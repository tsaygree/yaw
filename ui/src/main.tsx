import { render } from 'solid-js/web';
import './styles.css';

const root = document.getElementById('root');
// The Tauri bridge (ROADMAP.md phase 4) will supply the real Backend and render App.
if (root)
  render(
    () => (
      <main class="placeholder">
        <h1>YAW</h1>
        <p>The settings window isn't built yet.</p>
      </main>
    ),
    root,
  );
