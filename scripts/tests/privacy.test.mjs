// Test inputs are assembled at run time, so this file itself contains nothing the privacy check flags.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { findings, forbiddenPath, localIdentities } from '../check-privacy.mjs';

const winHome = (name) => `C:${'\\'}Users${'\\'}${name}${'\\'}Pictures`;

test('real home folders are flagged; placeholders are not', () => {
  assert.equal(findings('a.md', `see ${winHome('alice')}`).length, 1);
  assert.equal(findings('a.json', `"C:${'\\\\'}Users${'\\\\'}alice${'\\\\'}x"`).length, 1);
  assert.equal(findings('a.md', `${'/home'}/alice/src`).length, 1);
  assert.equal(findings('a.md', `${'/Users'}/alice/src`).length, 1);
  assert.deepEqual(findings('a.md', winHome('<you>')), []);
  assert.deepEqual(findings('a.md', winHome('%USERNAME%')), []);
  assert.deepEqual(findings('a.md', `${'/home'}/runner/work`), []);
  assert.deepEqual(findings('a.md', 'https://example.org/home/alice'), []);
});

test('email addresses are flagged unless they are example or no-reply ones', () => {
  assert.equal(findings('a.md', `mail ${'alice'}@${'corp.com'}`).length, 1);
  assert.deepEqual(findings('a.md', `${'alice'}@${'example.com'}`), []);
  assert.deepEqual(findings('a.md', `${'1+bot'}@${'users.noreply.github.com'}`), []);
  assert.deepEqual(findings('a.md', `${'git'}@${'github.com'}:owner/repo.git`), []);
  assert.deepEqual(findings('package-lock.json', '"node_modules/@biomejs/biome": "@scope/pkg@1.2.3"'), []);
});

test('keys and tokens are flagged without repeating them', () => {
  const key = `-----BEGIN ${'RSA PRIVATE'} KEY-----`;
  const out = findings('k.txt', key);
  assert.equal(out.length, 1);
  assert.ok(!out[0].includes('BEGIN'));
  assert.equal(findings('t.txt', `token=${'ghp_'}${'a'.repeat(36)}`).length, 1);
});

test("this machine's user and computer names are flagged, outside CI only", () => {
  assert.equal(findings('a.md', 'built on WORKSTATION-7 today', ['WORKSTATION-7']).length, 1);
  assert.deepEqual(findings('a.md', 'a workstation-77 is different', ['WORKSTATION-7']), []);
  assert.deepEqual(localIdentities({ CI: 'true' }), []);
});

test('files that must never be committed', () => {
  assert.ok(forbiddenPath('config.json'));
  assert.ok(forbiddenPath('crates/yaw-core/state.json'));
  assert.ok(forbiddenPath('.claude/settings.json'));
  assert.ok(forbiddenPath('.beads/issues.jsonl'));
  assert.ok(forbiddenPath('notes/yaw-orchestration/x.md'));
  assert.ok(forbiddenPath('runs/abc/STATE.md'));
  assert.ok(forbiddenPath('c1-plan-v2.md'));
  assert.ok(forbiddenPath('sign/release.pfx'));
  assert.equal(forbiddenPath('src-tauri/tauri.conf.json'), null);
  assert.equal(forbiddenPath('crates/yaw-core/tests/samples/config-v1.json'), null);
  assert.equal(forbiddenPath('CLAUDE.md'), null);
});
