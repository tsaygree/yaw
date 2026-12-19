// Tests for external denylists, filename redaction, local paths, and private network detection.
// All suspicious inputs are assembled at runtime so this file stays public-safe.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { ROOT } from '../lib.mjs';

const drive = (letter, ...parts) => `${letter}:${'\\'}${parts.join('\\')}`;
const driveSlash = (letter, ...parts) => `${letter}:/${parts.join('/')}`;
const driveEscaped = (letter, ...parts) => `${letter}:${'\\\\'}${parts.join('\\\\')}`;
const unc = (host, share, ...rest) =>
  `${'\\\\'}${host}${'\\'}${share}${rest.length ? `${'\\'}${rest.join('\\')}` : ''}`;
const uncEscaped = (host, share, ...rest) =>
  `${'\\\\\\\\'}${host}${'\\\\'}${share}${rest.length ? `${'\\\\'}${rest.join('\\\\')}` : ''}`;
const ipv4 = (...octets) => octets.join('.');

test('external terms are literal and survive CI', async () => {
  const privacy = await import('../check-privacy.mjs');
  assert.equal(typeof privacy.denylist, 'function', 'missing denylist loader');

  const base = mkdtempSync(join(tmpdir(), 'yaw-priv-denylist-'));
  try {
    const repo = join(base, 'repo');
    mkdirSync(repo);
    const extFile = join(base, 'external-terms.txt');
    const punctTerm = ['Proj', 'Alpha+2'].join('.');
    const multiTerm = ['Cobalt', 'Harbor', 'Tools'].join(' ');
    const content = [
      `\uFEFF   # leading comment line`,
      '',
      `   ${punctTerm}   `,
      '  # indented comment',
      `  ${multiTerm}  `,
      '   ',
    ].join('\r\n');
    writeFileSync(extFile, content, 'utf8');

    assert.deepEqual(privacy.denylist({}, repo), []);
    assert.deepEqual(privacy.denylist({ CI: 'true' }, repo), []);
    const terms = privacy.denylist({ CI: 'true', YAW_PRIVACY_DENYLIST: extFile }, repo);
    assert.deepEqual(terms, [punctTerm, multiTerm]);

    const hitPunct = privacy.findings('docs/note.md', `uses ${punctTerm.toLowerCase()} today`, terms);
    assert.ok(hitPunct.length > 0, 'case-insensitive hit for regex-punctuation literal');
    const hitMulti = privacy.findings('docs/note.md', `see ${multiTerm.toUpperCase()} now`, terms);
    assert.ok(hitMulti.length > 0, 'case-insensitive hit for multiword literal');
    for (const line of [...hitPunct, ...hitMulti]) {
      assert.ok(!line.toLowerCase().includes(punctTerm.toLowerCase()), 'does not echo punctuation term');
      assert.ok(!line.toLowerCase().includes(multiTerm.toLowerCase()), 'does not echo multiword term');
    }

    // Regex lookalike (. matching X, a+ matching aa) and longer alphanumeric words must not match.
    const lookalike = ['Proj', 'Alphaaa2'].join('X');
    assert.deepEqual(privacy.findings('docs/note.md', `uses ${lookalike}`, terms), []);
    assert.deepEqual(privacy.findings('docs/note.md', `uses pre${punctTerm}`, terms), []);
    assert.deepEqual(privacy.findings('docs/note.md', `uses ${punctTerm}9`, terms), []);
    assert.deepEqual(privacy.findings('docs/note.md', `uses x${multiTerm}`, terms), []);
    assert.deepEqual(privacy.findings('docs/note.md', `uses ${multiTerm}z`, terms), []);

    // Real privacy CLI with CI=true and an innocuous phrase known to appear in AGENTS.md.
    const cliTerm = ['allowlisted', 'crates'].join(' ');
    const cliList = join(base, 'cli-denylist-canary.txt');
    writeFileSync(cliList, `${cliTerm}\n`, 'utf8');
    const r = spawnSync(process.execPath, [join(ROOT, 'scripts', 'check-privacy.mjs')], {
      cwd: ROOT,
      encoding: 'utf8',
      env: { ...process.env, CI: 'true', YAW_PRIVACY_DENYLIST: cliList },
    });
    assert.equal(r.status, 1, `expected CLI exit 1, got ${r.status}\n${r.stdout}\n${r.stderr}`);
    const combined = `${r.stdout ?? ''}\n${r.stderr ?? ''}`;
    assert.ok(!combined.toLowerCase().includes(cliTerm.toLowerCase()), 'CLI must not echo matched term');
    assert.ok(!combined.includes(cliList), 'CLI must not echo denylist path');
    assert.ok(!combined.includes('cli-denylist-canary.txt'), 'CLI must not echo denylist filename');
    assert.doesNotMatch(combined, /^\s+at /m, 'CLI must not print a stack trace');
  } finally {
    rmSync(base, { recursive: true, force: true });
  }
});

