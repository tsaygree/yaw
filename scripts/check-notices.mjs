// No arguments: portable, offline review. The Windows installer steps add
// --prepare and --verify. --inspect only needs the app, setup and full 7-Zip.
import { dirname, join } from 'node:path';
import { ARM64 } from './check-artifacts.mjs';
import { readRendered, renderedPath } from './check-installer.mjs';
import { isMain, ROOT, report } from './lib.mjs';
import { read, requireMatch, walk } from './notice-io.mjs';
import { generate } from './notice-materials.mjs';
import { checkRenderedNotices, inspectSetup } from './notice-payload.mjs';
import { checkReview, readReview } from './notice-review.mjs';
import { buildPaths, checkApp, checkStage, preparePaths, provision, stageFiles } from './notice-stage.mjs';

export { checkTree, ensureTool } from './notice-io.mjs';
export { checkInventory, checkMpl, checkSdk, checkUi, selectBlock } from './notice-review.mjs';
export { bundleConfig } from './notice-stage.mjs';
export { formatNotices, sourceInstructions } from './notice-text.mjs';
export { checkRenderedNotices, checkReview, inspectSetup, readReview };

async function check(args) {
  let finding = 'Review the notice inventory, lockfiles and toolchain';
  try {
    const review = readReview();
    const inputs = checkReview(review, {
      cargo: read(join(ROOT, 'Cargo.lock')),
      npm: read(join(ROOT, 'ui', 'package-lock.json')),
      toolchain: read(join(ROOT, 'rust-toolchain.toml')),
    });
    if (!args.length) return [];
    finding = 'Unsupported notice mode, Windows host or target';
    const [mode, flag, target] = args;
    requireMatch(
      process.platform === 'win32' &&
        ['x64', 'arm64'].includes(process.arch) &&
        ['--prepare', '--verify', '--inspect'].includes(mode) &&
        (args.length === 1 || (args.length === 3 && flag === '--target' && target === ARM64)),
    );
    const arch = target ? 'arm64' : process.arch;
    const paths = buildPaths(target, arch);
    finding = 'Check the release app and its target architecture';
    checkApp(paths);
    if (mode === '--prepare') {
      finding = 'Check the release app, staging and local NSIS tools in a fresh checkout';
      preparePaths(paths);
      await provision(review, paths);
      finding = 'Check the locked packages, release loader copies, archives and notice materials';
      const outputs = await generate(review, inputs, paths);
      finding = 'Check the generated notice files and NSIS inputs';
      stageFiles(paths, outputs, review);
      checkStage(review, paths);
      return [];
    }
    if (mode === '--verify') {
      finding = 'Check the staged notice files, local NSIS tools and generated installer script';
      checkStage(review, paths);
      const dir = dirname(renderedPath(arch, target));
      walk(dir);
      checkRenderedNotices(readRendered(dir), paths);
    }
    finding = 'Check full 7-Zip, the matching app, setup and compressed payload';
    inspectSetup({
      root: ROOT,
      arch,
      target,
      version: inputs.version,
      sevenZip: process.env.YAW_7ZIP,
      files: review.files,
      plugins: review.plugins,
      wizard: review.wizard,
    });
    return [];
  } catch {
    return [finding];
  }
}

if (isMain(import.meta.url)) report('notices', await check(process.argv.slice(2)));
