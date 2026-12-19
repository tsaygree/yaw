// YAW's checks in one place. Developers, agents and CI all run them through this script, so the lists
// cannot drift apart (AGENTS.md "Checks", DESIGN.md §4.7).
//
//   node scripts/check.mjs dev            development checks: fast, run before every commit
//   node scripts/check.mjs gate           release gate: every check this OS can run, on the merge candidate
//   node scripts/check.mjs <step> [...]   the named steps, in order (CI runs them this way)
//   node scripts/check.mjs list           the steps and groups
//
// On Windows the Rust steps cover the whole workspace. Elsewhere they cover the portable crates only
// (yaw-core, yaw-windows), because the app shell needs the Windows webview to build.
// A step whose tool is missing fails in CI (CI=true) and is reported as skipped elsewhere.
import { spawnSync } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { delimiter, dirname, join } from 'node:path';
import { ARM64, checkOutputs, releaseEnv } from './check-artifacts.mjs';
import { capture, isMain, ROOT } from './lib.mjs';

const WINDOWS = process.platform === 'win32';
const CI = Boolean(process.env.CI);

export { ARM64 };

const UI = join(ROOT, 'ui');

// Tools installed with rustup or cargo install may not be on PATH in an already-open terminal.
const cargoBin = join(homedir(), '.cargo', 'bin');
const env = { ...process.env, PATH: [process.env.PATH, cargoBin].filter(Boolean).join(delimiter) };

/** A command that runs a UI tool's own launcher with node, without a shell. */
function uiTool(pkg, bin, args) {
  const dir = join(UI, 'node_modules', pkg);
  const manifest = join(dir, 'package.json');
  if (!existsSync(manifest)) return { missing: `${pkg} (run: npm ci in ui)` };
  const bins = JSON.parse(readFileSync(manifest, 'utf8')).bin;
  const entry = typeof bins === 'string' ? bins : bins?.[bin];
  return { command: process.execPath, args: [join(dir, entry), ...args], cwd: UI };
}

/** npm itself: its CLI script next to the running node, or npm on PATH. */
function npm(args) {
  const cli = join(dirname(process.execPath), 'node_modules', 'npm', 'bin', 'npm-cli.js');
  return existsSync(cli)
    ? { command: process.execPath, args: [cli, ...args], cwd: UI }
    : { command: 'npm', args, cwd: UI, shell: WINDOWS };
}

const node = (script, ...args) => ({ command: process.execPath, args: [join('scripts', script), ...args] });
const cargo = (...args) => ({ command: 'cargo', args });
const releaseBuild = (...target) => ({
  ...cargo('build', '-p', 'yaw', '--release', '--locked', '--features', 'custom-protocol', ...target),
  env: releaseEnv(process.env, ROOT, homedir()),
});
// Tauri's bundle-type patch would change the app after verification and invalidate its signature.
const bundleNsis = (...target) => ({
  ...uiTool('@tauri-apps/cli', 'tauri', [
    'bundle',
    '--bundles',
    'nsis',
    '--no-sign',
    '--no-binary-patching',
    '--ci',
    ...target,
  ]),
  cwd: ROOT,
});
const crates = WINDOWS ? ['--workspace'] : ['-p', 'yaw-core', '-p', 'yaw-windows'];
const has = (command, args) =>
  spawnSync(command, args, { env, windowsHide: true, stdio: 'ignore' }).status === 0;

function needsArm64() {
  const r = spawnSync('rustup', ['target', 'list', '--installed'], {
    env,
    encoding: 'utf8',
    windowsHide: true,
  });
  return r.status === 0 && r.stdout.split(/\r?\n/).includes(ARM64)
    ? null
    : `the Rust target ${ARM64} (rustup target add ${ARM64})`;
}