test('invalid external lists fail without disclosure', async () => {
  const privacy = await import('../check-privacy.mjs');
  assert.equal(typeof privacy.denylist, 'function', 'missing denylist loader');

  const base = mkdtempSync(join(tmpdir(), 'yaw-priv-invalid-'));
  try {
    const repo = join(base, 'yaw-root');
    const nested = join(repo, 'nested');
    mkdirSync(nested, { recursive: true });

    // Valid control: external sibling whose name starts with the root folder's name.
    const siblingFile = join(base, 'yaw-root-denylist.txt');
    const validTerm = ['Quartz', 'Signal'].join(' ');
    writeFileSync(siblingFile, `${validTerm}\n`, 'utf8');
    assert.deepEqual(privacy.denylist({ YAW_PRIVACY_DENYLIST: siblingFile }, repo), [validTerm]);

    // Invalid cases.
    const missingFile = join(base, 'absent-canary-4411.txt');
    const dirAsFile = join(base, 'dir-canary-4412');
    mkdirSync(dirAsFile);
    const badUtf8 = join(base, 'bad-utf8-canary-4413.txt');
    writeFileSync(badUtf8, Buffer.from([0x61, 0xff, 0xfe, 0x0a]));
    const nulFile = join(base, 'nul-canary-4414.txt');
    writeFileSync(nulFile, Buffer.from('alpha\0beta\n', 'utf8'));
    const inTreeFile = join(nested, 'inside-canary-4415.txt');
    writeFileSync(inTreeFile, 'alpha\n', 'utf8');

    const linkDir = join(base, 'ext-link-canary-4416');
    symlinkSync(nested, linkDir, process.platform === 'win32' ? 'junction' : 'dir');
    const viaLink = join(linkDir, 'inside-canary-4415.txt');

    const cases = [
      ['relative-canary-4410.txt', 'relative-canary-4410'],
      [missingFile, 'absent-canary-4411'],
      [dirAsFile, 'dir-canary-4412'],
      [badUtf8, 'bad-utf8-canary-4413'],
      [nulFile, 'nul-canary-4414'],
      [inTreeFile, 'inside-canary-4415'],
      [viaLink, 'ext-link-canary-4416'],
    ];

    for (const [badPath, canary] of cases) {
      assert.throws(
        () => privacy.denylist({ YAW_PRIVACY_DENYLIST: badPath }, repo),
        (err) => {
          assert.ok(err instanceof Error, `expected Error for ${canary}`);
          assert.match(err.message, /denylist/i, `expected "denylist" in error for ${canary}`);
          assert.ok(!err.message.includes(badPath), `error must not echo path for ${canary}`);
          assert.ok(!err.message.includes(canary), `error must not echo canary for ${canary}`);
          return true;
        },
        `expected rejection for ${canary}`,
      );
    }

    // Real CLI invocation with nonexistent external path in CI.
    const r = spawnSync(process.execPath, [join(ROOT, 'scripts', 'check-privacy.mjs')], {
      cwd: ROOT,
      encoding: 'utf8',
      env: { ...process.env, CI: 'true', YAW_PRIVACY_DENYLIST: missingFile },
    });
    assert.equal(r.status, 1, `expected CLI exit 1, got ${r.status}`);
    const combined = `${r.stdout ?? ''}\n${r.stderr ?? ''}`;
    assert.match(combined, /denylist/i, 'CLI failure must mention denylist');
    assert.ok(!combined.includes(missingFile), 'CLI must not echo offending path');
    assert.ok(!combined.includes('absent-canary-4411'), 'CLI must not echo offending filename');
    assert.doesNotMatch(combined, /^\s+at /m, 'CLI must not print a stack trace');
  } finally {
    rmSync(base, { recursive: true, force: true });
  }
});

