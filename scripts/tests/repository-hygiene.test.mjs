// Tests for Markdown link resolution, stray work-note detection, and live Git ignore rules.
// Work-note tokens are assembled at runtime so this file stays free of stray notes.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { ROOT } from '../lib.mjs';

function unignoreRules(relPath) {
  const parts = relPath.split('/');
  const rules = [];
  for (let i = 0; i < parts.length - 1; i++) {
    const dir = parts.slice(0, i + 1).join('/');
    rules.push(`!${parts[i]}/`, `!${dir}/`);
  }
  rules.push(`!${relPath}`);
  return [...new Set(rules)].join('\n');
}

test('Markdown links resolve against repository spelling', async () => {
  const { linkFindings } = await import('../check-hygiene.mjs');

  const files = [
    'README.md',
    'AGENTS.md',
    'docs/DESIGN.md',
    'docs/ROADMAP.md',
    'docs/Guide (v1).md',
    'docs/My Notes.md',
    'docs/images/shot.png',
    'crates/yaw-core/src/lib.rs',
  ];

  const validDoc = [
    '# Design',
    'See [readme](../README.md) and [roadmap](ROADMAP.md "Plan").',
    'Directory [core](../crates/yaw-core) and [images](images/).',
    'Rules in [`AGENTS.md`](../AGENTS.md).',
    'Spaces [notes](My%20Notes.md) and [angle](<My Notes.md>).',
    'Parens [escaped](Guide%20\\(v1\\).md) and [nested](Guide%20(v1).md).',
    'Suffix [roadmap](ROADMAP.md?plain=1#section-1) and [anchor](#design).',
    'Root [root-readme](/README.md) and [external](https://example.com) and [proto](//example.com/a).',
    'Inline code `[fake](no-such-inline.md)` is ignored.',
    '```md',
    '[fake](no-such-backtick.md)',
    '```',
    '~~~md',
    '![fake](images/no-such-tilde.png)',
    '~~~',
    '[ref-doc]: ../AGENTS.md "Agent rules"',
    '[ref-img]: images/shot.png',
  ].join('\n');

  assert.deepEqual(linkFindings('docs/DESIGN.md', validDoc, files), [], 'valid links pass');
  assert.deepEqual(linkFindings('README.md', 'See [design](docs/DESIGN.md).', files), [], 'root doc passes');

  const brokenCases = [
    ['[broken](missing-inline-701.md)', 'missing-inline-701', 'missing inline link'],
    ['![broken](images/missing-img-702.png)', 'missing-img-702', 'missing image'],
    ['[ref]: missing-ref-703.md', 'missing-ref-703', 'missing reference definition'],
    ['[case](roadmap.md)', 'roadmap.md', 'wrong case'],
    ['[bad](My%ZZNotes-704.md)', 'My%ZZNotes-704', 'malformed percent escape'],
    ['[escape](../../outside-705.md)', 'outside-705', 'plain traversal above root'],
    ['[escape](%2e%2e/%2e%2e/outside-706.md)', 'outside-706', 'encoded traversal above root'],
  ];

  for (const [md, marker, label] of brokenCases) {
    const out = linkFindings('docs/DESIGN.md', md, files);
    assert.ok(out.length > 0, `expected finding for ${label}`);
    assert.ok(!out.join('\n').includes(marker), `diagnostic must not echo broken target (${label})`);
  }
});

