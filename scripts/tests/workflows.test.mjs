import assert from 'node:assert/strict';
import { test } from 'node:test';
import { checkWorkflow } from '../check-workflows.mjs';

const SHA = 'a'.repeat(40);
const workflow = (body) =>
  `name: CI\non: [pull_request]\npermissions:\n  contents: read\njobs:\n  a:\n    steps:\n${body}`;

test('actions pinned to a full commit hash pass', () => {
  assert.deepEqual(checkWorkflow('ci.yml', workflow(`      - uses: actions/checkout@${SHA} # v7.0.1\n`)), []);
  assert.deepEqual(checkWorkflow('ci.yml', workflow('      - uses: ./.github/actions/setup\n')), []);
});

test('tags, branches and short hashes are not pinned', () => {
  for (const ref of ['actions/checkout@v7', 'actions/checkout@main', 'actions/checkout@3d3c42e']) {
    assert.match(checkWorkflow('ci.yml', workflow(`      - uses: ${ref}\n`))[0], /not pinned/);
  }
});

test('permissions, secrets and pull_request_target', () => {
  assert.match(checkWorkflow('ci.yml', 'on: [push]\njobs: {}\n')[0], /top-level "permissions:"/);
  // biome-ignore lint/suspicious/noTemplateCurlyInString: a GitHub Actions expression, not a template
  assert.match(checkWorkflow('ci.yml', workflow('      - run: echo ${{ secrets.TOKEN }}\n'))[0], /secret/);
  assert.match(
    checkWorkflow('ci.yml', `${workflow('')}\n    permissions:\n      contents: write\n`)[0],
    /write/,
  );
  assert.match(
    checkWorkflow('ci.yml', 'on:\n  pull_request_target:\npermissions: {}\n')[0],
    /pull_request_target/,
  );
});