test('sensitive filenames are redacted', async () => {
  const { findings, forbiddenPath } = await import('../check-privacy.mjs');
  const ident = ['Kestrel', 'Node', '77'].join('-');

  const pngOut = findings(`docs/images/${ident}.png`, '', [ident]);
  assert.ok(pngOut.length > 0, 'identity in filename');
  for (const line of pngOut) {
    assert.ok(!line.toLowerCase().includes(ident.toLowerCase()), 'filename identity must be redacted');
  }

  // Secondary text finding in a file whose path itself contains a sensitive identity.
  const email = ['alice', 'privatecorp.org'].join('@');
  const mixedOut = findings(`notes/${ident}/summary.md`, `contact ${email}\n`, [ident]);
  assert.ok(mixedOut.length >= 2, 'reports both filename identity and text finding');
  for (const line of mixedOut) {
    assert.ok(!line.toLowerCase().includes(ident.toLowerCase()), 'redact identity in every diagnostic');
    assert.ok(!line.includes(email), 'do not echo email');
  }

  // Forced agent / runs / orchestration paths are forbidden; legitimate docs image is allowed.
  assert.ok(forbiddenPath('.agents/state.txt'), 'forbids .agents');
  assert.ok(forbiddenPath('runs/sample/state.txt'), 'forbids runs/');
  assert.ok(forbiddenPath('sample-orchestration/data.txt'), 'forbids *-orchestration');
  assert.equal(forbiddenPath('docs/images/sample.png'), null, 'allows legitimate docs image');
  assert.deepEqual(findings('docs/images/sample.png', '', [ident]), []);
});

