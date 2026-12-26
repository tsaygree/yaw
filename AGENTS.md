# AGENTS.md

Rules for anyone changing YAW: people and AI agents. The design is in [docs/DESIGN.md](docs/DESIGN.md),
the plan and the workflow in [docs/ROADMAP.md](docs/ROADMAP.md), and the UI reference in
[design/mockup/index.html](design/mockup/index.html). Read the parts of DESIGN.md your change touches
before you start, and keep it current: a change to a decision updates DESIGN.md in the same PR.
Something Windows doesn't allow or makes hard, found while working, goes into the README's "Windows
limits" list in the same PR, with what YAW does about it.

## Layout

| Path | What | Rules |
|---|---|---|
| `crates/yaw-core` | Model, rules, engine, interfaces (traits), fakes for tests | No I/O, no OS calls, no clock, no threads, no randomness of its own. Only allowlisted crates. |
| `crates/yaw-windows` | Windows implementations of the core's interfaces; `examples/` = risk tests | Thin: behaviour belongs in the core. Never depends on Tauri. |
| `src-tauri` (crate `yaw`) | App shell: tray, engine thread, settings window, the one Tauri command | The only crate that uses Tauri. |
| `ui` | SolidJS + TypeScript + Vite settings window | Displays state only; never calculates status or sends file paths. |
| `scripts` | Checks (`check.mjs` and the guardrails), icon generator, screenshot tool for the visual check (`screenshots.mjs`) | Node only, no dependencies. |

## Architecture rules

These are enforced by checks; a change that needs to break one is a design decision for the maintainer.

- **The core is pure** (DESIGN.md §4.1). `crates/yaw-core/clippy.toml` bans file, network, thread,
  environment and clock calls. Its crates are limited to serde, serde_json, jiff, thiserror and ts-rs
  (dev: proptest). Time is passed in; randomness is passed in as a generator.
- **Only `yaw` uses Tauri**, directly or through another crate.
- **No panics:** `unwrap`, `expect`, `panic!`, `todo!`, `unimplemented!`, `unreachable!` and indexing
  that can panic are denied outside tests. Return errors; problems are state, not log lines (§4.5).
  The release profile never sets `panic = "abort"`.
- **No logs and no console output:** `println!`, `eprintln!` and `dbg!` are denied. YAW writes no log
  files.
- **No network:** no HTTP, WebSocket or TLS client crate, no updater (cargo-deny bans them); the CSP
  allows no remote connection.
- **Locked-down webview** (§4.6): the CSP in `src-tauri/tauri.conf.json` is fixed (scripts/check-webview.mjs
  holds the same string); no global Tauri object; no windows declared in configuration; capabilities
  grant only YAW's one command and its events; no DevTools in release builds.
- **Dependencies:** few, pinned, from crates.io and npm only. A new one needs a stated reason in the
  PR. The core's crates and the UI's npm packages are allowlisted in
  `scripts/check-architecture.mjs`; licenses and banned crates are in `deny.toml`.

## Checks

All checks run through one script, the same one CI runs:

```
node scripts/check.mjs dev     # development checks: before every commit
node scripts/check.mjs gate    # release gate: every check, on the exact commit that goes to main
node scripts/check.mjs list    # all steps; any step can also be run by name
```

- **dev:** guardrails (architecture, privacy, workflows, webview, installer, offline notice review and the tests of these
  checks), rustfmt, clippy, Rust tests, Biome, TypeScript, Vitest.
