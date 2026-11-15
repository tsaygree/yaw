import assert from 'node:assert/strict';
import { test } from 'node:test';

test('rust-test runs every test target, even after one fails', async () => {
  const { STEPS } = await import('../check.mjs');
  const scope = process.platform === 'win32' ? ['--workspace'] : ['-p', 'yaw-core', '-p', 'yaw-windows'];
  assert.deepEqual(STEPS['rust-test'].run(), [
    { command: 'cargo', args: ['test', ...scope, '--locked', '--no-fail-fast'] },
  ]);
});
