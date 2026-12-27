// Tests for the standalone public-readiness check and always-on/cutover step routing.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { ROOT } from '../lib.mjs';

const REPO_URL = 'https://github.com/yaw-project/yaw-desktop';

function validInput() {
  return {
    docs: {
      'README.md': [
        '# YAW — Yet Another Wallpaper',
        '',
        'Scheduled light/dark theme and wallpapers for Windows 11.',
        'YAW alone used about 10 MB of private working set while settings were closed.',
        'The release workflow prepares a private draft release for maintainer review.',
        '',
        '## License',
        '',
        'MIT. See [LICENSE](LICENSE).',
      ].join('\n'),
      'AGENTS.md': [
        '# AGENTS.md',
        '',
        'Every change reaches `main` through a pull request whose **CI gate** check passes.',
        'Branch protection on `main` requires the CI gate.',
      ].join('\n'),
      'docs/ROADMAP.md': [
        '# YAW — Roadmap and workflow',
        '',
        '| Phase | What | How | Ends with |',
        '|---|---|---|---|',
        '| **0 Bootstrap** | Workflow, empty app skeleton, CI | By hand, through PRs | First green CI run |',
        '| **6 Ship** | Installer, release workflow, ARM64 | Mixed | **M3: v0.1**, an installable private draft release |',
      ].join('\n'),
      'docs/DESIGN.md': [
        '# YAW — Design',
        '',
        '**Status:** v0.1 release. See [ROADMAP.md](ROADMAP.md).',
        '',
        '## 8. Privacy and public-readiness',
        '',
        'YAW makes no network calls and uses about 70 MB of private working set when settings are open.',
        '',
        '## 13. Before a public release',
        '',
        '- License: MIT.',
        '- App identifier: `io.github.yaw-project.yaw-desktop`.',
        '',
        '## Decision log',
        '',
        '| Date | Decision |',
        '|---|---|',
        '| 2026-11-12 | Private first, public-ready: no logs, no telemetry, no secrets, no machine info. |',
      ].join('\n'),
      LICENSE: 'MIT License\n\nCopyright (c) 2026 YAW contributors\n',
    },
    workspace: [
      '[workspace]',
      'resolver = "3"',
      'members = ["crates/yaw-core", "crates/yaw-windows", "src-tauri"]',
      '',
      '[workspace.package]',
      'license = "MIT"',
      'version = "0.1.0"',
      'edition = "2024"',
      'rust-version = "1.100"',
      'publish = false',
      `repository = "${REPO_URL}"`,
      `homepage = "${REPO_URL}"`,
    ].join('\n'),
    packages: [
      {
        name: 'yaw-core',
        description: 'Pure Rust core for YAW',
        license: 'MIT',
        repository: REPO_URL,
        homepage: REPO_URL,
        publish: [],
      },
      {
        name: 'yaw-windows',
        description: 'Windows integration layer for YAW',
        license: 'MIT',
        repository: REPO_URL,
        homepage: REPO_URL,
        publish: [],
      },
      {
        name: 'yaw',
        description: 'YAW desktop application shell',
        license: 'MIT',
        repository: REPO_URL,
        homepage: REPO_URL,
        publish: [],
      },
    ],
    ui: {
      name: 'yaw-ui',
      private: true,
      version: '0.1.0',
      license: 'MIT',
      description: "YAW's settings window: SolidJS, TypeScript and Vite.",
      repository: REPO_URL,
      homepage: REPO_URL,
    },
    tauri: {
      productName: 'YAW',
      identifier: 'io.github.yaw-project.yaw-desktop',
      bundle: {
        publisher: 'YAW',
      },
    },
  };
}

