# YAW — Roadmap and workflow

**Status:** approved 2026-11-13. The app design is in [DESIGN.md](DESIGN.md).

## 1. Workflow

### Work items

- Work is tracked as **beads** ([`bd`](https://github.com/steveyegge/beads)) with the prefix
  `yaw-`, kept locally. Each roadmap item below becomes one or more beads with their
  dependencies.

### Full pipeline (default)

Every bead that touches logic goes through a test-first agent pipeline, one git worktree and
branch per bead:

| Step | Role | Job |
|---|---|---|
| 1 | Planner | Investigates and writes a plan: every requirement mapped to the check that proves it |
| 2 | Reviewer | Rejects the plan with findings, or turns it into a detailed spec with a test spec |
| 3 | Tester (red) | Writes the spec's tests and shows they fail on the current code |
| 4 | Coder (green) | Makes the tests pass without changing any test file |
| 5 | Tester (verify) | Checks the tests are untouched and green, runs the development checks |
| 6 | Planner | Final verification, then reports done |

- The Planner and Reviewer come from different model families, so they check each other.
- Caps: 3 plan-review rounds per cycle and 3 cycles; past a cap, the maintainer decides.
- The failing-test ("red") commits are folded into the commit that makes them pass, so no
  commit with failing tests reaches `main`.
- Pipeline state, reports and screenshots live **outside the repo** (DESIGN.md §8).

### Light lane

One agent session, the same rules, still PR + CI. Only for changes with **no logic**: docs,
styles, text, CI config. Anything touching the schedule, slideshows, config, the engine or
Windows code takes the full pipeline.

### Finish: PR + CI

1. The release gate (all checks, DESIGN.md §4.7) runs once locally on the merge candidate.
2. The branch is pushed and a pull request is opened against `main`.
3. The **CI gate** must be green.
4. The maintainer reviews and merges.
5. The pull request's branch is deleted right after the merge, on GitHub and locally.

Nothing is pushed without the maintainer's approval. Branch protection isn't available for
this private repository on its current GitHub plan, so "CI must pass before merge" is a
process rule written in `AGENTS.md`. It becomes enforced branch protection once the repo is
public (DESIGN.md §13).

### Rules for agents

`AGENTS.md` (with `CLAUDE.md` pointing to it) holds the rules: architecture boundaries,
guardrails, tests, privacy, commits, PRs. It is written in phase 0.

## 2. Phases and milestones

```
0 Bootstrap ─┬─► 1 Risk tests ─────────────┐
             │                             ▼
             └─► 2 Core ──┬─────────► 3 Windows ──► 4 Shell ──► M1
                          │                                     │
                          └─► contract ──► 5 UI (fake backend) ─┴─► M2 ──► 6 Ship ──► M3 ──► 7 Displays ──► M4
```

| Phase | What | How | Ends with |
|---|---|---|---|
| **0 Bootstrap** | Workflow, empty app skeleton, CI | By hand, through PRs | First green CI run; roadmap filed as beads |
| **1 Risk tests** | The four Windows experiments (DESIGN.md §11) | One agent writes them; the maintainer watches the screen | DESIGN.md updated with the answers |
| **2 Core** | `yaw-core`: model, rules, engine, contract | Full pipeline | Every behaviour rule covered by tests |
| **3 Windows layer** | Theme, wallpaper, system events, folders | Full pipeline | Real Windows calls behind tested interfaces |
| **4 Shell** | Engine thread, tray, autostart, the Tauri command | Full pipeline | **M1: YAW without a UI**, used daily with a hand-edited `config.json` |
| **5 UI** | The SolidJS settings window | Full pipeline for logic, light lane for styling | **M2: feature complete** (v1 features) |
| **6 Ship** | Installer, release workflow, ARM64 | Mixed | **M3: v0.1**, an installable private draft release |
| **7 Displays** | Per-display backgrounds (F12) | Full pipeline | **M4: v0.2** |

Phases 1 and 2 run in parallel. Once the UI↔Rust contract exists, the UI runs in parallel
with phases 3 and 4.

### Phase 0: Bootstrap

1. **Prerequisites:** Rust stable with the `aarch64-pc-windows-msvc` target, Visual Studio
   Build Tools with the C++ workload (x64 and ARM64), Node.js LTS, WebView2 (included in
   Windows 11).
2. **Pipeline tooling (outside the repo):** opt-in support for a configurable base branch
   (`main`), the PR finish and the light lane, without changing behaviour for other
   projects that use the same tooling.
3. **Skeleton:** Cargo workspace with empty `yaw-core` and `yaw-windows`; a Tauri app that
   shows a tray icon; the Vite UI; `AGENTS.md` + `CLAUDE.md`; the guardrail and privacy
   scripts; `ci.yml` with the CI gate; Dependabot.
4. **Beads:** the roadmap filed as beads with dependencies.

### Phase 1: Risk tests

Small commands in `yaw-windows/examples/` (e.g. `theme dark`, `wallpaper color #1E3A8A`). The
maintainer runs them and watches; the answers go into DESIGN.md. Code that works becomes the
start of phase 3.

1. Theme refresh (fallback: generated `.theme` file).
2. Virtual desktops: current desktop only, or all?
3. Solid color: persists across sign-out; Windows slideshow and Spotlight off.
4. Several displays: picture per display, color next to picture, ID stability, HDR `.jxr`.

### Phase 2: Core

- Config model: defaults, validation, version, migration, empty-space color.
- `state.json` model, per display.
- Schedule: theme at a given time, next switch, midnight wrap, daylight-saving time.
- Manual control: switch until the next switch, three pause kinds, expiry, resume, apply-once.
- Slideshow: shuffle bag, interval, saved position, one step after sleep or unlock, file types.
- The user's own background: snapshot per display, restore, the user's changes win.
- Problems as state, with their texts.
- **Engine:** desired vs last applied, ordering, next wake-up, safety check, panic recovery.
- **UI↔Rust contract:** commands, snapshot, ts-rs generation, fixtures. This unblocks the UI.

### Phase 3: Windows layer

- Theme (method decided by risk test 1).
- Wallpaper: picture + fit, color, empty-space color, reading the current background per
  display, turning Windows' slideshow off.
- System events: wake, unlock, sign-in, clock and time-zone change, displays changed.
- Folder scan (links skipped, depth limit), WIC image check, in-memory thumbnails.
- Capability report (supported fits, HDR support).

### Phase 4: Shell → M1

- Engine thread with its inbox and timer; system events wired in.
- Tray: icon, warning dot, tooltip, menu, notifications.
- Autostart and single instance.
- The `send` command, the two events, the locked-down capability and CSP.
- Settings window created on open, destroyed on close; WebView2 folder and InPrivate mode.
- Hand-edited `config.json` picked up within a minute.

**M1** is the first real use: YAW runs daily from a hand-edited config, well before the UI.

### Phase 5: UI → M2

- Windows 11 style layer and base components.
- Schedule card with the timeline; pause flyout; status line.
- Theme cards: preview, background forms, empty-space color.
- Palette, recent colors, slideshow color list, custom color picker.
- Problems at their settings; the notification bar with Undo; Reset all; About with Copy
  details.
- Browser mode with the fake backend and Rust fixtures, for headless visual checks.

### Phase 6: Ship → M3

- NSIS per-user installer; uninstall removes the autostart entry and the notification identity key, and
  `%LocalAppData%\Yaw` when "Delete the application data" is ticked.
- `release.yml` producing a draft release for x64 and ARM64.

### Phase 7: Displays → M4

- Config version 2 and its migration; display identity (hashed key + model name).
- Per-display, per-theme settings in the engine; shared slideshows "same / different".
- Native vs drawn pictures (`Rendered\`), HDR rule, Span rule.
- Displays list in each theme column; Identify displays.

## 3. Milestone acceptance

At each milestone the maintainer runs the opt-in desktop tests and a short manual checklist:

- the taskbar, Start and Explorer refresh fully on a theme switch, with no visible flicker;
- backgrounds, slideshows, pause and manual switches behave as in DESIGN.md §6;
- notifications appear once per new problem;
- HDR pictures show as HDR (M4);
- YAW and its WebView2 processes open no network connections;
- mutation testing (cargo-mutants) on `yaw-core` finds no surviving mutants that matter.
