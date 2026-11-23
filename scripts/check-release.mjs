// Validate a release tag before installing dependencies or building. Reads Git state only.
// Usage: node scripts/check-release.mjs --tag vMAJOR.MINOR.PATCH
import { spawnSync } from 'node:child_process';
import { homedir } from 'node:os';
import { delimiter, join } from 'node:path';
import { capture, isMain, ROOT, report } from './lib.mjs';

export function versionOf(metadata) {
  if (!Array.isArray(metadata?.packages)) return undefined;
  const version = metadata.packages.find((p) => p?.name === 'yaw')?.version;
  return typeof version === 'string' && version.trim() ? version : undefined;
}

export function checkRelease({ tag, version, onMain }) {
  const findings = [];
  if (
    typeof tag !== 'string' ||
    !/^v(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/.test(tag) ||
    tag.endsWith('\n')
  )
    findings.push('tag format must be stable vMAJOR.MINOR.PATCH');
  if (typeof version !== 'string' || !version.trim()) findings.push('missing yaw package version');
  else if (tag !== `v${version}`) findings.push('tag does not match the yaw package version');
  if (onMain !== true) findings.push('release commit is not on origin/main');
  return findings;
}

function main() {
  const args = process.argv.slice(2);
  if (args.length !== 2 || args[0] !== '--tag' || !args[1] || args[1].startsWith('--')) {
    report('release', ['usage: --tag vMAJOR.MINOR.PATCH']);
    return;
  }
  const env = {
    ...process.env,
    PATH: [process.env.PATH, join(homedir(), '.cargo', 'bin')].filter(Boolean).join(delimiter),
  };
  const findings = [];
  let version;
  try {
    version = versionOf(
      JSON.parse(capture('cargo', ['metadata', '--no-deps', '--format-version', '1', '--locked'], { env })),
    );
  } catch {
    findings.push('could not read yaw version from cargo metadata');
  }
  const ancestry = spawnSync('git', ['merge-base', '--is-ancestor', 'HEAD', 'origin/main'], {
    cwd: ROOT,
    env,
    windowsHide: true,
    stdio: 'ignore',
  });
  if (ancestry.error || ![0, 1].includes(ancestry.status))
    findings.push('could not determine origin/main ancestry');
  findings.push(...checkRelease({ tag: args[1], version, onMain: ancestry.status === 0 }));
  report('release', findings);
}

if (isMain(import.meta.url)) main();