export const STEPS = {
  guardrails: {
    what: 'architecture, privacy, images, hygiene, workflows, webview, installer and their tests',
    run: () => [
      node('check-architecture.mjs'),
      node('check-privacy.mjs'),
      node('check-images.mjs'),
      node('check-hygiene.mjs'),
      node('check-workflows.mjs'),
      node('check-webview.mjs'),
      node('check-installer.mjs'),
      { command: process.execPath, args: ['--test', 'scripts/tests/*.test.mjs'] },
    ],
  },
  'public-check': {
    what: 'check documentation and package metadata before making the repository public',
    run: () => [node('check-public.mjs')],
  },
  'verify-signatures': {
    what: 'verify Windows signatures on both apps and both installers against the approved certificate',
    run: () => [node('check-signatures.mjs')],
  },
  'rust-format': { what: 'rustfmt', run: () => [cargo('fmt', '--all', '--check')] },
  'rust-lint': {
    what: `clippy with warnings as errors (${WINDOWS ? 'workspace' : 'portable crates'})`,
    run: () => [cargo('clippy', ...crates, '--all-targets', '--locked', '--', '-D', 'warnings')],
  },
  'rust-test': {
    what: `Rust tests (${WINDOWS ? 'workspace' : 'portable crates'})`,
    // Run every test target after a failure; Cargo still returns a failing status.
    run: () => [cargo('test', ...crates, '--locked', '--no-fail-fast')],
  },
  'core-coverage': {
    what: 'yaw-core line coverage of at least 90%',
    needs: () => (has('cargo', ['llvm-cov', '--version']) ? null : 'cargo-llvm-cov'),
    run: () => [
      { ...cargo('llvm-cov', '-p', 'yaw-core', '--locked', '--fail-under-lines', '90'), coverage: true },
    ],
  },
  deny: {
    what: 'cargo-deny: advisories, licenses, banned crates (network clients), sources',
    needs: () => (has('cargo', ['deny', '--version']) ? null : 'cargo-deny'),
    run: () => [cargo('deny', '--locked', 'check')],
  },
  'ui-install': { what: 'npm ci', run: () => [npm(['ci', '--no-fund'])] },
  'ui-lint': {
    what: 'Biome: format and lint of the UI and the scripts',
    run: () => [
      { ...uiTool('@biomejs/biome', 'biome', ['ci', '--colors=off', '--error-on-warnings', '.']), cwd: ROOT },
    ],
  },
  'ui-typecheck': { what: 'TypeScript, strict', run: () => [uiTool('typescript', 'tsc', ['--noEmit'])] },
  'ui-test': { what: 'Vitest', run: () => [uiTool('vitest', 'vitest', ['run'])] },
  'ui-build': { what: 'Vite production build (ui/dist)', run: () => [uiTool('vite', 'vite', ['build'])] },
  'app-build': {
    what: 'release build of yaw.exe with the UI embedded (needs ui-build first)',
    windowsOnly: true,
    output: 'app',
    run: () => [releaseBuild()],
  },
  installer: {
    output: 'installer',
    what: "Tauri's NSIS per-user installer from the release build (needs app-build first), and a check of its generated script",
    windowsOnly: true,
    run: () => [bundleNsis(), node('check-installer.mjs', '--rendered')],
  },
  'app-build-arm64': {
    what: 'ARM64 release build (needs ui-build and Visual Studio ARM64 C++ tools)',
    windowsOnly: true,
    needs: needsArm64,
    output: 'app',
    target: ARM64,
    run: () => [releaseBuild('--target', ARM64)],
  },
  'installer-arm64': {
    output: 'installer',
    target: ARM64,
    what: 'ARM64 NSIS installer and generated-script architecture check (needs app-build-arm64)',
    windowsOnly: true,
    needs: needsArm64,
    run: () => [bundleNsis('--target', ARM64), node('check-installer.mjs', '--rendered', '--target', ARM64)],
  },
  'npm-audit': {
    what: 'npm audit of the UI packages',
    run: () => [npm(['audit', '--audit-level=moderate'])],
  },
  secrets: {
    what: 'gitleaks over the git history',
    needs: () => (has('gitleaks', ['version']) ? null : 'gitleaks'),
    run: () => [{ command: 'gitleaks', args: ['git', '--redact', '--no-banner', '.'] }],
  },
  'clean-tree': {
    what: 'nothing tracked changed during the checks (stale generated files, lockfile drift)',
    run: () => [{ cleanTree: true }],
  },
};

