# Releasing YAW

YAW v0.1 uses **unsigned** Windows applications and installers. Each public release needs
both NSIS installers, `SHA256SUMS.txt` and verified GitHub build provenance. Only the
maintainer pushes version tags and publishes reviewed drafts on
[GitHub Releases](https://github.com/tsaygree/yaw/releases).

**Before tagging**, complete the [release checks](#2-clear-the-gates). A tag run may
expose either installer as a public Actions artifact and record public provenance even
if the run fails before a draft is ready. Actions artifacts have no release approval.
Making the source public and distributing binaries require separate decisions.

## Current workflow

The [Release workflow](../.github/workflows/release.yml) uses no caches, custom credentials
or `secrets` context. Both Windows jobs inherit `contents: read`. Each checks out the full
history without persisting credentials. Both run guardrails, build the UI, app and installer
and check the clean tree. [`tauri bundle --no-sign --no-binary-patching`](https://v2.tauri.app/reference/cli/#bundle)
preserves the app bytes. The installer checks include the notice payload and compressed
app. Run `public-check` separately.

- A matching **tag push** can start the release jobs only for a newly created, unforced
  tag in the public `tsaygree/yaw` repository. Each build checks that HEAD matches the
  event commit, the stable tag matches locked Cargo metadata and HEAD is on `origin/main`
  before UI dependency installation. Each [uploads](https://github.com/actions/upload-artifact/blob/cf430e030ddbb5b0abf93d22962f4752f3646cd9/action.yml)
  its exact versioned setup as one raw artifact for one day. No archive or overwrite.
- For a **manual build**, use **Actions → Release → Run workflow** on a reviewed ref and
  record the commit. Even on a tag, dispatch skips tag validation, attestation and draft
  creation. Public dispatches upload nothing. Private dispatches alone upload
  `unsigned-preview-x64` and `unsigned-preview-arm64` for seven days. Keep previews private.
- **Before any visibility change**, stop new private dispatches and drain queued and active
  runs. The upload condition reads repository visibility from the
  [event at dispatch](https://docs.github.com/en/actions/reference/workflows-and-actions/contexts#github-context).
  Anyone signed in with repository read access can
  [download artifacts](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/download-workflow-artifacts).
  Audit old workflow revisions, reruns, artifacts and drafts. Prevent reuse of old runs and
  revisions, including reruns with private event data. Remove private previews or wait for
  expiry and confirm they are gone before changing visibility. Leave repository settings
  unchanged during preparation.

### Provenance and draft permissions

Two fresh GitHub-hosted Ubuntu jobs run only after both tag builds succeed. Neither
checks out the repository, executes its scripts or runs downloaded binaries. Permissions
apply to each whole job, including the pinned actions.

1. `attest` has `contents: read`, `id-token: write` for OIDC and `attestations: write`
   for [GitHub build provenance](https://docs.github.com/en/actions/how-tos/secure-your-work/use-artifact-attestations/use-artifact-attestations).
   It checks the current run ID, attempt and commit, distinct artifact IDs, exact names
   and distinct file hashes matching the upload digests. It writes `SHA256SUMS.txt`
   and passes it as `subject-checksums` to the
   [provenance action](https://github.com/actions/attest-build-provenance/blob/4d101475d8b20a2381f78447822ac1eab6504dd8/action.yml).
   One statement covers the two installer subjects. The list is input to that statement.
2. `draft` requires successful attestation and has only `contents: write`. It repeats
   the checks, compares the list hash and attestation attempt, then
   [downloads](https://github.com/actions/download-artifact/blob/9000827ccba6bdab643e8b6fd33ac0654aef8333/src/download-artifact.ts)
   each exact same-run ID into its own empty directory. It rejects extra files, checks
   both installers against the build and upload hashes and regenerates the same list.
   Only the last step maps the built-in `github.token` to `GH_TOKEN`. It resolves the
   remote tag to the run commit and [lists all releases including drafts](https://docs.github.com/en/rest/releases/releases#list-releases)
   with [pagination](https://cli.github.com/manual/gh_api). Any match stops creation.
   It uses [`gh release create --verify-tag --draft`](https://cli.github.com/manual/gh_release_create)
   once, then rechecks the tag, unique draft and three assets. It never publishes.

### Review workflow changes

[The workflow checker](../scripts/check-workflows.mjs) requires the exact `release.yml`
and permits only those three plain write grants at their reviewed job paths. Review
every change, including Dependabot action updates, pinned source and transitive actions,
permissions, conditions, inline code, output mappings and transfer behavior. Update the
graph and offline tests as needed. After review, compute
`(Get-FileHash -LiteralPath .github/workflows/release.yml -Algorithm SHA256).Hash.ToLowerInvariant()`
from the complete UTF-8 LF file, including comments and the final LF. Replace
`RELEASE_SHA256` in the checker in the same PR. Rerun guardrails and actionlint.
Never refresh the pin automatically. Review the checker itself too. It cannot make a
workflow from an untrusted tag safe. Adding a protected environment for extra approval
would require a reviewed workflow, policy and test change.

## Third-party notices and source

Use a clean checkout with [the Windows build prerequisites](../README.md#development)
including Windows tar, a trusted full 7-Zip with NSIS support and the ARM64 tools.
Use the installed `%ProgramFiles%\7-Zip\7z.exe` or set `YAW_7ZIP` to an absolute path
outside the checkout with the matching `7z.dll` beside it. The scripts never search
PATH for 7-Zip or install it. Stop on an unavailable tool, failed download, changed
input, ambiguous build output or payload mismatch. Never bypass a failed check.

On an x64 build host, run both packaging routes before pushing a tag.

```powershell
node scripts/check.mjs ui-install
node scripts/check.mjs ui-build app-build installer app-build-arm64 installer-arm64
```

The installer steps run the offline review again, prepare materials under
`target/notices/native` or `target/notices/arm64`, bundle, check the generated script
and inspect the setup. The native route follows the host architecture. The explicit
target uses the ARM64 release directory below. Only the two setups belong in Actions
uploads. Keep staging, caches and source maps out.

| Target | File relative to the checkout |
|---|---|
| x64 app | `target/release/yaw.exe` |
| x64 installer | `target/release/bundle/nsis/YAW_<version>_x64-setup.exe` |
| ARM64 app | `target/aarch64-pc-windows-msvc/release/yaw.exe` |
| ARM64 installer | `target/aarch64-pc-windows-msvc/release/bundle/nsis/YAW_<version>_arm64-setup.exe` |

To recheck **existing** setups and matching apps in those four locations, use a trusted
checkout of the same revision and the same host architecture as the build.

```powershell
node scripts/check-notices.mjs --inspect
node scripts/check-notices.mjs --inspect --target aarch64-pc-windows-msvc
```

These commands need no build caches, network or staged files. They check versioned file
selection, app architecture, member names and streamed bytes without executing either
binary. Keep the original build evidence too. Only the rendered script shows where the
files go and how they are removed. NSIS generates the uninstaller. The check only
confirms a single entry for it.

### Review inputs and changes

`node scripts/check-notices.mjs` checks [the review](../scripts/notices.json) offline
against the complete Cargo and npm locks and Rust toolchain file. Any change, even a
workspace version bump, requires review. Compare old and new inventories and original
texts, including attributions, license choices, nested code and source obligations.
Identify every new runtime helper. Record exact inputs, selectors, SHA-256s and final
file hashes only after independent comparison. The review fingerprint in
[notice-review.mjs](../scripts/notice-review.mjs) hashes the UTF-8 output of
`JSON.stringify` on the parsed review in file order. Update it last. Never accept
hashes automatically or commit generated upstream material.

- **Rust.** For each of `x86_64-pc-windows-msvc` and `aarch64-pc-windows-msvc` run
  `cargo tree --locked -p yaw --features custom-protocol --target <triple> -e normal,no-proc-macro --prefix none --no-dedupe --format "{p}|{l}|{lib}"`.
  Match unique rows to locked metadata for that target. Both currently yield 139 external
  crates. This covers potentially compiled normal dependencies, including code that might
  be eliminated. Build tools, dev dependencies, proc macros, crossbeam examples and
  uuid's non-Windows WebCrypto helper are outside that inventory.
  Check both Brotli grants, the decompressor's BSD file, both alloc crates, dpi and libm,
  Unicode data, Jiff's [2026f data license](https://data.iana.org/time-zones/releases/tzdata2026f.tar.gz),
  nested notices and Rust's library page and associated licenses. Check for relative
  links in any replacement library page and supply their targets. Tao 0.38.0 has no
  separate NOTICE. Include its Apache license, SPDX and source attributions and
  [keyboard notice through the W3C short notice](https://github.com/tauri-apps/tao/blob/1a6ec5fe71df07ecf24603b2de0cb84c5915cb98/src/keyboard.rs).
  For alloc-stdlib, ts-rs and both WebView2 wrappers, compare repository coordinates
  and published revisions with the review before reading the upstream root LICENSE.
- **UI.** Compare all five production packages and the installed Vite and Tauri CLI to
  `npm ci` inputs. For runtime or tooling changes, run
  `node node_modules/vite/bin/vite.js build --sourcemap --outDir <empty-external-directory>`
  from `ui`. Review the JS and map sources together. The current output uses Solid core
  and web, Tauri core and event, bundled tslib and Vite's injected modulepreload code.
  Preserve the complete Microsoft header and Vite core MIT text. Never ship audit maps.
- **WebView2.** Compare the [SDK package](https://www.nuget.org/packages/Microsoft.Web.WebView2/1.0.3800.47),
  LICENSE and NOTICE, and both static loaders with the review. Each loader must match
  its copy in webview2-com-sys 0.39.1 and the release build script's output. Check
  the selected link directory. Use a fresh build in a clean checkout if multiple runs
  remain. The wrapper MIT license is separate. The browser runtime stays outside YAW.
- **NSIS.** Verify the [3.13 ZIP](https://github.com/tauri-apps/binary-releases/releases/download/nsis-3.13/nsis-3.13.zip)
  and [plugin ZIP](https://github.com/tauri-apps/nsis-tauri-utils/releases/download/nsis_tauri_utils-v0.6.1/nsis_tauri_utils.zip)
  before unpacking. Both steps check the whole trees under `target/.tauri` before
  and after bundling. Each tree pin hashes UTF-8 JSON pairs of slash-separated relative
  filename and lowercase file SHA-256, sorted by case-sensitive JS path order, without
  whitespace. Use a fresh checkout on drift. Leave shared tools alone.
  Check `Target x86-unicode`, Unicode, solid LZMA, app ARCH and the early plugin
  directory `NSIS-plugins/nsis_tauri_utils-0.6.1/Plugins/x86-unicode` on both builds.
  The later compatibility directive alone proves nothing about the selected DLL.
  Match the streamed plugin, System, nsDialogs, StartMenu and the wizard bitmap against
  the reviewed tools. Full 7-Zip 26.06 listed StartMenu.dll as 13,316 bytes in a solid
  build but streamed the correct 7,680 bytes. Always check actual bytes.
  Include NSIS COPYING, the original plugin MIT text and plugin dependency grants.
  The [plugin tag](https://github.com/tauri-apps/nsis-tauri-utils/tree/nsis_tauri_utils-v0.6.1)
  gives constraints for nsis-plugin, semver and windows-sys (which uses windows-link)
  without a Cargo.lock. Review those sources and grants again before distribution.
  The DLL pin alone cannot establish exact transitive build versions.

### Recipient access and retention

Verify these files next to `yaw.exe` against the `files` pins in the review. Retain the
matching source archives, license texts, checksums and build evidence for every release
outside the repository. Provide recipients with a working route to those retained copies.
Check both upstream downloads without signing in and test the distributor route before
distribution. Recheck on publication. Stop if source is unavailable, changed or incomplete.
Modified covered code needs matching source and preserved notices before it can ship.

Include the following information in release notes with the actual distributor contact
route and verified links and digests for that release.

- Open `THIRD-PARTY-NOTICES.txt` in the chosen install folder for component terms and
  `ThirdParty/COPYRIGHT-library.html` for Rust library credits. YAW's MIT license
  leaves your rights under the component licenses intact.
- The full [option-ext 0.2.0 source](https://static.crates.io/crates/option-ext/option-ext-0.2.0.crate)
  is included offline at no cost in `ThirdParty/option-ext-0.2.0.crate` under
  [MPL-2.0](https://www.mozilla.org/en-US/MPL/2.0/). See `ThirdParty/option-ext-LICENSE.txt`.
  Copy the archive to an empty directory and run `Get-FileHash -Algorithm SHA256 option-ext-0.2.0.crate`.
  Expect `04744f49eae99ab78e0d5c0b603ab218f515ea8cfe5a456d7629ad883a3b6e7d`.
  Extract the gzip tar archive with `tar -xzf option-ext-0.2.0.crate`. Compare the extracted
  LICENSE.txt with the installed license, SHA-256
  `66a3107d5ad6a058aab753eaac2047ccb2ed0e39465dd0fe5844da3e300d5172`.
- The NSIS 3.13 LZMA decoder and module use the [CPL with a linking exception](https://nsis.sourceforge.io/License).
  Get [the source archive](https://codeload.github.com/nsis-dev/nsis/tar.gz/a4ba28e60bd9e7c271cd2bfc1558889ce3355653)
  at revision `a4ba28e60bd9e7c271cd2bfc1558889ce3355653`. Verify SHA-256
  `bf9ebdefc2b26850bc5da8f2f505cb34aa364dd8cf49dd49f93d532c94accb4a`
  before using `tar -xzf <archive>` in an empty folder. Check `Source/7zip`, including
  LZMADecode.c and its header. Review any repack before accepting a different hash.
  Request either source archive through the distributor's release channel with the YAW version.

## Release procedure

Keep the evidence for each release outside the source tree. Stop on any discrepancy.
A successful workflow alone never authorizes publication.

### 1. Prepare the release PR

- Pick an unused, increasing `MAJOR.MINOR.PATCH` following [SemVer](https://semver.org/).
  Treat documented behavior, supported Windows versions and settings compatibility as the
  user contract. Increment patch for compatible fixes, minor for compatible features and
  major for breaking changes. Reset lower fields to zero. During `0.y.z` development,
  advance the minor for features or breaking changes and call out breaks explicitly.
  Keep old settings loadable through migrations and retain a synthetic sample per released
  config format in [core tests](../crates/yaw-core/tests/samples).
- Set `workspace.package.version` in [Cargo.toml](../Cargo.toml). The
  [yaw package](../src-tauri/Cargo.toml) inherits it. Refresh the workspace entries in
  `Cargo.lock`, review the diff for unrelated changes and check the version in About.
- Use only stable tags of the form `vMAJOR.MINOR.PATCH` without leading zeroes,
  pre-release suffixes or build metadata. Never publish a manual preview.
  A public beta channel would need its own tag, validation and upgrade rules.
- Draft the notes from the changes since the last public tag and check the linked PRs.
  For the first release, describe what the app does and its limits. Use the following
  outline, omitting empty sections. Remove internal references and personal details.

```text
YAW <version> — <date>
Highlights and fixes
Breaking changes, settings migration and upgrade instructions
Windows requirements, known limits and tested architectures
Security fixes and links to published advisories
Unsigned downloads by architecture, Windows warnings and verification instructions
Third-party notices, source links, checksums and distributor contact
Source tag, commit, Release run and changes since the previous release
```

### 2. Clear the gates

Keep a checklist with the candidate SHA, check results, test coverage and maintainer
approval outside the source tree. Stop on a missing, failed or skipped required check.
If the commit changes, repeat the checks on the new candidate.

- [ ] **Public readiness.** Confirm [DESIGN §13](DESIGN.md#13-before-a-public-release)
  before the first public release. Review the license, app identity, security reporting
  route, README, screenshots, links and Windows limits. Audit history and GitHub content
  before changing visibility, including old runs, artifacts and drafts. Protect `main`
  and require **CI gate**, with force pushes and deletion blocked. Restrict version tag
  creation to the maintainer and prevent updates and deletion. Check these protections
  on every release. Only tag a trusted revision whose workflow and checks were reviewed.
- [ ] **Distribution.** Confirm redistribution rights for the dependencies actually
  shipped. Complete the [notice and source checks](#third-party-notices-and-source) on
  both targets before tagging or any external distribution. Verify the compressed
  payloads, retained copies, source access for recipients and release notes, including
  the [MPL-covered source](https://www.mozilla.org/en-US/MPL/2.0/). Resolve every
  licensing or provenance question before a public artifact can appear.
- [ ] **Security and relevance.** Review changes since the last release, dependency and
  security alerts, workflow permissions, pinned actions and lockfiles. Check the gate's
  privacy, gitleaks, cargo-deny and npm audit results. Run `node scripts/check.mjs public-check`
  separately and review the checks listed by `node scripts/check.mjs list`.
  Inspect docs, images, executable metadata
  and installers for stale claims, secrets, local paths or personal data. Repeat on final
  assets. Resolve findings before proceeding.
- [ ] **Merge candidate.** Follow [the PR process](ROADMAP.md#finish-pr--ci) and
  [check setup](../AGENTS.md#checks). From a clean Windows checkout with gitleaks on PATH
  run `node scripts/check.mjs ui-install gate`. Require the PR's **CI gate**, maintainer
  approval and the exact tested commit on `main`. Confirm [CI](../.github/workflows/ci.yml)
  also passed there. Release builds run a subset of checks.
- [ ] **Desktop and UI.** Arrange the opt-in desktop tests with the maintainer present
  and only on explicit request. They change the real desktop. Follow
  [DESIGN §4.7](DESIGN.md#47-tests-and-guardrails) one file at a time, confirm restoration
  and record the results. Compare light and dark UI fixtures with the mockup for UI changes.
  Check theme switching, wallpaper per display, Explorer refresh, notifications, HDR where
  supported and absence of network calls by YAW.
- [ ] **Both architectures.** Use a manual build of the reviewed revision to check both
  hosted builds. Local `dev` and `gate` omit ARM64. For a local cross-build use the
  [README instructions](../README.md#development). Arrange a Windows 11 PC of each
  architecture for draft checks. Cross-compilation alone gives no runtime evidence.
- [ ] **Release immutability.** Prefer enabling [immutable releases](https://docs.github.com/en/code-security/concepts/supply-chain-security/immutable-releases)
  before creating the draft. The maintainer can select **Settings → Releases → Enable
  release immutability** in the [repository settings](https://docs.github.com/en/code-security/how-tos/secure-your-supply-chain/establish-provenance-and-integrity/prevent-release-changes).
  This applies to future releases. It locks the tag and assets at publication. Drafts
  remain editable, and published notes can still change.

### 3. Tag the tested commit

From a clean checkout fetch `origin/main` and tags. Require `git rev-parse HEAD` and
`git rev-parse origin/main` to equal the full approved commit SHA on the checklist.
Run `node scripts/check-release.mjs --tag vMAJOR.MINOR.PATCH` with the proposed tag.
The [validator](../scripts/check-release.mjs) checks syntax, locked Cargo version and
`origin/main` ancestry. Confirm separately that this is a new, increasing version and
that no matching remote tag, release or draft exists.

**Maintainer only.** Create an annotated stable tag on that exact SHA, verify its
commit and push only that tag to `origin`. Agents never push version tags. Never move
or reuse one. Check that GitHub resolves the tag to the same commit.

Watch **Release** for that tag push. Require `build_x64`, `build_arm64`, `attest`
and `draft` to succeed in the **same run and attempt**. Record the run URL, attempt,
tag, commit, artifact IDs, upload digests and provenance link. Verify the two hosted
Windows jobs ran the right installer checks and uploaded only their own setup.

**Failure or uncertainty.** Stop. Inspect the remote tag, all attempts, public artifacts,
attestations and any release or partial draft. Creation and upload are separate requests.
Never overwrite an existing release, repair the tag, reuse earlier results or retry
automatically. Leave any existing or uncertain draft for maintainer inspection. Only
for a transient failure with the original tag and commit confirmed and no matching
draft or release, rerun **all jobs** so both installers are fresh. If anything is
ambiguous, stop again. Source or workflow fixes require a new version through the PR
and gates.

### 4. Verify the three draft assets

Check for one unpublished draft with the expected tag and the review placeholder.
Require exactly `YAW_<version>_x64-setup.exe`, `YAW_<version>_arm64-setup.exe` and
`SHA256SUMS.txt`, all uploaded. Download them from that draft into an empty directory.
Check names, byte sizes and SHA-256 digests against the release API and the run evidence.
Reject substitutions from other attempts, manual builds or local rebuilds.

Authenticate a current [GitHub CLI](https://cli.github.com/) for GitHub.com with
`gh auth login`. Open PowerShell in the download directory. Substitute the stable tag
and full trusted commit from the approved upstream revision on your checklist. The
annotated tag object's own ID differs from the commit. Run this whole block before
executing either installer.

```powershell
& {
    $ErrorActionPreference = 'Stop'
    $tag = '<trusted-stable-tag>'
    $commit = '<full-reviewed-commit>'
    if ($tag -cnotmatch '\Av(0|[1-9][0-9]*)(\.(0|[1-9][0-9]*)){2}\z' -or
        $commit -cnotmatch '\A[0-9a-f]{40}\z') { throw 'Check the tag and commit.' }
    $version = $tag.Substring(1)
    $x64 = "YAW_${version}_x64-setup.exe"
    $arm64 = "YAW_${version}_arm64-setup.exe"
    $items = @(Get-ChildItem -LiteralPath . -Force)
    if ($items.Count -ne 3) { throw 'Use a folder with only the three downloads.' }
    foreach ($name in $x64, $arm64, 'SHA256SUMS.txt') {
        if ($items.Name -cnotcontains $name) { throw 'Unexpected filename.' }
        $item = Get-Item -LiteralPath $name
        if ($item.PSIsContainer -or $item.Length -le 0 -or
            ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw 'Unexpected file.' }
    }
    $bytes = [IO.File]::ReadAllBytes((Get-Item -LiteralPath 'SHA256SUMS.txt').FullName)
    $text = [Text.Encoding]::ASCII.GetString($bytes)
    $pattern = '\A([0-9a-f]{64})  ' + [regex]::Escape($x64) +
               '\n([0-9a-f]{64})  ' + [regex]::Escape($arm64) + '\n\z'
    $checks = [regex]::Match($text, $pattern)
    if (!$checks.Success) { throw 'Invalid or ambiguous checksum list.' }
    $index = 1
    foreach ($file in $x64, $arm64) {
        $hash = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant()
        if ($hash -cne $checks.Groups[$index].Value) { throw 'Installer checksum mismatch.' }
        gh attestation verify "$file" --repo tsaygree/yaw `
            --signer-workflow tsaygree/yaw/.github/workflows/release.yml `
            --source-ref "refs/tags/$tag" --source-digest "$commit" --deny-self-hosted-runners
        if ($LASTEXITCODE -ne 0) { throw 'Build provenance verification failed.' }
        $index++
    }
    'Verified both installers'
}
```

Stop on any failure or missing evidence. The list must be ASCII with two lowercase
SHA-256 entries, each followed by two spaces, the exact basename and LF, x64 first.
Matching hashes detect changed files. A replacement list could match replacement files.
[Verify provenance](https://cli.github.com/manual/gh_attestation_verify) for each installer.
Inspect the verified statement (repeat the command with `--format json` for details)
and linked run. Match the workflow, source tag, commit, run and attempt. Require exactly
two subjects, one for each installer name and SHA-256 digest. The list itself is outside
the attestation. This depends on trust in the reviewed revision and hosted build.
Neither check supplies Windows publisher trust or proves safety.

### 5. Test on native Windows 11

On both x64 and ARM64, verify the downloads again on the test PC before running the
matching setup. Use disposable accounts and settings.

1. With a trusted full 7-Zip, extract the single `yaw.exe` from the verified setup
   into an empty scratch directory without running it. Record its SHA-256 and check
   the target architecture. Compare the installed `yaw.exe` bytes against this payload
   after install and upgrade. Use `Get-FileHash -LiteralPath <file> -Algorithm SHA256`.
2. Test a clean per-user install, launch, About version, tray and settings. Upgrade from
   the previous public version when available, keeping application data. Check settings,
   startup choice and notifications. Repeat in a custom install folder.
3. Check all four [notice and source files](#recipient-access-and-retention) offline
   after install and upgrade, including extraction and hashes. Try uninstall with and
   without data removal. Both must remove the resources and empty `ThirdParty` folder.
   Confirm an unrelated file in a custom `ThirdParty` folder survives nonrecursive
   cleanup and settings stay in the default data location unless removal was selected.
4. Record Windows protection behavior for setup, installed app and uninstaller.
   [SmartScreen](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/smartscreen-reputation)
   may warn about an unsigned download. Windows 11 [Smart App Control](https://support.microsoft.com/en-us/windows/security/threat-malware-protection/smart-app-control-frequently-asked-questions)
   in enforcement mode can block unsigned installers and apps with insufficient reputation.
   Investigate blocks and document limitations. Never disable protections to pass a test.

### 6. Review and publish

1. Replace the placeholder with reviewed notes. Include the unsigned status, Windows
   limits, [download verification](../README.md#verify-your-download), exact source tag,
   commit, run link, checksums, notice and source details and distributor contact.
   Recheck source access. Coordinate with everyone who can edit the draft. A concurrent
   edit can race even a successful workflow.
2. Immediately before publishing, recheck the remote tag and commit, unique draft,
   final notes, three assets and provenance against the checklist. Repeat checks on
   fresh downloads. Stop for maintainer inspection on any unexpected change.
   **Only the maintainer clicks Publish** for the reviewed latest stable release.
3. Check the public page, latest link and source access. Download the three public
   assets again into a fresh directory and repeat the checksum and build provenance
   checks. For immutable releases, also confirm the Immutable label and
   [verify the release attestation](https://docs.github.com/en/code-security/how-tos/secure-your-supply-chain/secure-your-dependencies/verify-release-integrity)
   in the upstream checkout with `gh release verify <tag>` and
   `gh release verify-asset <tag> <file>` for each downloaded asset. This additional
   attestation binds the published tag, commit and assets. Build provenance remains
   required. Announce the release only after all checks pass.

### Updates and other channels

YAW makes no update requests. After publication, users can compare About with the latest GitHub release or
[watch releases](https://docs.github.com/en/subscriptions-and-notifications/get-started/configuring-notifications).
Download the matching unsigned installer, [verify it](../README.md#verify-your-download),
quit YAW and install over the existing version, keeping application data.

- **WinGet** is the next channel to consider. Submit a [manifest](https://learn.microsoft.com/en-us/windows/package-manager/package/manifest)
  with version-specific GitHub asset URLs, architecture and SHA-256 for each installer.
  Validate silent install, `winget upgrade` and uninstall before recommending it.
- **Microsoft Store** needs a separate [packaging decision](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/choose-distribution-path).
  An EXE listing still needs publisher signing and an update plan. Evaluate MSIX for
  Store-managed updates only after testing startup, identity, settings migration and uninstall.
  Neither channel is required for the first release.

### If a release is bad

1. **Contain.** Pause promotion, record versions, hashes and affected systems. For a
   dangerous build, warn users immediately in the release title and notes and point
   them to a safe version or advise them to stop using YAW. Withdraw affected listings
   and downloads. Immutable assets cannot be removed individually. If necessary, the
   maintainer can delete the entire release after preserving evidence and posting the
   warning elsewhere. Keep the tag reserved. Check the latest link again.
2. **Handle security reports privately.** Follow the repository security policy. Use a
   [draft security advisory](https://docs.github.com/en/code-security/concepts/vulnerability-reporting-and-management/repository-security-advisories)
   to coordinate the fix and request a CVE when appropriate. If workflow access or
   provenance is suspect, suspend releases, review permissions and tag history, audit
   affected runs and attestations and revoke compromised access before resuming.
3. **Fix forward.** Ship a minimal fix or revert through the same PR, gates, new patch
   version, tag and draft review. Never replace published files in place. Older YAW
   versions can set newer settings aside, so test recovery with a backup before giving
   downgrade instructions. Publish affected and fixed versions, mitigations and any
   advisory alongside the fix. Link the correction from the old release if retained
   and verify every distribution channel.

## Check existing signatures

**Optional future Authenticode builds only.** The unsigned release process above does
not use this check. A switch to signing would need a reviewed provider, isolated
credentials and new workflow and policy review. Sign, timestamp and verify each app
before bundling, preserve its bytes, then sign, timestamp and verify each setup before
computing final hashes and provenance.

Run this standalone check from a trusted checkout on Windows with Node.js 24, Rust and a
compatible Windows SDK. It uses the newest available x64 SDK
[SignTool](https://learn.microsoft.com/en-us/windows/win32/seccrypto/signtool) under
`ProgramFiles(x86)`. Check the installed `signtool verify /?` for the `/sha1` signer option.
The check runs only on explicit request, outside `dev`, `gate` and the workflows. It never
builds, signs or runs a candidate. **Unsigned builds are expected to fail.**

Have all four files from the [build table](#third-party-notices-and-source) in place.
Substitute the stable `yaw` version from locked Cargo metadata for `<version>`.
Each NSIS directory must contain exactly one `*-setup.exe`.

Obtain the approved publisher's leaf certificate thumbprint independently from a trusted
record. Never derive it from the files under review. Replace the placeholder with exactly
40 hexadecimal digits without separators. This PowerShell example sets it for this process
and restores the previous value on exit.

```powershell
$previous = $env:YAW_SIGNER_THUMBPRINT
try {
    $env:YAW_SIGNER_THUMBPRINT = '<approved-leaf-thumbprint>'
    node scripts/check.mjs verify-signatures
    if ($LASTEXITCODE -ne 0) { throw 'Signature verification failed.' }
} finally {
    $env:YAW_SIGNER_THUMBPRINT = $previous
}
```

The check requires one approved leaf for all four files. Approve each replacement and
update the trusted record before rotating the thumbprint. A provider with short-lived
certificates may rotate between files. Review that policy before enabling such a provider.

SignTool checks all embedded signatures under Windows Authenticode policy and warns on
missing timestamps. Only exit code zero passes. A warning, error, missing prerequisite or
incomplete set fails the check. Local system trust can include private roots. Independently
confirm the approved publisher and public trust on clean Windows installations.

The SHA-1 thumbprint identifies the certificate. Independently verify
SHA-256 file digests and RFC 3161 timestamps with SHA-256 for every signature. The command
alone cannot prove these algorithms, build provenance, target architecture, the identity
of the compressed payload or Windows reputation.