test('current publication claims are distinguished from history', async () => {
  const { publicFindings } = await import('../check-public.mjs');

  assert.deepEqual(publicFindings(validInput()), [], 'valid baseline with historical records passes');

  const mutations = [
    ['README.md', '> **Status:** early\n> development.\nSENTINEL_PROSE_901', 'README early development'],
    [
      'README.md',
      'The app **skeleton** is in place (a tray icon,\nno features yet).\nSENTINEL_PROSE_902',
      'README skeleton / no features yet',
    ],
    ['README.md', '## License\n\nNot chosen yet.\nSENTINEL_PROSE_903', 'README pending license'],
    [
      'AGENTS.md',
      'The repository is *private*\nnow and will be public later.\nSENTINEL_PROSE_904',
      'AGENTS private now / public later',
    ],
    [
      'AGENTS.md',
      'Branch protection\nis not available for this private repository.\nSENTINEL_PROSE_905',
      'AGENTS branch protection unavailable',
    ],
    [
      'docs/ROADMAP.md',
      "Branch protection isn't\navailable for this private repository on its current plan.\nSENTINEL_PROSE_906",
      'ROADMAP branch protection unavailable',
    ],
    [
      'docs/DESIGN.md',
      '**Status:** Draft v0.6. Implementation has started\nwith the skeleton (ROADMAP.md phase 0).\nSENTINEL_PROSE_907',
      'DESIGN skeleton status',
    ],
    [
      'docs/DESIGN.md',
      '## 2. Requirements\n\n- **Private first**, ready to\ngo public later.\nSENTINEL_PROSE_908',
      'DESIGN Private first',
    ],
    [
      'docs/DESIGN.md',
      '## 8. Privacy and public-readiness\n\nThe *first version*\nis private, but follows these rules.\nSENTINEL_PROSE_909',
      'DESIGN first version is private',
    ],
    [
      'docs/DESIGN.md',
      '## 13. Before a public release\n\n- Choose a license.\nSENTINEL_PROSE_910',
      'DESIGN Choose a license',
    ],
    [
      'docs/DESIGN.md',
      '## 13. Before a public release\n\n- Choose the final app\n  identifier (`app.yaw.desktop` in `tauri.conf.json` is a placeholder).\nSENTINEL_PROSE_911',
      'DESIGN pending identifier',
    ],
  ];

  for (const [doc, body, label] of mutations) {
    const data = validInput();
    data.docs[doc] = body;
    const out = publicFindings(data);
    assert.ok(out.length > 0, `flags ${label}`);
    const joined = out.join('\n');
    assert.ok(joined.includes(doc), `identifies ${doc} for ${label}`);
    assert.ok(!joined.includes('SENTINEL_PROSE_'), `does not echo raw prose for ${label}`);
  }

  for (const reqDoc of ['README.md', 'AGENTS.md', 'docs/ROADMAP.md', 'docs/DESIGN.md', 'LICENSE']) {
    const missing = validInput();
    delete missing.docs[reqDoc];
    const out = publicFindings(missing);
    assert.ok(out.length > 0, `flags missing ${reqDoc}`);
    assert.ok(out.join('\n').includes(reqDoc), `names missing ${reqDoc}`);
  }

  const blankLicense = validInput();
  blankLicense.docs.LICENSE = '   \r\n\t  ';
  const blankOut = publicFindings(blankLicense);
  assert.ok(blankOut.length > 0, 'flags blank LICENSE');
  assert.ok(blankOut.join('\n').includes('LICENSE'), 'names blank LICENSE');

  // Combined mutations aggregate across documents without echoing raw body markers.
  const combined = validInput();
  combined.docs['README.md'] = '## License\n\nNot chosen yet.\nSENTINEL_AGG_920';
  combined.docs['AGENTS.md'] = 'The repository is private now and will be public later.\nSENTINEL_AGG_921';
  combined.docs.LICENSE = '';
  const agg = publicFindings(combined);
  assert.ok(agg.length >= 3, 'aggregates findings across documents');
  const aggText = agg.join('\n');
  assert.ok(aggText.includes('README.md') && aggText.includes('AGENTS.md') && aggText.includes('LICENSE'));
  assert.ok(!aggText.includes('SENTINEL_AGG_'), 'does not echo raw prose on aggregation');
});