- **gate:** dev plus yaw-core coverage (at least 90% of lines), cargo-deny, the UI build, the release
  build of `yaw.exe`, the NSIS installer built from it, npm audit, gitleaks and a clean working tree.
  Both installer steps fetch pinned notice inputs and verify the compressed payload. On first use
  they verify and unpack the locked NSIS and plugin ZIPs under `target/.tauri`. Use a fresh checkout
  if that tool tree has drifted. Review [notice inputs](docs/RELEASING.md#third-party-notices-and-source)
  when changing dependencies, lockfiles or the Rust toolchain.
- On Windows the Rust steps cover the whole workspace; elsewhere only the portable crates.
- Setup: Rust comes from `rust-toolchain.toml` through rustup; Node.js 24 LTS; run
  `node scripts/check.mjs ui-install` once (npm ci in `ui/`). The gate also needs `cargo install --locked
  cargo-deny cargo-llvm-cov` and `rustup component add llvm-tools-preview`; gitleaks is optional
  locally (CI always runs it).
- Installer builds need Windows tar for input archives and a trusted full 7-Zip for solid NSIS
  payloads, which Windows tar cannot read. Use `%ProgramFiles%\7-Zip` or set `YAW_7ZIP` to an
  absolute external `7z.exe` with its matching `7z.dll`. Never run setup to check its contents.

The Windows-only `app-build-arm64` and `installer-arm64` steps need
`rustup target add aarch64-pc-windows-msvc` and Visual Studio ARM64 C++ tools. They belong to
neither `dev` nor `gate`; the Release workflow runs them to build the ARM64 installer.

## Tests

- Behaviour is tested in the core, against the fakes, test first (DESIGN.md §4.7).
- **Tests live in test folders only**, so a commit can add tests without touching production code (the
  test-first pipeline relies on it):
  - Rust: `<crate>/tests/*.rs` (integration tests against the crate's public API; the core's fakes are
    behind its `testing` feature). No inline `#[cfg(test)]` modules in `src/`.
  - UI: `ui/tests/*.test.ts`. Scripts: `scripts/tests/*.test.mjs`.
  - A Rust test file may start with
    `#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]`:
    tests may panic. Only test and example code may allow these lints (the architecture check enforces
    both rules).
  - A new test of an API that does not exist yet goes into a new test file: until the API exists, that
    file fails to compile, and the other test files must still build and pass on their own
    (`cargo test -p <crate> --test <file>`).
- Windows-layer tests use a scratch registry key (`HKCU\Software\YawTest\...`), never the real theme
  key, and temporary folders.
- **Desktop tests** change the real theme and wallpaper. They run only on request, with the maintainer
  at the PC; never run them on your own.
- Test data is generated in the test or is a small synthetic file. No real pictures, no real paths.
- A sample `config.json` of every released version stays in the core's tests and must keep loading.

## Privacy

The repository, its commit history and pull requests are public. Follow the privacy
rules in [DESIGN.md §8](docs/DESIGN.md#8-privacy-and-public-readiness).

- No machine-specific paths, user names, computer names, personal email addresses or other personal
  data in code, docs, tests, commit messages or PR texts. Use placeholders such as
  `C:\Users\<you>\...`.
- Never commit real settings (`config.json`, `state.json`), signing material, or files from the
  development pipeline or agent tools (`.claude/`, `.agents/`, `.beads/`, run state, reports,
  screenshots). The privacy check and gitleaks enforce this.

## Commits

- **Commit when the task is done and its development checks pass** (`node scripts/check.mjs dev`).
  Work in progress stays uncommitted, except where the agent pipeline's protocol says otherwise.
- A commit message has a short imperative subject (at most 72 characters) and a body that says what
  changed and why. No machine facts.
- Generated files are committed and kept current: the TypeScript contract types in
  `ui/src/contract/generated/`, the browser snapshots in `ui/src/contract/fixtures/` (written by
  the core tests), and the icons from `node scripts/make-icons.mjs`.

## Branches and pull requests

- Branch from `origin/main`: `feature/<topic>` or `fix/<topic>`, with no agent or tool names.
- Every change reaches `main` through a pull request. Branch protection on `main` requires the
  **CI gate** check to pass and blocks force pushes and branch deletion. Never merge or
  fast-forward `main` if the check is missing or has not passed.
- The PR description says what changed and why, how it was tested, what was not tested, and the
  reason for any new dependency. No machine facts.
- The maintainer reviews and decides the merge. When the maintainer says "merge", `main` is
  fast-forwarded to the exact commit CI tested.
- Right after the merge, the pull request's branch is deleted, on GitHub and locally. The
  maintainer's "merge" covers this; it needs no separate approval.
- **Lanes** (ROADMAP.md): changes with no logic (docs, styles, text, CI configuration) may take the
  light lane. Anything touching the schedule, slideshows, configuration, the engine or Windows code
  takes the full test-first pipeline.

## Push

- Never push without the maintainer's approval in the current conversation.
- Never push version tags: they start a release, and only the maintainer pushes them.
- Push only your branch. `main` moves only by the approved fast-forward merge above.
- Never force-push, never rewrite pushed history.
- Before pushing, check the new commits' messages and diffs for local paths and machine names (the
  privacy check covers files; read the messages yourself).
