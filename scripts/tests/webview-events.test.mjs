// The webview check's event coverage (DESIGN.md §4.6): each of the bridge's events (`snapshot`,
// `thumbnails`, `preview`) needs a Rust sender (an emit method with the event's string literal) in the shell and a UI
// listener (`listen`/`once` with the literal) in the window's sources. Comments, text inside string
// literals and non-literal or wrong names cover nothing; tests and browser-mode files can't stand in for
// the production sources.
//
// The check's new name is imported inside each test, so the file still runs before it exists.
import assert from 'node:assert/strict';
import { cpSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { ROOT } from '../lib.mjs';

const SNAPSHOT_SENDER = 'let _ = app.emit_to(SETTINGS, "snapshot", snapshot);';
const THUMBNAILS_SENDER = 'let _ = app.emit_to(SETTINGS, "thumbnails", payload);';
const SNAPSHOT_LISTENER = "api.listen('snapshot', (event) => forward(event.payload));";
const THUMBNAILS_LISTENER = "api.listen('thumbnails', (event) => forward(event.payload));";
const PREVIEW_SENDER = 'let _ = app.emit_to(SETTINGS, "preview", image);';
const PREVIEW_LISTENER = "api.listen('preview', (event) => forward(event.payload));";

const rust = (...lines) => [{ path: 'src-tauri/src/bridge.rs', text: `${lines.join('\n')}\n` }];
const ui = (...lines) => [{ path: 'ui/src/tauri-backend.ts', text: `${lines.join('\n')}\n` }];

/** Exactly one finding per pattern list, in order; each finding matches all of its patterns. */
function findings(found, ...expected) {
  assert.equal(found.length, expected.length, `findings: ${JSON.stringify(found)}`);
  expected.forEach((patterns, index) => {
    for (const pattern of patterns) assert.match(found[index], pattern);
  });
}

const SENDER = /rust|emit/i;
const LISTENER = /\bui\b|listen/i;

test('every_event_needs_a_rust_sender_and_a_ui_listener', async () => {
  const webview = await import('../check-webview.mjs');

  const senders = rust(SNAPSHOT_SENDER, THUMBNAILS_SENDER, PREVIEW_SENDER);
  const listeners = ui(SNAPSHOT_LISTENER, THUMBNAILS_LISTENER, PREVIEW_LISTENER);
  assert.deepEqual(webview.checkEventCoverage(senders, listeners), []);

  // The preview event's two ends.
  findings(webview.checkEventCoverage(rust(SNAPSHOT_SENDER, THUMBNAILS_SENDER), listeners), [
    /preview/,
    SENDER,
  ]);
  findings(webview.checkEventCoverage(senders, ui(SNAPSHOT_LISTENER, THUMBNAILS_LISTENER)), [
    /preview/,
    LISTENER,
  ]);

  findings(webview.checkEventCoverage(rust(THUMBNAILS_SENDER, PREVIEW_SENDER), listeners), [
    /snapshot/,
    SENDER,
  ]);
  findings(webview.checkEventCoverage(rust(SNAPSHOT_SENDER, PREVIEW_SENDER), listeners), [
    /thumbnails/,
    SENDER,
  ]);
  findings(webview.checkEventCoverage(senders, ui(THUMBNAILS_LISTENER, PREVIEW_LISTENER)), [
    /snapshot/,
    LISTENER,
  ]);
  findings(webview.checkEventCoverage(senders, ui(SNAPSHOT_LISTENER, PREVIEW_LISTENER)), [
    /thumbnails/,
    LISTENER,
  ]);

  // Nothing at all: six findings, two per event, the events in their order.
  const none = webview.checkEventCoverage([], []);
  assert.equal(none.length, 6, `six findings: ${JSON.stringify(none)}`);
  for (const [index, event] of ['snapshot', 'thumbnails', 'preview'].entries()) {
    assert.ok(
      none.slice(index * 2, index * 2 + 2).every((finding) => finding.includes(event)),
      `${event}'s findings are at ${index * 2} and ${index * 2 + 1}: ${JSON.stringify(none)}`,
    );
  }
  assert.ok(none.filter((finding) => SENDER.test(finding)).length >= 3, 'three missing senders');
  assert.ok(none.filter((finding) => LISTENER.test(finding)).length >= 3, 'three missing listeners');

  // Senders spread over several files and other emit methods count too.
  assert.deepEqual(
    webview.checkEventCoverage(
      [
        { path: 'src-tauri/src/bridge.rs', text: 'app.emit("snapshot", snapshot);\n' },
        { path: 'src-tauri/src/thumbnails.rs', text: 'app.emit_to::<_>(SETTINGS, "thumbnails", payload);\n' },
        { path: 'src-tauri/src/thumbnails.rs', text: 'app.emit_to(SETTINGS, "preview", image);\n' },
      ],
      [
        { path: 'ui/src/a.ts', text: "once('snapshot', handler);\n" },
        { path: 'ui/src/b.ts', text: "listen('thumbnails', handler);\n" },
        { path: 'ui/src/c.ts', text: "listen('preview', handler);\n" },
      ],
    ),
    [],
  );
});

test('comments_and_example_strings_do_not_supply_event_coverage', async () => {
  const webview = await import('../check-webview.mjs');

  // Commented calls and calls quoted inside strings are not code.
  const rustExamples = rust(
    SNAPSHOT_SENDER,
    PREVIEW_SENDER,
    '// let _ = app.emit_to(SETTINGS, "thumbnails", payload);',
    '/* app.emit("thumbnails", payload); */',
    'const EXAMPLE: &str = "app.emit_to(SETTINGS, \\"thumbnails\\", payload)";',
    'const RAW: &str = r#"app.emit("thumbnails", payload)"#;',
  );
  const uiExamples = ui(
    SNAPSHOT_LISTENER,
    PREVIEW_LISTENER,
    "// api.listen('thumbnails', handler);",
    "/* listen('thumbnails', handler) */",
    `const example = "listen('thumbnails', handler)";`,
    "const template = `api.listen('thumbnails', handler)`;",
  );
  findings(
    webview.checkEventCoverage(rustExamples, ui(SNAPSHOT_LISTENER, THUMBNAILS_LISTENER, PREVIEW_LISTENER)),
    [/thumbnails/, SENDER],
  );
  findings(webview.checkEventCoverage(rust(SNAPSHOT_SENDER, THUMBNAILS_SENDER, PREVIEW_SENDER), uiExamples), [
    /thumbnails/,
    LISTENER,
  ]);

  // A real call after the comments still counts, and a multiline or generic UI call works.
  assert.deepEqual(
    webview.checkEventCoverage(
      rust(
        '// app.emit_to(SETTINGS, "thumbnails", payload);',
        SNAPSHOT_SENDER,
        PREVIEW_SENDER,
        'let _ = app',
        '    .emit_to(',
        '        SETTINGS,',
        '        "thumbnails",',
        '        payload,',
        '    );',
      ),
      ui(
        "/* listen('snapshot') */",
        "api.listen<Snapshot>('snapshot', (event) => forward(event.payload));",
        PREVIEW_LISTENER,
        'api.listen(',
        "  'thumbnails',",
        '  (event) => forward(event.payload),',
        ');',
      ),
    ),
    [],
  );
});

test('nonliteral_and_wrong_event_names_do_not_cover_the_contract', async () => {
  const webview = await import('../check-webview.mjs');

  const wrongRust = rust(
    SNAPSHOT_SENDER,
    PREVIEW_SENDER,
    'let _ = app.emit_to(SETTINGS, EVENT, payload);',
    'let _ = app.emit_to(SETTINGS, "thumbnail", payload);',
    'let _ = app.emit("thumbnails ", payload);',
  );
  const wrongUi = ui(
    SNAPSHOT_LISTENER,
    PREVIEW_LISTENER,
    'api.listen(name, handler);',
    "api.listen('thumbnail', handler);",
    // A template literal with a placeholder is not a plain literal.
    ['api.listen(`thumb$', '{"nails"}`, handler);'].join(''),
  );
  findings(
    webview.checkEventCoverage(wrongRust, ui(SNAPSHOT_LISTENER, THUMBNAILS_LISTENER, PREVIEW_LISTENER)),
    [/thumbnails/, SENDER],
  );
  findings(webview.checkEventCoverage(rust(SNAPSHOT_SENDER, THUMBNAILS_SENDER, PREVIEW_SENDER), wrongUi), [
    /thumbnails/,
    LISTENER,
  ]);

  // The existing source checks still reject them.
  const rustFindings = webview.checkRustSources([
    { path: 'src-tauri/src/bridge.rs', text: `tauri::generate_handler![send]\n${wrongRust[0].text}` },
  ]);
  assert.ok(
    rustFindings.some((finding) => /string literal/.test(finding)),
    JSON.stringify(rustFindings),
  );
  assert.ok(
    rustFindings.some((finding) => /"thumbnail"/.test(finding)),
    JSON.stringify(rustFindings),
  );
  const uiFindings = webview.checkUiSources(wrongUi);
  assert.ok(
    uiFindings.some((finding) => /string literal/.test(finding)),
    JSON.stringify(uiFindings),
  );
  assert.ok(
    uiFindings.some((finding) => /"thumbnail"/.test(finding)),
    JSON.stringify(uiFindings),
  );
});

test('repository_has_both_event_ends', async () => {
  const webview = await import('../check-webview.mjs');
  assert.equal(typeof webview.checkEventCoverage, 'function', 'checkEventCoverage is exported');

  assert.deepEqual(webview.checkRepository(), [], 'the repository passes the whole webview check');

  // Without the production `thumbnails` ends, test and browser-mode files that have them don't help.
  const tmp = mkdtempSync(join(tmpdir(), 'yaw-webview-events-'));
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
    assert.deepEqual(webview.checkRepository(tmp), [], 'the copy is clean');

    const rewrite = (dir, extension, from, to) => {
      for (const entry of readdirSync(dir, { recursive: true, withFileTypes: true })) {
        if (!entry.isFile() || !entry.name.endsWith(extension)) continue;
        const file = join(entry.parentPath, entry.name);
        const text = readFileSync(file, 'utf8');
        writeFileSync(file, text.split(from).join(to));
      }
    };
    rewrite(join(tmp, 'src-tauri', 'src'), '.rs', '"thumbnails"', '"snapshot"');
    for (const extension of ['.ts', '.tsx']) {
      rewrite(join(tmp, 'ui', 'src'), extension, "'thumbnails'", "'snapshot'");
      rewrite(join(tmp, 'ui', 'src'), extension, '"thumbnails"', '"snapshot"');
      rewrite(join(tmp, 'ui', 'src'), extension, '`thumbnails`', '`snapshot`');
    }
    cpSync(join(ROOT, 'ui', 'tests'), join(tmp, 'ui', 'tests'), { recursive: true });
    mkdirSync(join(tmp, 'src-tauri', 'tests'), { recursive: true });
    writeFileSync(
      join(tmp, 'src-tauri', 'tests', 'events_example.rs'),
      `fn example() {\n    ${THUMBNAILS_SENDER}\n}\n`,
    );
    writeFileSync(join(tmp, 'ui', 'tests', 'events-example.test.ts'), `${THUMBNAILS_LISTENER}\n`);
    writeFileSync(join(tmp, 'ui', 'src', 'browser', 'events-example.ts'), `${THUMBNAILS_LISTENER}\n`);

    const found = webview.checkRepository(tmp);
    findings(
      found.filter((finding) => /thumbnails/.test(finding)),
      [/thumbnails/, SENDER],
      [/thumbnails/, LISTENER],
    );
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
});

test('repository_has_the_preview_event_ends', async () => {
  const webview = await import('../check-webview.mjs');

  assert.deepEqual(webview.checkRepository(), [], 'the repository passes the whole webview check');

  // Without the production `preview` ends, the check finds both missing.
  const tmp = mkdtempSync(join(tmpdir(), 'yaw-webview-preview-'));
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

    const rewrite = (dir, extension, from, to) => {
      for (const entry of readdirSync(dir, { recursive: true, withFileTypes: true })) {
        if (!entry.isFile() || !entry.name.endsWith(extension)) continue;
        const file = join(entry.parentPath, entry.name);
        const text = readFileSync(file, 'utf8');
        writeFileSync(file, text.split(from).join(to));
      }
    };
    rewrite(join(tmp, 'src-tauri', 'src'), '.rs', '"preview"', '"snapshot"');
    for (const extension of ['.ts', '.tsx']) {
      rewrite(join(tmp, 'ui', 'src'), extension, "'preview'", "'snapshot'");
      rewrite(join(tmp, 'ui', 'src'), extension, '"preview"', '"snapshot"');
      rewrite(join(tmp, 'ui', 'src'), extension, '`preview`', '`snapshot`');
    }

    const found = webview.checkRepository(tmp);
    findings(
      found.filter((finding) => /preview/.test(finding)),
      [/preview/, SENDER],
      [/preview/, LISTENER],
    );
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
});