export const GROUPS = {
  dev: ['guardrails', 'rust-format', 'rust-lint', 'rust-test', 'ui-lint', 'ui-typecheck', 'ui-test'],
  gate: [
    'guardrails',
    'rust-format',
    'rust-lint',
    'rust-test',
    'core-coverage',
    'deny',
    'ui-lint',
    'ui-typecheck',
    'ui-test',
    'ui-build',
    'app-build',
    'installer',
    'npm-audit',
    'secrets',
    'clean-tree',
  ],
};

function runCommand(c) {
  if (c.missing) return { ok: false, note: `missing ${c.missing}` };
  if (c.cleanTree) {
    const status = capture('git', ['status', '--porcelain']).trim();
    if (status) console.error(status);
    return { ok: !status, note: status ? 'files changed' : '' };
  }
  console.log(`> ${[c.command === process.execPath ? 'node' : c.command, ...c.args].join(' ')}`);
  if (c.coverage) {
    const r = spawnSync(c.command, c.args, { cwd: c.cwd ?? ROOT, env, encoding: 'utf8', windowsHide: true });
    process.stdout.write(r.stdout ?? '');
    process.stderr.write(r.stderr ?? '');
    // An empty crate has nothing to measure; the floor applies as soon as yaw-core has code.
    if (r.status !== 0 && /no coverage data found/.test(r.stderr ?? '')) {
      return { ok: true, note: 'yaw-core has no code yet: nothing to measure' };
    }
    return { ok: r.status === 0, note: '' };
  }
  const r = spawnSync(c.command, c.args, {
    cwd: c.cwd ?? ROOT,
    env: { ...env, ...c.env },
    stdio: 'inherit',
    windowsHide: true,
    shell: c.shell ?? false,
  });
  return { ok: r.status === 0, note: r.error ? 'command could not start' : '' };
}

// GitHub Actions folds each step's output into a collapsible group.
const GROUPED = Boolean(process.env.GITHUB_ACTIONS);

function runStep(name) {
  console.log(GROUPED ? `::group::${name}: ${STEPS[name].what}` : `\n== ${name}: ${STEPS[name].what}`);
  const result = runStepCommands(name);
  if (GROUPED) console.log('::endgroup::');
  return result;
}

function runStepCommands(name) {
  const step = STEPS[name];
  if (step.windowsOnly && !WINDOWS) return { status: 'skipped', note: 'Windows only' };
  const missing = step.needs?.();
  if (missing)
    return CI
      ? { status: 'failed', note: `${missing} is not installed` }
      : { status: 'skipped', note: `${missing} is not installed` };
  return executeStep(name);
}

export function executeStep(name, run = runCommand, check = checkOutputs) {
  const step = STEPS[name];
  if (step.output) {
    if (step.output === 'installer') {
      const input = check(ROOT, 'app', step.target);
      if (input.length) return { status: 'failed', note: input.join('; ') };
    }
    for (const command of step.run()) {
      const result = run(command);
      if (!result.ok) return { status: 'failed', note: result.note };
    }
    const findings = check(ROOT, step.output, step.target);
    return { status: findings.length ? 'failed' : 'passed', note: findings.join('; ') };
  }
  // Run independent checks even after a failure, so one guardrail does not hide another.
  const results = step.run().map(run);
  const notes = results.map((r) => r.note).filter(Boolean);
  return { status: results.every((r) => r.ok) ? 'passed' : 'failed', note: notes.join('; ') };
}

function main() {
  const args = process.argv.slice(2);
  if (!args.length || args[0] === 'list') {
    for (const [name, step] of Object.entries(STEPS)) console.log(`${name.padEnd(14)} ${step.what}`);
    for (const [name, steps] of Object.entries(GROUPS)) console.log(`\n${name}: ${steps.join(', ')}`);
    return;
  }
  const names = args.flatMap((a) => GROUPS[a] ?? [a]);
  const unknown = names.filter((n) => !STEPS[n]);
  if (unknown.length) {
    console.error(`unknown step(s): ${unknown.join(', ')}. Run: node scripts/check.mjs list`);
    process.exit(2);
  }
  const results = names.map((name) => [name, runStep(name)]);
  console.log('\n== summary');
  for (const [name, { status, note }] of results) {
    console.log(`${status.padEnd(8)} ${name}${note ? ` (${note})` : ''}`);
  }
  if (results.some(([, r]) => r.status === 'failed')) process.exitCode = 1;
}

if (isMain(import.meta.url)) main();