test('workspace and effective package metadata are both checked', async () => {
  const { publicFindings } = await import('../check-public.mjs');

  assert.deepEqual(publicFindings(validInput()), [], 'valid metadata passes');

  const badWorkspaceCases = [
    ['license', (w) => w.replace(/^license = .*$/m, ''), 'missing workspace license'],
    ['license', (w) => w.replace(/^license = .*$/m, 'license = "Apache-2.0"'), 'non-MIT workspace license'],
    [
      'license',
      (w) => `${w.replace(/^license = .*$/m, '# license = "MIT"')}\n[other]\nlicense = "MIT"\n`,
      'workspace license only in comment/other table',
    ],
    ['repository', (w) => w.replace(/^repository = .*$/m, ''), 'missing workspace repository'],
    [
      'repository',
      (w) => w.replace(/^repository = .*$/m, 'repository = "http://github.com/yaw-project/yaw-desktop"'),
      'non-HTTPS workspace repository',
    ],
    [
      'repository',
      (w) => w.replace(/^repository = .*$/m, 'repository = "https://example.com/yaw-project/yaw"'),
      'example workspace repository',
    ],
    [
      'repository',
      (w) =>
        w.replace(
          /^repository = .*$/m,
          `repository = "https://${'user'}:${'pw'}@${'github.com'}/yaw-project/yaw"`,
        ),
      'credentialed workspace repository',
    ],
    [
      'repository',
      (w) =>
        `${w.replace(/^repository = .*$/m, `# repository = "${REPO_URL}"`)}\n[other]\nrepository = "${REPO_URL}"\n`,
      'workspace repository only in comment/other table',
    ],
    ['homepage', (w) => w.replace(/^homepage = .*$/m, ''), 'missing workspace homepage'],
    [
      'homepage',
      (w) => w.replace(/^homepage = .*$/m, 'homepage = "https://example.org/yaw"'),
      'example workspace homepage',
    ],
    [
      'homepage',
      (w) =>
        `${w.replace(/^homepage = .*$/m, `# homepage = "${REPO_URL}"`)}\n[other]\nhomepage = "${REPO_URL}"\n`,
      'workspace homepage only in comment/other table',
    ],
  ];

  for (const [field, mutate, label] of badWorkspaceCases) {
    const data = validInput();
    data.workspace = mutate(data.workspace);
    const out = publicFindings(data);
    assert.ok(out.length > 0, `flags ${label}`);
    const joined = out.join('\n');
    assert.match(joined, new RegExp(field, 'i'), `names ${field} for ${label}`);
    assert.ok(!joined.includes('https://') && !joined.includes('http://'), `does not echo URL for ${label}`);
  }

  // Missing workspace member.
  const missingMember = validInput();
  missingMember.packages = missingMember.packages.filter((p) => p.name !== 'yaw-core');
  const memberOut = publicFindings(missingMember);
  assert.ok(memberOut.length > 0, 'flags missing yaw-core package');
  assert.ok(memberOut.join('\n').includes('yaw-core'), 'names missing member');

  // Effective package field checks for all three members.
  for (const pkgName of ['yaw', 'yaw-core', 'yaw-windows']) {
    const pkgCases = [
      ['description', (p) => ({ ...p, description: '   ' }), 'blank description'],
      ['license', (p) => ({ ...p, license: null }), 'missing license'],
      ['license', (p) => ({ ...p, license: 'GPL-3.0' }), 'non-MIT license'],
      ['repository', (p) => ({ ...p, repository: null }), 'missing repository'],
      ['repository', (p) => ({ ...p, repository: 'https://example.com/yaw' }), 'example repository'],
      ['homepage', (p) => ({ ...p, homepage: '' }), 'blank homepage'],
      ['homepage', (p) => ({ ...p, homepage: 'http://github.com/yaw-project/yaw' }), 'insecure homepage'],
    ];
    for (const [field, mutate, label] of pkgCases) {
      const data = validInput();
      data.packages = data.packages.map((p) => (p.name === pkgName ? mutate(p) : p));
      const out = publicFindings(data);
      assert.ok(out.length > 0, `flags ${pkgName} ${label}`);
      const joined = out.join('\n');
      assert.match(joined, new RegExp(field, 'i'), `names ${field} for ${pkgName} ${label}`);
      assert.ok(
        !joined.includes('https://') && !joined.includes('http://'),
        `no URL echoed for ${pkgName} ${label}`,
      );
    }
  }
});