test('stray work notes respect intentional syntax', async () => {
  const { noteFindings } = await import('../check-hygiene.mjs');

  const markers = [
    ['TO', 'DO'],
    ['FIX', 'ME'],
    ['W', 'IP'],
  ];

  for (const [a, b] of markers) {
    const upper = `${a}${b}`;
    const lower = upper.toLowerCase();
    const mixed = `${a[0]}${a.slice(1).toLowerCase()}${b.toLowerCase()}`;
    for (const token of [upper, lower, mixed]) {
      const sentinel = `SECRET_BODY_${token}_801`;
      for (const [file, text] of [
        ['docs/note.md', `First line\n${token}: ${sentinel}\n`],
        ['crates/yaw-core/src/lib.rs', `fn f() {}\n// ${token} ${sentinel}\n`],
        ['crates/yaw-core/tests/sample.rs', `// ok\n// ${token}: ${sentinel}\n`],
      ]) {
        const out = noteFindings(file, text);
        assert.ok(out.length > 0, `flags ${token} in ${file}`);
        const joined = out.join('\n');
        assert.match(joined, /:2\b/, `includes line number for ${token} in ${file}`);
        assert.ok(!joined.includes(sentinel), `does not echo body contents for ${token}`);
      }
    }
  }

  // Real intentional lines read from the repository to avoid literal self-matches.
  const cargoToml = readFileSync(join(ROOT, 'Cargo.toml'), 'utf8');
  const lintLine = cargoToml.split(/\r?\n/).find((l) => l.includes('= "deny"') && l.trim().startsWith('to'));
  assert.ok(lintLine, 'found Cargo.toml clippy lint line');
  assert.deepEqual(noteFindings('Cargo.toml', `${lintLine}\n`), [], 'Cargo clippy lint passes');

  const archScript = readFileSync(join(ROOT, 'scripts', 'check-architecture.mjs'), 'utf8');
  const guardLine = archScript.split(/\r?\n/).find((l) => l.includes('clippy::('));
  assert.ok(guardLine, 'found architecture guard regex line');
  assert.deepEqual(
    noteFindings('scripts/check-architecture.mjs', `${guardLine}\n`),
    [],
    'architecture guard regex passes',
  );

  const agentsMd = readFileSync(join(ROOT, 'AGENTS.md'), 'utf8');
  const macroLine = agentsMd.split(/\r?\n/).find((l) => l.includes('unimplemented!'));
  assert.ok(macroLine, 'found AGENTS.md macro prohibition line');
  assert.deepEqual(noteFindings('AGENTS.md', `${macroLine}\n`), [], 'documented macro prohibition passes');

  // Lockfile data and ordinary words containing the substrings are clean.
  assert.deepEqual(
    noteFindings(
      'ui/package-lock.json',
      `"integrity": "sha512-abc/${'TO'}${'DO'}+${'FIX'}${'ME'}/${'W'}${'IP'}=="\n`,
    ),
    [],
    'lockfile data passes',
  );
  assert.deepEqual(
    noteFindings('docs/note.md', 'Methodologies swiped and wiped the suffixment cleanly.\n'),
    [],
    'ordinary words pass',
  );

  // A genuine note on the same line as allowed syntax is still flagged.
  const t = `${'TO'}${'DO'}`;
  const w = `${'W'}${'IP'}`;
  assert.ok(
    noteFindings('Cargo.toml', `${lintLine} # ${t}: tighten later\n`).length > 0,
    'genuine note next to lint line is caught',
  );
  assert.ok(
    noteFindings('AGENTS.md', `${macroLine} (${w}: finish prose)\n`).length > 0,
    'genuine note next to macro prohibition is caught',
  );
});

test('ignore protection follows actual Git rules', async () => {
  const { ignoreFindings } = await import('../check-hygiene.mjs');
  const live = readFileSync(join(ROOT, '.gitignore'), 'utf8');

  assert.deepEqual(ignoreFindings(live), [], 'live .gitignore passes');
  assert.ok(ignoreFindings('').length > 0, 'empty .gitignore fails');

  // Commenting out the .env rule fails.
  const commentedEnv = live.replace(/^\.env$/m, '# .env');
  assert.notEqual(commentedEnv, live, 'live .gitignore contains a .env line');
  assert.ok(ignoreFindings(commentedEnv).length > 0, 'commented .env rule fails');

  // Exposing any representative protected path from each category fails.
  const protectedPaths = [
    // Build
    'target/out',
    'ui/node_modules/pkg/index.js',
    'ui/dist/index.html',
    'ui/dist-browser/index.html',
    'src-tauri/gen/file',
    // Settings
    'config.json',
    'state.json',
    'config.broken.json',
    // Local environment
    '.env',
    '.env.local',
    // Signing material
    'signing/key.pfx',
    'signing/key.p12',
    'signing/key.snk',
    'signing/key.cer',
    'signing/key.key',
    'signing/key.pem',
    // Agent state
    '.claude/settings.json',
    '.agents/state.txt',
    '.beads/issues.jsonl',
    // Pipeline & reports
    'sample-orchestration/data.txt',
    'runs/sample/state.txt',
    'PROTOCOL.md',
    'ORCHESTRATOR.md',
    'STATE.md',
    'run.json',
    'final-report.md',
    'c1-plan-v1.md',
    'c1-review-v1.md',
    'c1-spec.md',
    'c1-red-report.md',
    'c1-coding-report.md',
    'c1-test-report.md',
  ];

  for (const rel of protectedPaths) {
    const mutated = `${live}\n${unignoreRules(rel)}\n`;
    assert.ok(ignoreFindings(mutated).length > 0, `exposing ${rel} fails ignore check`);
  }

  // Overbroad rules hiding legitimate repository files fail.
  const overbroad = [
    ['*.md', 'AGENTS.md'],
    ['*.json', 'src-tauri/tauri.conf.json'],
    ['*.rs', 'crates/yaw-core/src/lib.rs'],
    ['crates/yaw-core/tests/samples/', 'crates/yaw-core/tests/samples/config-v1.json'],
    ['docs/images/', 'docs/images/sample.png'],
  ];
  for (const [rule, shielded] of overbroad) {
    assert.ok(ignoreFindings(`${live}\n${rule}\n`).length > 0, `hiding ${shielded} via "${rule}" fails`);
  }
});
