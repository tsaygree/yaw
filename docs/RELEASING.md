# Releasing YAW

**Public releases are blocked. Do not create or push a release tag.** No signing provider
is configured. The [Release workflow](../.github/workflows/release.yml) has one read-only
build job, no signing access and no draft or publication step. All workflows forbid secrets
and write permissions. Making the source public and distributing binaries require separate
decisions. Third-party notices and source access also remain open release requirements.

## Current workflow

- On a **matching tag push**, each matrix job validates the stable version against
  locked Cargo metadata and checks the commit's ancestry on `origin/main`. Invalid tags fail
  validation. A valid tag reaches a deliberate failure before UI dependency installation,
  build or upload. No variable or verification result can unlock this route.
- For a **manual preview**, run **Actions → Release → Run workflow** on the candidate ref and
  record the commit. This skips tag validation and builds unsigned x64 and ARM64 NSIS
  installers without caches. Both builds use
  [`tauri bundle --no-sign --no-binary-patching`](https://v2.tauri.app/reference/cli/#bundle)
  so bundling leaves the app unchanged. Only private dispatches upload the installers as
  `unsigned-preview-x64` and `unsigned-preview-arm64` for seven days. Public dispatches can
  check the builds without uploading. Keep previews private.
- **Before any visibility change**, stop new private dispatches and drain queued and active
  runs. The upload condition reads repository visibility from the
  [event at dispatch](https://docs.github.com/en/actions/reference/workflows-and-actions/contexts#github-context).
  Anyone signed in with repository read access can
  [download artifacts](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/download-workflow-artifacts).
  Audit old workflow revisions, reruns, artifacts and drafts. Prevent reuse of old runs and
  revisions, including reruns with private event data. Remove private previews or wait for
  expiry and confirm they are gone before changing visibility. Leave repository settings
  unchanged during preparation.

## Check existing signatures

Run this standalone check from a trusted checkout on Windows with Node.js 24, Rust and a
compatible Windows SDK. It uses the newest available x64 SDK
[SignTool](https://learn.microsoft.com/en-us/windows/win32/seccrypto/signtool) under
`ProgramFiles(x86)`. Check the installed `signtool verify /?` for the `/sha1` signer option.
The check runs only on explicit request, outside `dev`, `gate` and the workflows. It never
builds, signs or runs a candidate. **Unsigned previews are expected to fail.**

Have all four files in place. Substitute the stable `yaw` version from locked Cargo metadata
for `<version>`. Each NSIS directory must contain exactly one `*-setup.exe`.

| Target | File relative to the checkout |
|---|---|
| x64 app | `target/release/yaw.exe` |
| x64 installer | `target/release/bundle/nsis/YAW_<version>_x64-setup.exe` |
| ARM64 app | `target/aarch64-pc-windows-msvc/release/yaw.exe` |
| ARM64 installer | `target/aarch64-pc-windows-msvc/release/bundle/nsis/YAW_<version>_arm64-setup.exe` |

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

The SHA-1 thumbprint identifies the certificate. Before activation, independently verify
SHA-256 file digests and RFC 3161 timestamps with SHA-256 for every signature. The command
alone cannot prove these algorithms, build provenance, target architecture, the identity
of the compressed payload or Windows reputation.

## Future release procedure

Before tagging, meet the [signing requirements](#signing-and-provenance-requirements-for-activation)
and have the maintainer approve and enable the reviewed release workflow. GitHub Releases
will be the download page and changelog. Only the maintainer may push a version tag and,
after separate review, publish a draft. A successful build or signature check never
authorizes publication.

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
Downloads by architecture, expected signer and verification instructions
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
  and require **CI gate**. Check these settings still hold on later releases.
- [ ] **Distribution.** Review the dependencies actually shipped. Bundle required
  third-party notices and tell recipients how to obtain the corresponding source for
  [MPL-covered components](https://www.mozilla.org/en-US/MPL/2.0/).
  Test access to that source and delivery of the notices before any external distribution.
- [ ] **Signing.** Review the provider, publisher, approval rules and certificate rotation.
  Rehearse protected signing and the four-file verification above. Check digest and timestamp
  algorithms independently. Stop if any required check or signing control is missing.
- [ ] **Security and relevance.** Review changes since the last release, dependency and
  security alerts, workflow permissions, pinned actions and lockfiles. Check the gate's
  privacy, gitleaks, cargo-deny and npm audit results. Run any separate public-readiness
  checks listed by `node scripts/check.mjs list`. Inspect docs, images, executable metadata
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
- [ ] **Both architectures.** Rehearse the Release workflow. Local `dev` and `gate` omit
  ARM64. For a local cross-build use the [README instructions](../README.md#development).
  Require both builds and arrange a Windows 11 PC of each architecture for the draft
  checks below. Cross-compilation alone gives no runtime evidence.

### 3. Tag the tested commit after activation

From a clean checkout of the approved commit, fetch `origin/main` and tags. Compare
`git rev-parse HEAD` with the recorded SHA. Run
`node scripts/check-release.mjs --tag vMAJOR.MINOR.PATCH` with the proposed tag.
The [validator](../scripts/check-release.mjs) checks syntax, the locked Cargo version and
whether HEAD is on `origin/main`. Check separately that the tag is unused and newer than
previous releases.

**Maintainer only.** Create an annotated tag on that exact SHA, verify its target and
push only that tag to `origin`. Agents never push version tags. Never move or reuse one.

Watch **Release** for that tag and SHA. Require both Windows builds and the protected
signing steps below to pass. Bind the signed files and their SHA-256 hashes to this
commit, tag and run. Only then may a separate job with `contents: write` create a draft.
It must check out no code, have no signing access, download only this run's installers
and check transfer digests and signed hashes before attaching them. If a job fails,
inspect the run and any existing draft before retrying. Retry transient failures on the
same commit only. If source or workflow changes are needed, start over with a new version.

### 4. Verify the draft and publish

1. Match the tag, SHA and run to the checklist. Download the draft installers into an
   empty directory. Expect exactly `YAW_<version>_x64-setup.exe` and
   `YAW_<version>_arm64-setup.exe`. Match each SHA-256 to its signed output from that run.
   Reject substitutions, including binaries from a manual run.
2. On native x64 and ARM64 Windows PCs check the matching setup file **before running it**.
   After installation, compare the installed `yaw.exe` SHA-256 with the signed app supplied
   to the bundler. Verify both signatures with the independently approved thumbprint and
   the trusted SDK tool. Require zero warnings, public trust, the approved publisher and a
   valid timestamp. Assess the generated uninstaller's signature and Windows protection
   behavior separately. Resolve any issues before publishing.

   ```powershell
   & '<SDK-SignTool-path>' verify /pa /all /v /tw /sha1 '<approved-leaf-thumbprint>' '<file>'
   if ($LASTEXITCODE -ne 0) { throw 'Signature verification failed.' }
   ```

3. On x64 and ARM64, test a clean per-user install, launch, About version, tray and
   settings. Upgrade from the previous public version when available, keeping application
   data. Verify settings, startup choice and notifications. Test uninstall with and without
   data removal using disposable settings. Record any Windows warnings. Investigate
   unexpected blocks and never ask users to disable protection.
4. Generate `SHA256SUMS.txt` from the two final signed installers and attach it to the
   draft. In PowerShell, in the directory containing only these two installers, run

   ```powershell
   Get-ChildItem -File YAW_*-setup.exe | Sort-Object Name | ForEach-Object {
       "{0}  {1}" -f (Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash, $_.Name
   } | Set-Content -Encoding ascii SHA256SUMS.txt
   ```

   Re-download and compare both lines with `Get-FileHash -Algorithm SHA256 "<file>"`.
   A matching hash detects changed bytes. Anyone able to replace both downloads and
   hashes could make them agree, so always check the signatures too.
5. Replace the draft text with reviewed notes. Include the signer, hashes or checksum
   link, source commit and run link. Verify any build attestations as described below.
   **The maintainer reviews the complete draft and publishes it as the latest stable
   release.** If any asset changes before publication, repeat draft review.
6. Check the public release page and links, download the published assets again and
   repeat the signature and checksum checks. For an immutable release, also
   [verify its attestation](https://docs.github.com/en/code-security/how-tos/secure-your-supply-chain/secure-your-dependencies/verify-release-integrity)
   from the repository with `gh release verify <tag>` and `gh release verify-asset <tag> <file>`
   for each asset. Confirm the latest release points to the intended version. Only then
   announce it or update other channels.

### Signing and provenance requirements for activation

- **Signing provider.** Check [Azure Artifact Signing](https://learn.microsoft.com/en-us/azure/artifact-signing/quickstart)
  (formerly Trusted Signing) first if signing must be ready before public source cutover.
  Confirm Public Trust eligibility, region, identity disclosure and cost with the maintainer.
  Otherwise consider a publicly trusted code-signing certificate with a hardware-backed
  signing service. After the source is public, assess [SignPath Foundation](https://signpath.org/terms).
  Its free program requires an eligible open-source project already released in the form to
  be signed, and the Foundation is the certificate publisher. Confirm eligibility first.
  Never publish unsigned installers to qualify.
- **Access.** Review the design, workflow and guardrails together before activation. Require
  a validated tag on `main` and explicit maintainer approval for each protected signing job.
  Isolate signing from untrusted builds and PR code. Keep keys outside the repo and runner,
  use short-lived credentials where possible and grant no signing access to the draft job.
  Keep release builds free of caches.
- **Build order.** For each target, Authenticode-sign, timestamp and verify `yaw.exe`.
  Record its SHA-256, bundle it with `--no-binary-patching` and confirm its hash is unchanged.
  Sign and timestamp the final NSIS installer. Verify all four files together and independently
  check the file and timestamp algorithms before handing installers to the draft job.
- **Windows protection.**
  [SmartScreen](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/smartscreen-reputation)
  can still warn about a new download. [Smart App Control](https://learn.microsoft.com/en-us/windows/apps/develop/smart-app-control/code-signing-for-smart-app-control)
  also checks installed executables when they run.
- **Provenance.** Today the workflow produces no build attestations. Record the source
  SHA, tag, workflow run and final hashes for every release. Prefer enabling
  [immutable releases](https://docs.github.com/en/code-security/concepts/supply-chain-security/immutable-releases)
  before publishing. Their release attestation binds the tag, commit and assets.
  For stronger build evidence, separately review
  [GitHub build attestations](https://docs.github.com/en/actions/how-tos/secure-your-work/use-artifact-attestations/use-artifact-attestations)
  for the signed installers, including scoped `id-token: write` and `attestations: write`.
  If enabled, [verify](https://cli.github.com/manual/gh_attestation_verify) each file
  before publishing with `gh attestation verify <file> --repo <owner>/<repo> --signer-workflow <owner>/<repo>/.github/workflows/release.yml --source-digest <commit>`.

### Updates and other channels

YAW makes no update requests. After publication, users can compare About with the latest GitHub release or
[watch releases](https://docs.github.com/en/subscriptions-and-notifications/get-started/configuring-notifications).
Download the matching signed installer, verify it, quit YAW and install over the existing
version, keeping application data.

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
   to coordinate the fix and request a CVE when appropriate. If signing access may be
   compromised, suspend it, rotate credentials, contact the provider about revocation
   and audit other signed builds before resuming.
3. **Fix forward.** Ship a minimal fix or revert through the same PR, gates, new patch
   version, tag and draft review. Never replace published files in place. Older YAW
   versions can set newer settings aside, so test recovery with a backup before giving
   downgrade instructions. Publish affected and fixed versions, mitigations and any
   advisory alongside the fix. Link the correction from the old release if retained
   and verify every distribution channel.