test('absolute drives and shares respect fixture boundaries', async () => {
  const { findings } = await import('../check-privacy.mjs');

  const dPath = drive('D', 'Work Files', 'capture.png');
  const first = findings('docs/note.md', `saved at ${dPath}`);
  assert.ok(first.length > 0, 'missed drive path');
  assert.ok(!first.join('\n').includes('Work Files'), 'must not echo drive path');

  // Positive drive, UNC, and file URL forms.
  const positiveLines = [
    ['docs/note.md', `root ${drive('C', 'Projects', 'yaw')}`, 'C drive non-home'],
    ['docs/note.md', `media ${drive('E', 'Media', 'wall.jpg')}`, 'E drive'],
    ['docs/note.md', `lower ${driveSlash('d', 'temp', 'pic.png')}`, 'lowercase slash drive'],
    ['docs/note.md', `slash ${driveSlash('C', 'Projects', 'yaw')}`, 'forward-slash drive'],
    ['docs/note.json', `"${driveEscaped('C', 'Projects', 'yaw')}"`, 'escaped drive'],
    ['docs/note.md', `share ${unc('filesrv', 'media')}`, 'bare UNC share'],
    ['docs/note.md', `share ${unc('filesrv', 'media', 'day', 'pic.png')}`, 'UNC with folders'],
    ['docs/note.json', `"${uncEscaped('filesrv', 'media', 'pic.png')}"`, 'escaped UNC'],
    [
      'docs/note.md',
      `link ${'file'}${':///'}${driveSlash('C', 'Projects', 'yaw', 'pic.png')}`,
      'file URL drive',
    ],
    ['docs/note.md', `link ${'file'}${'://'}${'filesrv'}/media/pic.png`, 'file URL UNC'],
    // Allowed fixture roots outside their allowed contexts.
    ['docs/note.md', `bad ${driveSlash('C', 'Synthetic', 'Light', 'sun.jpg')}`, 'Synthetic outside tests'],
    ['docs/note.md', `bad ${driveSlash('C', 'pictures', 'a.png')}`, 'pictures fixture outside core tests'],
    [
      'docs/note.md',
      `bad ${drive('C', 'Program Files', 'YAW', 'yaw.exe')}`,
      'autostart outside autostart.rs',
    ],
    [
      'README.md',
      `bad ${drive('C', 'Windows', 'SystemApps', '...', 'DesktopSpotlight', 'Assets', 'Images')}`,
      'SystemApps outside DESIGN.md',
    ],
    [
      'docs/note.md',
      `!include "${uncEscaped('server', 'share', 'x.nsh')}"`,
      'dummy share outside installer test',
    ],
    [
      'docs/note.md',
      `bad ${drive('X', 'Microsoft', 'Edge', 'Application', 'msedge.exe')}`,
      'Edge path outside screenshots test',
    ],
    // Near-prefix and unrelated path inside test files.
    [
      'crates/yaw-core/tests/contract_v2.rs',
      `const P: &str = "${driveSlash('C', 'SyntheticExtra', 'sun.jpg')}";`,
      'near-prefix SyntheticExtra',
    ],
    [
      'crates/yaw-core/tests/fakes.rs',
      `let p = Path::new("${driveSlash('C', 'pictures2', 'a.png')}");`,
      'near-prefix pictures2',
    ],
    [
      'crates/yaw-core/tests/fakes.rs',
      `let p = Path::new("${drive('D', 'Private', 'photo.jpg')}");`,
      'unrelated drive in test file',
    ],
  ];
  for (const [file, line, label] of positiveLines) {
    assert.ok(findings(file, line).length > 0, `expected finding for ${label}`);
  }

  // Real home produces exactly one finding (not double-reported as both home and drive).
  assert.equal(findings('docs/note.md', `see ${drive('C', 'Users', 'alice', 'Pictures')}`).length, 1);

  // Clean controls: documented homes, genuine fixtures, device prefix, registry, code escape, HTTPS.
  const cleanLines = [
    ['docs/DESIGN.md', `Examples use \`${drive('C', 'Users', '<you>', '...')}\`.`],
    ['docs/DESIGN.md', `Folder \`${drive('C', 'Users', '%USERNAME%', 'Pictures')}\`.`],
    [
      'crates/yaw-core/tests/contract_commands.rs',
      `path("${driveSlash('C', 'Users', 'you', 'Pictures', 'a.jpg')}")`,
    ],
    [
      'crates/yaw-core/tests/contract_v2.rs',
      `const P: &str = "${driveSlash('C', 'Synthetic', 'Light', 'sun.jpg')}";`,
    ],
    [
      'scripts/tests/installer-includes.test.mjs',
      `'!include "${driveEscaped('C', 'Synthetic', 'YAW', 'src-tauri', 'installer', 'hooks.nsh')}"'`,
    ],
    ['crates/yaw-core/tests/fakes.rs', `path("${driveSlash('C', 'pictures', 'a.png')}")`],
    ['crates/yaw-core/tests/fakes.rs', `Path::new("${driveSlash('C', 'empty')}")`],
    ['crates/yaw-core/tests/picture_format.rs', `path("${driveSlash('C', 'elsewhere', 'unlisted.jpg')}")`],
    [
      'crates/yaw-windows/tests/autostart.rs',
      `Path::new(r"${drive('C', 'Program Files', 'YAW', 'yaw.exe')}")`,
    ],
    ['crates/yaw-windows/tests/autostart.rs', `sz(r#""${drive('C', 'Old', 'yaw.exe')}""#)`],
    [
      'docs/DESIGN.md',
      `\`${drive('C', 'Windows', 'SystemApps', '...', 'DesktopSpotlight', 'Assets', 'Images')}${'\\'}\``,
    ],
    [
      'scripts/tests/screenshots.test.mjs',
      `edgeCandidates({ 'ProgramFiles(x86)': '${'X:'}${'\\\\'}', ProgramFiles: '${'Y:'}${'\\\\'}', LOCALAPPDATA: '${'Z:'}${'\\\\'}' })`,
    ],
    [
      'scripts/tests/screenshots.test.mjs',
      `'${driveEscaped('X', 'Microsoft', 'Edge', 'Application', 'msedge.exe')}'`,
    ],
    ['scripts/tests/installer-includes.test.mjs', `'!include "${uncEscaped('server', 'share', 'x.nsh')}"'`],
    [
      'crates/yaw-windows/tests/display.rs',
      `const PATH_1: &str = r"${'\\\\?\\'}DISPLAY#YAW0001#4&1a2b3c4d&0&UID256#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";`,
    ],
    ['docs/DESIGN.md', '`HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize`'],
    ['scripts/example.mjs', 'const msg = "status:\\nready\\tnow";'],
    ['docs/DESIGN.md', 'See https://github.com/AutoDarkMode/Windows-Auto-Night-Mode for context.'],
  ];
  for (const [file, line] of cleanLines) {
    assert.deepEqual(findings(file, line), [], `expected clean: ${file} :: ${line}`);
  }

  // Mixed line: an allowed fixture must never mask an unrelated leak on the same line.
  const mixed = `let a = "${driveSlash('C', 'pictures', 'a.png')}"; let b = "${drive('D', 'Leak', 'x.png')}";`;
  assert.ok(
    findings('crates/yaw-core/tests/fakes.rs', mixed).length > 0,
    'allowed fixture must not mask leak',
  );
});

