// GitHub Actions supply-chain rules (DESIGN.md §4.6):
// - every action is pinned to a full commit hash (a "# vX.Y.Z" comment names the release);
// - every workflow sets top-level permissions, and only allowlisted workflows may write;
// - no pull_request_target trigger and no secrets outside allowlisted workflows.
// Usage: node scripts/check-workflows.mjs
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { isMain, ROOT, report } from './lib.mjs';

// Workflows that may write to the repository or use secrets, such as a future release workflow
// (ROADMAP.md phase 6). Adding one needs the maintainer's approval in its PR.
export const WRITE_ALLOWED = [];

/** Findings for one workflow file. */
export function checkWorkflow(name, text) {
  const findings = [];
  const lines = text.split(/\r?\n/);
  lines.forEach((line, i) => {
    const at = `${name}:${i + 1}`;
    const uses = line.match(/^\s*(?:-\s+)?uses:\s*["']?([^"'\s#]+)/);
    if (uses) {
      const ref = uses[1];
      if (!ref.startsWith('./') && !/^[\w.-]+\/[\w./-]+@[0-9a-f]{40}$/.test(ref)) {
        findings.push(`${at}: "${ref}" is not pinned to a full commit hash`);
      }
    }
    if (/^\s*pull_request_target\s*:/.test(line) || /^\s*on:.*pull_request_target/.test(line)) {
      findings.push(`${at}: pull_request_target runs untrusted code with secrets; use pull_request`);
    }
    if (!WRITE_ALLOWED.includes(name)) {
      if (/\bsecrets\./.test(line)) findings.push(`${at}: uses a secret`);
      if (/^\s*[\w-]+:\s*write\b/.test(line) || /\bwrite-all\b/.test(line)) {
        findings.push(`${at}: asks for write permission`);
      }
    }
  });
  if (!/^permissions:/m.test(text))
    findings.push(`${name}: no top-level "permissions:" (use contents: read)`);
  return findings;
}

function main() {
  const dir = join(ROOT, '.github', 'workflows');
  const files = existsSync(dir) ? readdirSync(dir).filter((f) => /\.ya?ml$/.test(f)) : [];
  const findings = files.length ? [] : ['.github/workflows: no workflows found'];
  for (const file of files) {
    findings.push(...checkWorkflow(file, readFileSync(join(dir, file), 'utf8')));
  }
  report('workflows', findings);
}

if (isMain(import.meta.url)) main();