test('UI and Tauri public metadata reject placeholders', async () => {
  const { publicFindings } = await import('../check-public.mjs');

  assert.deepEqual(publicFindings(validInput()), [], 'string npm repository and publisher YAW pass');

  const withObjRepo = validInput();
  withObjRepo.ui.repository = { type: 'git', url: `git+${REPO_URL}.git` };
  assert.deepEqual(publicFindings(withObjRepo), [], 'git+https npm repository object passes');

  const uiCases = [
    ['name', (ui) => ({ ...ui, name: '  ' }), 'blank ui name', ''],
    ['description', (ui) => ({ ...ui, description: '' }), 'blank ui description', ''],
    ['license', (ui) => ({ ...ui, license: 'UNLICENSED' }), 'non-MIT ui license', 'UNLICENSED'],
    ['repository', (ui) => ({ ...ui, repository: undefined }), 'missing ui repository', ''],
    [
      'repository',
      (ui) => ({ ...ui, repository: { type: 'git', url: 'https://example.com/yaw-sentinel-repo' } }),
      'placeholder ui repository object',
      'yaw-sentinel-repo',
    ],
    [
      'homepage',
      (ui) => ({ ...ui, homepage: 'https://example.org/yaw-sentinel-home' }),
      'placeholder ui homepage',
      'yaw-sentinel-home',
    ],
  ];

  for (const [field, mutate, label, secret] of uiCases) {
    const data = validInput();
    data.ui = mutate(data.ui);
    const out = publicFindings(data);
    assert.ok(out.length > 0, `flags ${label}`);
    const joined = out.join('\n');
    assert.match(joined, new RegExp(field, 'i'), `names ${field} for ${label}`);
    if (secret) assert.ok(!joined.includes(secret), `does not echo supplied value for ${label}`);
  }

  const tauriCases = [
    ['productName', (t) => ({ ...t, productName: '' }), 'blank productName', ''],
    ['identifier', (t) => ({ ...t, identifier: '' }), 'blank identifier', ''],
    ['identifier', (t) => ({ ...t, identifier: 'app.yaw.desktop' }), 'current placeholder identifier', ''],
    ['identifier', (t) => ({ ...t, identifier: 'com.tauri.dev' }), 'template identifier', 'com.tauri.dev'],
    ['identifier', (t) => ({ ...t, identifier: 'yawonly' }), 'non-reverse-DNS identifier', 'yawonly'],
    ['publisher', (t) => ({ ...t, bundle: {} }), 'missing bundle.publisher', ''],
    [
      'publisher',
      (t) => ({ ...t, bundle: { ...t.bundle, publisher: 'Placeholder' } }),
      'placeholder publisher',
      'Placeholder',
    ],
  ];

  for (const [field, mutate, label, secret] of tauriCases) {
    const data = validInput();
    data.tauri = mutate(data.tauri);
    const out = publicFindings(data);
    assert.ok(out.length > 0, `flags ${label}`);
    const joined = out.join('\n');
    assert.match(joined, new RegExp(field, 'i'), `names ${field} for ${label}`);
    if (secret) assert.ok(!joined.includes(secret), `does not echo supplied value for ${label}`);
  }
});

