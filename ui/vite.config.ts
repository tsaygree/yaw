/// <reference types="vitest/config" />
import { defineConfig } from 'vite';
import solid from 'vite-plugin-solid';

// The dev server's address is fixed: src-tauri/tauri.conf.json (devUrl, devCsp) points to it.
export default defineConfig(({ mode }) => ({
  plugins: [solid()],
  clearScreen: false,
  server: { host: 'localhost', port: 1420, strictPort: true },
  build:
    mode === 'browser'
      ? { outDir: 'dist-browser', emptyOutDir: true, rolldownOptions: { input: 'browser.html' } }
      : { outDir: 'dist', emptyOutDir: true },
  test: {
    // UI tests cover logic (color and timeline math, input drafts, state from snapshots: DESIGN.md §4.7),
    // so they need no DOM. vite-plugin-solid would otherwise default to jsdom, which YAW does not use.
    environment: 'node',
  },
}));