test('LAN addresses and internal origins are private', async () => {
  const { findings } = await import('../check-privacy.mjs');

  const ten = ipv4(10, 20, 30, 40);
  const first = findings('docs/note.md', `server ${ten}`);
  assert.ok(first.length > 0, 'missed LAN address');
  assert.ok(!first.join('\n').includes(ten), 'must not echo IP address');

  const positives = [
    [ipv4(10, 0, 0, 1), '10/8 low'],
    [ipv4(172, 16, 0, 1), '172.16 edge'],
    [ipv4(172, 31, 255, 254), '172.31 edge'],
    [ipv4(192, 168, 1, 10), '192.168'],
    [ipv4(169, 254, 10, 20), '169.254 link-local'],
    [['fd12', '3456', '789a', '', '1'].join(':'), 'IPv6 ULA bare'],
    [`http://[${['fc00', '', '42'].join(':')}]:8080/status`, 'IPv6 ULA bracketed'],
    [['fe80', '', '1'].join(':'), 'IPv6 link-local bare'],
    [`https://[${['fe80', '', '1a2b'].join(':')}]/api`, 'IPv6 link-local bracketed'],
    [`${'http'}://${'intranet'}/wiki`, 'single-label http'],
    [`${'https'}://${'nas'}:8443/files`, 'single-label https with port'],
    [`${'ws'}://${'buildbox'}/live`, 'single-label ws'],
    [`${'wss'}://${'fileserver'}:9000/ws`, 'single-label wss'],
    [`${'http'}://${'printer'}.${'local'}/ipp`, '.local origin'],
    [`${'https'}://${'router'}.${'lan'}:443/`, '.lan origin'],
    [`${'ws'}://${'api'}.${'service'}.${'internal'}/stream`, '.internal origin'],
    [`${'wss'}://${'portal'}.${'corp'}/events`, '.corp origin'],
    [`${'https'}://${'alice'}:${'s3cr3t'}@${'git'}.${'internal'}:8443/repo`, 'credentials + port'],
    [`${'https'}://${'alice'}:${'s3cr3t'}@${'intranet'}:8443/repo`, 'single-label credentials + port'],
    [`${'http'}://${'nas'}.${'local'}./share`, 'trailing DNS dot'],
    [`${'https'}://${'intranet'}.:8080/home`, 'single-label trailing dot + port'],
  ];

  for (const [token, label] of positives) {
    const out = findings('docs/note.md', `endpoint ${token} here`);
    assert.ok(out.length > 0, `expected finding for ${label}`);
    const joined = out.join('\n');
    assert.ok(!joined.includes(token), `must not echo ${label}`);
    assert.ok(!joined.includes('s3cr3t'), 'must not echo credentials');
  }

  const clean = [
    // Public neighbors of private IPv4 and IPv6 ranges.
    `public ${ipv4(172, 15, 0, 1)} ${ipv4(172, 32, 0, 1)}`,
    `public ${ipv4(192, 167, 1, 1)} ${ipv4(192, 169, 1, 1)}`,
    `public ${ipv4(169, 253, 1, 1)} ${ipv4(169, 255, 1, 1)}`,
    `public ${ipv4(11, 0, 0, 1)} ${ipv4(9, 255, 255, 255)}`,
    `public ${['fbff', '', '1'].join(':')} ${['fe7f', '', '1'].join(':')} ${['fec0', '', '1'].join(':')}`,
    // Invalid octets and dotted version fragments.
    `invalid ${ipv4(10, 256, 0, 1)} ${ipv4(192, 168, 1, 999)} ${ipv4(172, 16, 300, 1)}`,
    `version 1.${ipv4(10, 0, 0, 1)} ${ipv4(10, 0, 0, 1)}.2 v10.0.0`,
    // Loopbacks and documentation ranges.
    `loopback ${ipv4(127, 0, 0, 1)} http://${ipv4(127, 0, 0, 1)}:4321 http://[::1]:8080`,
    `docs ${ipv4(192, 0, 2, 1)} ${ipv4(198, 51, 100, 2)} ${ipv4(203, 0, 113, 3)} 2001:db8::1`,
    // Reserved example domains, localhost, Tauri origins, public origins.
    'https://example.com https://sub.example.org https://example.net',
    'http://localhost:1420 ws://localhost:1420 http://tauri.localhost http://ipc.localhost https://app.localhost/',
    'https://github.com/AutoDarkMode/Windows-Auto-Night-Mode https://crates.io/crates/jiff https://biomejs.dev',
  ];

  for (const line of clean) {
    assert.deepEqual(findings('docs/note.md', line), [], `expected clean: ${line}`);
  }
});