test('always-on guards and explicit cutover check use the intended routes', async () => {
  const { STEPS, GROUPS } = await import('../check.mjs');
  assert.ok(STEPS['public-check'], 'missing public-check');

  assert.deepEqual(STEPS['public-check'].run(), [
    { command: process.execPath, args: [join('scripts', 'check-public.mjs')] },
  ]);

  // Discoverable through list, excluded from dev, gate, and guardrails.
  const listed = spawnSync(process.execPath, [join(ROOT, 'scripts', 'check.mjs'), 'list'], {
    cwd: ROOT,
    encoding: 'utf8',
  });
  assert.equal(listed.status, 0, listed.stderr);
  assert.match(listed.stdout, /^public-check\b/m, 'list displays public-check');
  assert.ok(!GROUPS.dev.includes('public-check'), 'excluded from dev');
  assert.ok(!GROUPS.gate.includes('public-check'), 'excluded from gate');
  assert.ok(
    !STEPS.guardrails.run().some((c) => c.args?.includes(join('scripts', 'check-public.mjs'))),
    'excluded from guardrails',
  );

  // Guardrails run on both groups and directly invoke privacy, hygiene, and image checks.
  assert.ok(GROUPS.dev.includes('guardrails'), 'guardrails in dev');
  assert.ok(GROUPS.gate.includes('guardrails'), 'guardrails in gate');
  const guardCmds = STEPS.guardrails.run();
  for (const script of ['check-privacy.mjs', 'check-hygiene.mjs', 'check-images.mjs']) {
    assert.ok(
      guardCmds.some(
        (c) => c.command === process.execPath && c.args.length === 1 && c.args[0] === join('scripts', script),
      ),
      `guardrails invoke ${script}`,
    );
  }

  // Workflows exclude public-check and keep the expected CI and release routes.
  const nonComment = (file) =>
    readFileSync(join(ROOT, '.github', 'workflows', file), 'utf8')
      .split(/\r?\n/)
      .filter((line) => line.trim() !== '' && !line.trim().startsWith('#'))
      .join('\n');

  const ci = nonComment('ci.yml');
  const release = nonComment('release.yml');
  assert.ok(!ci.includes('public-check'), 'CI does not invoke public-check yet');
  assert.ok(!release.includes('public-check'), 'release does not invoke public-check yet');

  // Inspect CI job run lines: Linux guardrails, Windows app-build then installer.
  const ciLinuxMatch = ci.match(/linux:[\s\S]*?(?=\n\s{2}windows:)/);
  const ciWinMatch = ci.match(/windows:[\s\S]*?(?=\n\s{2}gate:)/);
  assert.ok(ciLinuxMatch, 'CI has linux job');
  assert.ok(ciWinMatch, 'CI has windows job');
  assert.match(ciLinuxMatch[0], /node scripts\/check\.mjs[^\n]*\bguardrails\b/, 'CI linux runs guardrails');
  assert.match(
    ciWinMatch[0],
    /node scripts\/check\.mjs[^\n]*\bapp-build\s+installer\b/,
    'CI windows runs app-build then installer',
  );

  // Release workflow isolates read-only Windows builds from privileged provenance and draft jobs.
  const relJobsMatch = release.match(/(?:^|\n)jobs:\n([\s\S]*)$/);
  assert.ok(relJobsMatch, 'release workflow has jobs block');
  const relJobsText = relJobsMatch[1].split(/\n(?=[^\s])/)[0];
  const relJobIds = [...relJobsText.matchAll(/(?:^|\n) {2}([A-Za-z_][A-Za-z0-9_-]*):/g)].map((m) => m[1]);
  assert.deepEqual(
    relJobIds,
    ['build_x64', 'build_arm64', 'attest', 'draft'],
    'release has isolated build and write jobs',
  );
  assert.ok(!release.includes('verify-signatures'), 'release does not invoke verify-signatures');

  const relJob = (id) => {
    const m = relJobsText.match(
      new RegExp(`(?:^|\\n) {2}${id}:\\n[\\s\\S]*?(?=\\n {2}[A-Za-z_][A-Za-z0-9_-]*:|$)`),
    );
    assert.ok(m, `release workflow has ${id} job`);
    return m[0];
  };

  const tagCond =
    "github.event_name == 'push' && github.repository == 'tsaygree/yaw' && github.event.repository.visibility == 'public' && github.ref_type == 'tag' && github.event.created == true && github.event.deleted == false && github.event.forced == false";
  const privateDispatchCond =
    "github.event_name == 'workflow_dispatch' && github.event.repository.private == true";

  for (const [id, appStep, instStep] of [
    ['build_x64', 'app-build', 'installer'],
    ['build_arm64', 'app-build-arm64', 'installer-arm64'],
  ]) {
    const job = relJob(id);
    assert.match(job, /^\s{4}runs-on:\s*windows-2025\s*$/m, `${id} runs on windows-2025`);
    assert.doesNotMatch(job, /^\s{4}permissions:/m, `${id} inherits read-only permissions`);
    const checkIdx = job.search(
      new RegExp(`node scripts/check\\.mjs[^\\n]*\\bguardrails\\b[^\\n]*\\b${appStep}\\s+${instStep}\\b`),
    );
    assert.ok(checkIdx >= 0, `${id} runs guardrails, ${appStep} and ${instStep}`);
    const uploadSteps = job.split(/\n(?= +- )/).filter((s) => s.includes('actions/upload-artifact@'));
    assert.equal(uploadSteps.length, 2, `${id} has tag upload and private preview upload`);
    const firstUploadIdx = job.indexOf('actions/upload-artifact@');
    assert.ok(firstUploadIdx > checkIdx, `${id} runs checks before either upload`);
    assert.match(
      uploadSteps[0],
      new RegExp(`^\\s+if:\\s*${tagCond.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}\\s*$`, 'm'),
      `${id} raw upload runs only on public stable tag pushes`,
    );
    assert.match(
      uploadSteps[1],
      new RegExp(`^\\s+if:\\s*${privateDispatchCond.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}\\s*$`, 'm'),
      `${id} preview upload runs only on private workflow_dispatch`,
    );
  }

  for (const id of ['attest', 'draft']) {
    const job = relJob(id);
    assert.doesNotMatch(
      job,
      /actions\/checkout|uses:\s*\.\/|scripts\/|check\.mjs|check-release\.mjs/i,
      `${id} runs no repo scripts`,
    );
  }
});
