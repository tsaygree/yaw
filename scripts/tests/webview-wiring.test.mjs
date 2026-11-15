// The webview check's wiring rule (DESIGN.md §4.6): the app registers the bridge's command handler exactly once,
// in src-tauri/src/main.rs, as `.invoke_handler(yaw_shell::bridge::handler())`. Without it the window's one command
// would not exist, and the other rules would still pass.
//
// The check's new name is imported inside each test, so the file still runs before it exists.
import assert from 'node:assert/strict';
import { cpSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, relative, sep } from 'node:path';
import { test } from 'node:test';
import { ROOT } from '../lib.mjs';

/** The bridge's own file, which registers the handler macro and which checkAppWiring ignores. */
const BRIDGE = { path: 'src-tauri/src/bridge.rs', text: 'tauri::generate_handler![send]\n' };

/** A main.rs with `body`, beside the bridge. */
const app = (body) => [BRIDGE, { path: 'src-tauri/src/main.rs', text: `fn main() {\n    ${body}\n}\n` }];

/** Exactly one finding, matching `pattern`. */
function one(findings, pattern) {
  assert.equal(findings.length, 1, `one finding: ${JSON.stringify(findings)}`);
  assert.match(findings[0], pattern);
}

test("the app registers the bridge's handler once, in main.rs", async () => {
  const webview = await import('../check-webview.mjs');
  assert.deepEqual(
    webview.checkAppWiring(
      app(
        'tauri::Builder::default()\n        .invoke_handler(yaw_shell::bridge::handler())\n        .setup(|app| Ok(()))',
      ),
    ),
    [],
  );
  assert.deepEqual(
    webview.checkAppWiring(
      app(
        'tauri::Builder::default()\n        .invoke_handler(\n            yaw_shell::bridge::handler(),\n        )\n        .setup(|app| Ok(()))',
      ),
    ),
    [],
  );
});

test('wrong or missing registrations are reported', async () => {
  const webview = await import('../check-webview.mjs');
  one(
    webview.checkAppWiring(app('tauri::Builder::default().setup(|app| Ok(()))')),
    /registers no command handler/,
  );
  one(
    webview.checkAppWiring(
      app(
        'tauri::Builder::default()\n        // .invoke_handler(yaw_shell::bridge::handler())\n        .setup(|app| Ok(()))',
      ),
    ),
    /registers no command handler/,
  );
  one(
    webview.checkAppWiring(
      app(
        'tauri::Builder::default()\n        .invoke_handler(yaw_shell::bridge::handler())\n        .invoke_handler(yaw_shell::bridge::handler())',
      ),
    ),
    /2 invoke_handler calls/,
  );
  one(
    webview.checkAppWiring([
      {
        path: 'src-tauri/src/bridge.rs',
        text: 'tauri::generate_handler![send]\nbuilder.invoke_handler(yaw_shell::bridge::handler());\n',
      },
      { path: 'src-tauri/src/main.rs', text: 'fn main() {\n    tauri::Builder::default();\n}\n' },
    ]),
    /register it in src-tauri\/src\/main\.rs/,
  );
  one(
    webview.checkAppWiring(app('tauri::Builder::default().invoke_handler(tauri::generate_handler![send])')),
    /invoke_handler\(tauri::generate_handler!\[send\]\) must be invoke_handler\(yaw_shell::bridge::handler\(\)\)/,
  );
  one(
    webview.checkAppWiring(app('tauri::Builder::default().invoke_handler(crate::other::handler())')),
    /must be invoke_handler\(yaw_shell::bridge::handler\(\)\)/,
  );
  one(
    webview.checkAppWiring([
      BRIDGE,
      { path: 'src-tauri/src/main.rs', text: 'fn main() {\n    tauri::Builder::default().invoke_handler(\n' },
    ]),
    /cannot read the arguments/,
  );
});

test("the repository's app registers the bridge's handler", async () => {
  const webview = await import('../check-webview.mjs');
  const dir = join(ROOT, 'src-tauri', 'src');
  const files = readdirSync(dir, { recursive: true, withFileTypes: true })
    .filter((entry) => entry.isFile() && entry.name.endsWith('.rs'))
    .map((entry) => join(entry.parentPath, entry.name))
    .sort()
    .map((file) => ({
      path: `src-tauri/src/${relative(dir, file).split(sep).join('/')}`,
      text: readFileSync(file, 'utf8'),
    }));
  assert.deepEqual(webview.checkAppWiring(files), []);
});

test('the repository check reports an app that registers no handler', async () => {
  const webview = await import('../check-webview.mjs');
  const tmp = mkdtempSync(join(tmpdir(), 'yaw-webview-wiring-'));
  try {
    for (const path of [
      'src-tauri/tauri.conf.json',
      'src-tauri/Cargo.toml',
      'src-tauri/build.rs',
      'src-tauri/capabilities',
      'src-tauri/permissions',
      'src-tauri/src',
      'ui/src',
    ]) {
      cpSync(join(ROOT, path), join(tmp, path), { recursive: true });
    }
    assert.deepEqual(webview.checkRepository(tmp), [], 'the real wiring is clean');

    writeFileSync(join(tmp, 'src-tauri', 'src', 'main.rs'), 'fn main() {}\n');
    one(webview.checkRepository(tmp), /registers no command handler/);
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
});
