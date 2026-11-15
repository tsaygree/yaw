import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { render } from 'solid-js/web';
import './styles.css';
import { App } from './App';
import { createTauriBackend } from './tauri-backend';

const root = document.getElementById('root');
if (root) render(() => <App backend={createTauriBackend({ invoke, listen })} />, root);
