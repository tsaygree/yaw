# YAW — Design

**Status:** Draft v0.6. The tech stack, the UI (clickable mockup at `design/mockup/index.html`)
and the architecture (§4) are approved. The app and Windows installers build from source.
The v0.1 release plan uses unsigned installers, checksums and GitHub build provenance (§13). See
[ROADMAP.md](ROADMAP.md) for the plan and development workflow.

## 1. Goal

YAW (*Yet Another Wallpaper*) switches Windows 11 between light and dark mode on a daily
schedule and gives each mode its own desktop background: a picture, a solid color, or a
slideshow of either.

Inspired by [Auto Dark Mode](https://github.com/AutoDarkMode/Windows-Auto-Night-Mode).
YAW keeps the tray utility small by running the Rust core in a Tauri 2 shell and loading
the SolidJS interface only when the settings window opens.

### Example setup

| | Light | Dark |
|---|---|---|
| Time | 08:00 – 16:59 | 17:00 – 07:59 |
| Background | Picture slideshow from a folder, every 1 min, Fill | Color slideshow `[blue, gray, black, brown]`, every 2 min |

With several displays (planned, §6.7), one display can differ: for example an OLED display
shows HDR screenshots from its own folder every minute against burn-in, while the other
displays change pictures every 30 minutes.

## 2. Requirements

### Functional

| ID | Requirement | When |
|---|---|---|
| F1 | Daily schedule with two start times (light start, dark start), minute precision. | v1 |
| F2 | Switching changes **both** Windows modes (apps and system) together. Anything that follows the system theme follows YAW. | v1 |
| F3 | Each theme has a background source: **Don't change**, **Picture**, or **Color**. Picture and Color are either **Single** or **Slideshow**. In a "Don't change" period YAW restores the user's own background (§5.4). | v1 |
| F4 | Slideshow options: change every N minutes (1–1440) and shuffle. Picture backgrounds also have a fit: Fill, Fit, Stretch, Tile, Center, Span. | v1 |
| F5 | Color selection uses a preset palette, a custom color picker in the platform's style (Windows 11 first; §9.3) and a list of recent colors. | v1 |
| F6 | Tray icon: click opens settings; the right-click menu has switch now, next background, pause/resume, open settings, exit. | v1 |
| F7 | Start with Windows, so switching continues after a restart or sign-out. | v1 |
| F8 | Pause (for 1 hour, until the next switch, until resumed) from the tray or the settings window. While paused, nothing changes on its own. | v1 |
| F9 | **Empty space color:** with Fit or Center, the color around the picture. One per theme. | v1 |
| F10 | **Reset all:** the schedule and the backgrounds of all displays go back to the first-run defaults, after a confirmation. Start with Windows and recent colors stay. | v1 |
| F11 | **Copy details:** About copies the version, Windows build, current problems and the settings (paths replaced by placeholders) to the clipboard, for bug reports. | v1 |
| F12 | **Per-display backgrounds:** each display can have its own background settings for each theme. The theme and the schedule stay shared. | After v0.1 (M4) |

### Non-functional

- Windows 11 only (21H2 / build 22000 or later), x64 and ARM64. HDR pictures (`.jxr`) need 24H2.
- YAW keeps no logs and sends no telemetry. Keep secrets and machine-specific information
  out of the public repository (§8).
- Small footprint while it waits in the tray: no webview runs while the settings window is closed.
- The core logic doesn't depend on Windows, so other platforms can be added later.
- No heavy machinery. YAW only needs to keep working across restarts; there's no service
  handoff, watchdog, update system, skins or migration layer beyond config versions.

## 3. Tech stack

| Area | Choice | Reason |
|---|---|---|
| Core logic | Rust crate `yaw-core` | Model, rules and engine with no OS code; unit- and property-tested; reusable on other platforms. |
| Date and time | [jiff](https://crates.io/crates/jiff) | Handles daylight-saving gaps and overlaps and time-zone changes directly. |
| Windows integration | Rust crate `yaw-windows`, [`windows`](https://crates.io/crates/windows) crate | Registry, `IDesktopWallpaper`, WIC image decoding, system events. |
| App shell | Tauri 2 (crate `yaw`) | One small process with a tray icon; a settings window uses the system WebView2, which Windows 11 already includes. Tiny download. |
| UI | SolidJS + TypeScript + Vite | Small and fast inside Tauri. YAW's components use a per-platform style layer with Windows 11 colors, spacing, Mica and controls now and support for other platforms later. |
| UI↔Rust types | [ts-rs](https://crates.io/crates/ts-rs) | TypeScript generated from the Rust contract types (§4.3). |
| Tauri plugins | `single-instance`, `dialog` (tray icon is built in); notifications through the `tauri-winrt-notification` crate, which Tauri's `notification` plugin uses on Windows; start with Windows through YAW's own `HKCU\…\Run` entry (§4.4) | Each is called from Rust only (§4.6). The notification plugin would add some 46 crates for other platforms; the autostart plugin can write a machine-wide entry and doesn't quote the program path. |
| Storage | JSON files in `%LocalAppData%\Yaw\` | Easy to read, diff and edit by hand. |
| Lint and format | rustfmt, clippy (`-D warnings`); [Biome](https://biomejs.dev) for TypeScript | One tool per language. |
| Tests | `cargo test` with property tests for `yaw-core`; Vitest for UI logic; cargo-llvm-cov (coverage floor) and cargo-mutants (milestones) | §4.7 |
| Installer | Tauri's NSIS per-user installer, built by the Tauri CLI (`@tauri-apps/cli`, pinned, build time only) | No admin rights. Tauri's own template plus one hooks file for YAW's clean-up (§4.4). |

Rejected: WinUI 3 (Windows only), Avalonia (C#, heavier, not web), Electron (Chromium
would stay in memory all day in the tray), a localhost web UI (opens a port and breaks the
no-network rule).

## 4. Architecture

### 4.1 Layers and crates

```
ui/                      SolidJS: display only; talks to Rust through the generated contract
  │  commands ▲ events
src-tauri/   crate yaw   app shell: engine thread, timer, tray, window, Tauri commands,
  │                      config file read/write
  ▼
crates/yaw-windows       Windows code: registry theme and Run entry, IDesktopWallpaper, folder scan,
  │                      system events (sleep/wake, unlock, time change, displays), thumbnails
  ▼  implements the interfaces defined in
crates/yaw-core          data model, rules, engine, interfaces (Rust traits)
                         no I/O, no OS calls, no clock, no randomness of its own
```

| Piece | Crate |
|---|---|
| Config and state types, defaults, validation, migration, JSON | `yaw-core` |
| Rules: schedule, manual switch and pause, slideshow and shuffle bag, the user's own background, fit geometry | `yaw-core` |
| **Engine:** decides what to do, calls the interfaces in the right order, tracks state, computes the next wake-up | `yaw-core` |
| UI contract: path-free commands, pure routing and read-only snapshots | `yaw-core::contract` and `Engine::snapshot` |
| **Interfaces:** `SystemTheme`, `Wallpaper`, `DisplayNames`, `PictureFolder`, `Drawing`, `Store`, `Autostart` | `yaw-core` (traits) |
| Fake implementations of every interface, for tests | `yaw-core`, behind a `testing` feature |
| Real Windows implementations, image decoding and drawing (WIC) | `yaw-windows` |
| Risk-test commands (ROADMAP phase 1) | `yaw-windows/examples/` |
| Engine thread, Tauri, tray, file-based `Store` | `yaw` (`src-tauri`) |

- **All behaviour lives in the core,** including the engine's ordering (background before
  theme, snapshot before the first change, apply-once while paused). It is tested first,
  against fakes, on any OS, without touching a real desktop.
- **Interface contracts** live in `interfaces`. `SystemTheme` changes apps and system together and
  notifies running apps. `Wallpaper::current` returns `state::OwnBackground`: connected displays'
  pictures (None means color only), global fit/color and active Windows rotation. Small calls set or
  clear a display's picture (both stop rotation), change global fit/color, or restart a supplied
  Windows slideshow snapshot; Spotlight is detected and saved but can't be restarted (§5.4).
  `Wallpaper`'s provided method `set_picture_everywhere` sets one picture on every connected
  display at once and stops rotation (Span, §5.3); an implementation without it sets the picture
  on each listed display in turn, so wrappers that forward only the per-display calls keep working.
  Pictures Windows cannot show are lasting/unsupported failures; pictures it cannot read are
  lasting/access-denied. Missing pictures and unknown displays are lasting/not-found: the engine
  distinguishes them by querying picture existence. The engine
  owns call order; there is no whole-desktop restore operation. Successful changes are confirmed by
  read-after-write: current reflects them unless the user or Windows changed the desktop again.
  The Windows layer waits a bounded time for that confirmation and otherwise returns a short-lived
  failure; an OS error does not promise rollback. `Autostart` registers or removes the per-user
  entry that starts YAW at sign-in; removing an absent entry succeeds.
  `DisplayNames` returns connected displays' reported monitor names keyed by opaque hashes,
  omitting unnamed displays and exposing no monitor paths or other raw display IDs. Its provided method
  `display_layout` returns a `DisplayPlace` per connected display: the hashed key, the reported name and the
  desktop rectangle in physical pixels; an implementation without it reports Lasting/Unsupported, so the fakes
  that only forward names list no displays.
- **Folder and storage boundaries:** `PictureFolder` scans without extension filtering (the core
  filters), includes descendants only on request, and queries picture existence. Real scans skip
  descendant links/junctions, hidden/system entries and unreadable subfolders, with a depth limit of
  eight descendant levels; an explicitly chosen root may itself be a link or hidden/system.
  `PictureFolder::check` reads the container header and frame-0 size without decoding pixels: success does not
  guarantee complete decoding or wallpaper application. Container recognition is independent of the
  filename suffix; JPEG XR/WMP is conservatively treated as HDR without measuring pixel dynamic range.
  `PictureFolder::webp_decoder` asks whether Windows' WebP decoder works now: it works, is missing, or
  is installed but fails to start; a question Windows can't answer is a failure.
  `StoreFile` names Config or State without exposing locations.
  Missing reads/modification times return None; writes atomically replace all bytes, with crash
  safety supplied by the platform/shell. Setting config aside replaces config.broken.json and removes
  config.json; missing config is lasting/not-found. Store does not parse JSON or skip equal writes.
- **Model fakes** live in `fakes` behind the non-default `testing` feature. Cloned handles share
  synchronous in-memory models, a cross-interface call log with owned arguments and per-operation
  FIFO one-shot failure scripts. Every call is logged before failure/model handling; a scripted
  failure leaves the model unchanged. Helpers are unlogged. The autostart fake keeps its own record
  of calls and its own failure script, outside the shared call log. Store stamps advance
  deterministically from epoch + 1 second using a checked counter. The core's self dev-dependency
  enables this feature for integration tests only; normal workspace dependencies do not enable it.
- **The Windows layer stays thin:** the code that can only be checked on a real desktop is
  a few small functions.
- **Deterministic time:** the core never reads the clock. The shell passes "now" as a local
  date-time with its time zone. Shuffling uses a random generator passed in from outside.
- **Enforced boundaries:**
  - `yaw-core` may use only an allowlist of crates (serde, serde_json, jiff, thiserror, ts-rs).
  - `crates/yaw-core/clippy.toml` bans file, network, thread and clock calls, including filesystem
    queries on paths (existence, metadata, directory/link reads and canonicalization); lexical path
    operations remain pure.
  - `yaw-windows` may not depend on Tauri; only `yaw` does.
  - A script reading `cargo metadata` checks this in CI (§4.7).

### 4.2 Engine and threads

```
 main thread (Tauri)             engine thread                     system-events thread
┌────────────────────┐  msg    ┌───────────────────────────┐  msg  ┌──────────────────────┐
│ tray icon, menu    │───────► │ one inbox                 │ ◄──── │ hidden window        │
│ settings window    │         │ Engine (yaw-core)         │       │ wake from sleep      │
│ Tauri commands     │ ◄────── │ Windows calls (COM)       │       │ lock, unlock, clock  │
└────────────────────┘ status  │ waits until next wake-up  │       │ and time-zone change │
                       + reply └───────────────────────────┘       │ displays changed     │
 thumbnail workers: folder previews and current-picture images     └──────────────────────┘
 for the open window only; they never touch engine state
```

- **One engine thread owns everything:** config, state, problems and the Windows calls. COM
  is initialized there once, in an explicit multithreaded apartment, before the clock, factory,
  engine or event source runs. Startup waits for apartment entry and returns an error if it fails.
  The apartment remains until the source and engine objects have been disposed of on that thread.
  The `yaw_shell` library owns the worker; its factory creates fresh adapters and randomness there,
  so platform objects never cross threads. Everything else only sends it messages, so there are no locks.

  ```
  loop {
      msg = inbox.wait(until next wake-up, at most 60 s)   // timeout = Tick
      outcome = engine.handle(msg, now)                    // calls Theme/Wallpaper/Store
      send outcome.status to the tray and the open window
  }
  ```

- **A Tauri command never changes engine state itself.** The handler parses and enqueues each
  request synchronously in WebView arrival order, then waits off the main thread on its own reply
  channel. Native work runs outside the engine thread. A chosen path is patched into the current
  configuration only after the engine has reconciled hand edits.
- **Crash-safe:** config and state are written the moment they change; nothing is saved on
  exit. Killing the process, a power cut or signing out loses nothing.
- **Safety check:** the engine wakes at least once a minute, even with no messages. Because
  of the rule in §6.2, a check that finds nothing new does nothing. The unbounded inbox carries
  all engine messages and an explicit stop request. A timeout becomes Tick. Waits preserve
  subsecond deadlines and clamp past deadlines to zero and distant deadlines to 60 seconds.
  After initialization and each handled message, the runner reports a full snapshot, then hands
  over the problems to notify (§4.5); the tray shows the snapshot (§9.4) and the bridge sends it
  to the open settings window (§4.3). Stop joins the worker.
- **Messages:** tick, wake, lock, unlock, clock or time-zone change, displays changed, manual
  control, Next background, new settings and native chosen paths all enter the same engine;
  start runs the sign-in check. After each message it returns the earliest future scheduled
  switch or active slideshow deadline (excluded while locked), or the pause's end while paused.
  The safety check bounds this to 60 seconds. Deadlines already reached are ignored; at the
  maximum supported instant the next check is that instant, since no later one exists.

- **System events** come from `yaw-windows` on their own thread. A hidden top-level window
  receives power, clock and display broadcasts; a message-only window would not receive them.
  It registers for this session's lock notifications. Before startup succeeds it reports the
  current lock state; if that state cannot be read, startup returns a short-lived failure. It
  then maps resume from sleep or hibernation to wake, lock to lock, unlock or logon to unlock,
  `WM_TIMECHANGE` to clock changed, and `WM_DISPLAYCHANGE` to displays changed. Other messages
  are ignored. The shell supplies a nonblocking sink for the engine's inbox. Repeats are
  harmless because a check that finds nothing new does nothing. The engine's start is the
  ordinary sign-in check. The minute check recovers delayed wake, display and clock
  observations, except that detecting a time-zone change also depends on jiff's system-zone
  cache. The shell clears that cache on a received clock-change message before reading the
  time; if the message is missed, the new zone is seen after the cache expires and a later
  check runs. Lock state comes only from the event source: the shell retries failed startup
  and restarts an ended worker, whose initial report resynchronizes it. While the source is
  unavailable the engine retains its prior lock state (initially unlocked). The worker handles
  `WM_TIMECHANGE` as Windows' time-zone signal; real time-zone broadcasts remain part of
  manual acceptance.

  The shell starts the source only after the first engine report. Before every wait, including
  after inbox traffic, it checks the held source's health and drops an ended source on the engine
  thread. Failed or ended sources retry at most once per 60 seconds since the last actual start
  attempt; inbox traffic never postpones that deadline. An absent source bounds the idle wait by
  its retry deadline too. Clock rollback permits one new attempt at the new time. Checked timestamp
  arithmetic leaves no forward retry deadline when it cannot be represented. Healthy sources stay
  held; even an immediately ended source waits for the cadence before another attempt. Source
  callbacks only enqueue, including their initial lock report, and never reenter the engine.

### 4.3 UI↔Rust contract

```
 UI (SolidJS)                      Rust
 send(Command)  ──── invoke ────►  one Tauri command ──► engine inbox
                ◄─── Snapshot ───  (reply)
 onSnapshot()   ◄─── event ──────  after anything changes
 onThumbnails() ◄─── event ──────  folder previews, when the workers finish
 onPreview()    ◄─── event ──────  current-picture images, when the workers finish
 tray menu      ──── same Command enum, sent straight to the engine
```

The contract lives in `yaw_core::contract`. Commands use a camelCase `type` tag
and camelCase fields. Nested unions use a `kind` tag; a target is `{"kind":"shared"}` (the column's
settings) or `{"kind":"display","key":"<display key>"}` (a display's own settings of the theme). The command
enum contains no paths.

| Command type | Fields and behavior |
|---|---|
| `getSnapshot` | Read the current snapshot. |
| `setSchedule` | `lightStart`, `darkStart` as strict HH:MM. Equal starts, or Dark starting before Light (§6.1), return the unchanged snapshot. |
| `setBackground` | `target`, `theme`, `settings`: all background fields except paths; keep existing paths. |
| `choosePicture`, `chooseFolder` | `target`, `theme`; Rust opens a native dialog. |
| `switchNow` | `theme`; manual override. |
| `backToSchedule`, `nextBackground` | Return to the schedule or step the slideshow. |
| `pause`, `resume` | Pause has `kind`: `oneHour`, `nextSwitch`, `untilResumed`. |
| `setStartWithWindows` | `on`: boolean. |
| `resetAll` | Reset schedule and backgrounds; retain startup, recent colors and runtime rules/positions. |
| `copyDetails`, `openBackgroundSettings` | Shell requests for clipboard details or Windows Settings. |
| `addRecentColor` | `color`: puts it first in the recent colors, drops an earlier copy and keeps at most 8. |
| `customizeDisplay`, `useSharedSettings`, `undoUseSharedSettings` | `key`, `theme`; engine messages of the same names (§6.7). |
| `setSpread` | `theme`, `slideshow` (`picture` or `color`), `spread` (`same` or `different`): sets only that spread. |
| `identifyDisplays` | Rust shows each connected listed display's number on its screen (§9.1). |

A display target changes only that display's own settings of the theme, with the shared case's field rules;
without own settings for the theme, `setBackground` and the Browse commands return the unchanged snapshot.
Browse with a display target becomes the shell request `ChooseDisplayPicture` / `ChooseDisplayFolder`; its
dialog (`native::display_dialog`) names the display ("Choose a picture for Light on display 2") and starts in the
own picture's or folder's place, and `display_chosen` puts the chosen path into that own setting only (engine
message `DisplayChosen`). `identifyDisplays` is the shell request `IdentifyDisplays`.

`request(command, config)` purely routes to an engine message or a shell request.
`chosen(config, theme, chosen)` accepts a Rust-only native dialog path and changes only that
picture path or folder; it does not change source or mode. Cancel sends nothing. Path-free
settings ignore unknown keys, including injected path/folder keys; all declared fields are
required. Times, colors and intervals (1..1440) are validated on command deserialization.

Every reply and update carries a full `Snapshot`:

| Field | Contents |
|---|---|
| `version`, `time` | App version and local HH:MM at the supplied instant; the UI needs no clock. |
| `config` | Complete settings with display-only paths, without the config file version. |
| `status` | Effective `theme`, evaluated `manual`/`paused` flags, ready-made `text` and `tray`. |
| `light`, `dark` | `current` preview and nullable `pictures` count for each theme. |
| `displays` | The listed displays in number order (§6.7), empty until the first layout read succeeds: `key`, `number`, `name` (reported while connected, else the stored one, else null), `connected`, `size` (while connected) and per theme `current` and `pictures`. A display's own setting shows its own current by the rules below and its own picture count; a display that follows the column shows the column's current, or, in a Different group of two or more connected followers, its own valid card. |
| `problems` | Ordered kind/text/place/action views from the existing problem methods. |
| `revision` | Strictly increasing shell hand-out identity, independently allocated for every report and reply; direct engine snapshots use 0. |
| `capabilities` | `hdr`: whether Windows shows HDR (`.jxr`) pictures, true from build 26100 (Windows 11 24H2). `webp`: Windows' WebP decoder, `works`, `missing` or `failsToStart`; the engine keeps it current. |

Current is a `kind` union: `own`, `picture` (path/fit/fill), `color` (value), or
`nothing`. It describes the selected preview, not confirmation of desktop application.
Single backgrounds use config. Saved slideshow pictures must be lexically under the configured
folder (direct children unless subfolders are enabled); saved colors must remain in the list.
A stale selection becomes Nothing without altering saved state or querying the filesystem.

Picture counts come only from existing successful engine scans, after deduplication and extension, HDR
and WebP filtering, before application skip filtering. They contain total `pictures` and `hdr` as u32,
saturating at the numeric limit. Empty scans report zero; failed scans and unscanned selections report
null. Source, mode, path, folder or subfolder changes invalidate the count, including inactive and
paused themes. Fit, fill, interval and shuffle alone preserve it. Other background views show null.
Counts are in memory only. Snapshot reads perform no interface calls, mutations or notification drains.

Status evaluates the current rules at the supplied time. A pause keeps the last applied theme,
falling back to the evaluated theme if none exists. Pause wording takes priority over manual wording,
while the manual flag still reports an active rule. T and O below are Light/Dark; event HH:MM uses
the supplied zone. D is positive elapsed time rounded up to a minute, written as `m min` or
`h h m min` (including zero remainder minutes).

| Situation | Window text | Tray |
|---|---|---|
| Scheduled | `{T} now. {O} starts at {HH:MM}, in {D}.` | `{T} until {HH:MM}` |
| Manual | `{T} now, switched manually. {O} returns at {HH:MM}, in {D}.` | `{T} until {HH:MM} (manual)` |
| Paused | `Paused {P}. {T} and the current background stay as they are.` | `{T}, paused {P}` |
| Scheduled, no later change | `{T} now.` | `{T}` |
| Manual, no later change | `{T} now, switched manually.` | `{T} (manual)` |

P is `until you resume`, `until the next switch at {HH:MM}` (or `until the next switch`
when no end exists), or `until {HH:MM}` for a timed pause. Scheduled events use the next actual
schedule switch. Manual return is the first actual change away from the override: its expiry if the
schedule then differs, otherwise the next switch after expiry. Thus switching to Dark during the
Light period can promise Light at 08:00 next day rather than at the 17:00 expiry.

Problem places are schedule, background (theme and nullable opaque display key), startWithWindows,
or window. All 21 problem kinds are payload-free; text and location reuse the core's problem methods.
Only Spotlight offers an action: `openBackgroundSettings`, label `Open Settings`. Nullable fields
are present as null. Runtime timestamps, shuffle bags and Rust-only requests never enter the wire model.

- **The UI only displays state.** It never calculates status, expiry or "until when".
- **No file paths come from the UI.** Paths can only come from dialogs opened by Rust.
- **The tray is another client** of the same commands. No wire versioning is needed: UI and Rust ship together.
- **Generated types:** ts-rs 12.0.1 derives the contract and transitive wire types. The
  `contract_types` integration test recreates `ui/src/contract/generated/` from Command, Snapshot,
  Thumbnails and PreviewImage. Custom primitives are string aliases (TimeOfDay, Color) and number
  (Interval); generated TS stays in strict typechecking. No production writer or build script is used.
- **Fixtures:** `contract_fixtures` builds real engines on fakes and writes
  `ui/src/contract/fixtures/{normal,paused,manual-switch,missing-folder,broken-config}.json`, and
  `contract_problem_fixtures` writes `problems.json` the same way, with a problem at every place.
  UTC, a fixed date and synthetic forward-slash paths make the output deterministic on every OS.
  `contract_thumbnail_fixtures` also writes `fixtures/thumbnails/normal.json` with synthetic PNG data.
  `contract_preview_fixtures` writes `fixtures/previews/normal.json`: the current picture's preview image.
  `contract_display_fixtures` writes the `displays-*` fixtures (two, three, a disconnected and a single own
  display, two after "Use the settings above again", two that both have their own Light, a shared Span on
  both displays, and a shared Span with one display customized) with their thumbnails and preview images.
  Generated types and fixtures are committed; core tests regenerate them and clean-tree rejects drift.
  Biome excludes these generated folders only.
- **Browser mode:** `ui/browser.html` runs the settings window in a normal browser with a fake backend instead
  of Rust; `?fixture=<name>` picks one of the fixtures above (default `normal`). The fake answers every command
  with its current snapshot, unchanged, and records the command; it doesn't imitate the engine, because the UI
  never works out state. Only `vite build --mode browser` builds it (into `ui/dist-browser/`); the app's build
  contains neither the fake nor the fixtures.
- **Editing feel:** while dragging a handle or typing a number, the UI keeps a local draft
  and sends the command on release, or 300 ms after typing stops.
- **Capabilities:** `yaw_windows::capability` reads the Windows build through `RtlGetVersion`;
  `GetVersionEx` depends on the calling application's compatibility manifest. HDR (`.jxr`) wallpaper
  is supported from build 26100 (Windows 11 24H2). This reports Windows support, not a display's HDR
  state. It also asks WIC for a WebP decoder: it works, is missing, or is installed but fails to start
  (WINCODEC_ERR_COMPONENTINITIALIZEFAILURE); YAW installs nothing. All six fits are supported on every
  supported Windows build:
  [the Windows fit modes](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/ne-shobjidl_core-desktop_wallpaper_position)
  require Windows 8 or later, so fits are not a field in the report.
- **Bridge:** the only Tauri command is async `send`. Its handler parses with the same Tauri
  argument and ACL machinery and enqueues before returning; malformed inputs retain Tauri's
  rejection. Every ask owns its reply channel, so a slow native request cannot block later commands
  or consume their replies. A stopped engine replies `unavailable`. After every report Rust sends
  the snapshot as the `snapshot` event to the open window, and nothing while it is closed.
- **Snapshot ordering:** the runner owns one counter across recovery. Every report and successful
  reply consumes a different strictly increasing revision, including identical payloads and timed
  reads. Reports precede replies for an engine command. Values remain exact JavaScript integers
  through 2^53-1. When the next value would exceed that limit, YAW disposes of the engine safely,
  reports Stopped once and hands out no more snapshots; reaching it is practically impossible.
  The backend compares revisions across events and replies, drops older events and resolves older
  replies with the newest known snapshot. Equal reports reach each registration once. Sends wait
  for all prior event registrations to settle, preserve invocation order and never wait for earlier
  command replies; a later registration cannot delay an earlier send.
- **Native requests:** picture/folder dialogs use the core's titles, extension filter and lexical
  start folder, owned by the settings HWND. One per-app guard permits one dialog at a time; a second
  request gets its own unchanged answer. Selection queues a Rust-only chosen-path message; cancel
  or failure queues no change. Every completed dialog then reads a fresh snapshot. Dialogs and
  Windows Settings use their own joined STA thread; clipboard work runs on the blocking request
  task. The engine and system events keep running throughout. No path-bearing wire command exists.
- **Thumbnails:** `Thumbnails` carries theme, folder, includeSubfolders and ordered picture entries
  (path, hdr, nullable PNG data URL). Demand comes only from engine reports, including reports
  while the window is closed. A successful outer getSnapshot refreshes the currently captured
  window lifetime against that demand, never against a delayed reply. A late refresh from a closed
  window is ignored. Closing invalidates the lifetime and all publication rights; Stopped also
  clears demand. Checked lifetime/ticket exhaustion permanently disables new preview work.
  There is at most one worker per theme and kind (folder or current picture), each with one
  replaceable pending job. Each scan/decode reserves one current call under the state lock; only
  that call may finish after invalidation. Stale jobs make no further calls and publish nothing.
  Final validation and emission share the invalidation lock. Failed spawns retry on the next
  follow/refresh. A panic in a job is caught in its worker: the job publishes nothing and is not
  retried, its payload is forgotten (§4.5), and the worker goes on with its slot's next job.
  Scans reuse the engine's extension, HDR, WebP, deduplication and natural
  ordering rules, capped at six images of 128 pixels. Scan failure yields an empty list; decode
  failure yields a null image. The same workers make the `preview`
  event: `PreviewImage` carries theme, the current picture's display path and a nullable PNG data
  URL, for each theme whose snapshot shows a picture of a listed format (single pictures included,
  at any slideshow position), decoded into a 416-pixel box. Its demand is theme and path only, so a
  slideshow step decodes one picture and never rescans the folder. Each theme has a folder worker
  and a current-picture worker; neither waits for the other. No disk cache or retained payload exists.
  Each theme's demand is a list: the column's folder (or current picture), then each listed display's own
  picture slideshow folder (or current picture) in list order, without repeats (`thumbnails::wanted_lists`,
  `current_picture_lists`). A job works through its list with the same guarantees per item (the ticket is
  checked before every scan and decode, one event per item); a newer demand cancels the rest of a running list.
  Tauri tracing stays off: event script work is posted rather than waiting for the main thread.
  A payload may precede its snapshot reply. The UI keeps, per theme and kind, the payloads the shown snapshot
  asks for (by folder and subfolder choice, or by picture path), drops one as soon as a shown snapshot no longer
  asks for it, and keeps the newest `EARLY_KEPT` = 8 payloads no snapshot has asked for yet, so an early payload
  waits for its snapshot and the memory stays bounded.

### 4.4 Storage

```
%LocalAppData%\Yaw\
├─ yaw.exe              the installed program (the installer's default folder)
├─ uninstall.exe        the installed program's uninstaller
├─ THIRD-PARTY-NOTICES.txt   licenses, attributions and source instructions
├─ ThirdParty\          option-ext source and license, Rust library notices
├─ config.json          settings (§7)
├─ state.json           runtime state (§7)
├─ config.broken.json   only if a config file couldn't be read
├─ icon.png             YAW's icon for its notifications (§9.4)
├─ Rendered\            M4 only: two drawn pictures per display, used in turn (§5.3)
└─ WebView2\            the settings window's browser engine folder
```

- **One folder.** Outside it, YAW writes only two per-user entries. To start with Windows, it stores the
  quoted path of `yaw.exe` in the value `YAW` in `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
  For notifications, it registers `HKCU\Software\Classes\AppUserModelId\io.github.tsaygree.yaw-desktop`
  with `DisplayName` "YAW" and `IconUri` pointing to `icon.png` (§9.4). YAW writes this key at every
  start except when run from Cargo's `target\debug` or `target\release` folder, where it uses
  PowerShell's identity. The installer keeps two per-user keys of its own, neither
  holding settings: the Settings > Apps entry `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\YAW`,
  and `HKCU\Software\YAW\YAW`, whose default value is the install folder and whose `Installer Language` is
  the language chosen; the next install reads it to offer the same folder and language.
- **Installed program.** The installer's default folder is `%LocalAppData%\YAW`, the same folder (Windows
  ignores case); the user can choose another one. The notices and source follow the program to
  the chosen folder. The installer replaces them on upgrade. Its uninstaller deletes the listed
  resources even when keeping settings and removes the empty `ThirdParty` directory nonrecursively.
- **Uninstall.** In update mode, YAW's uninstall hook skips cleanup. Otherwise it removes the `Run`
  value and the notification identity key of the build being uninstalled, even if settings are kept. It
  removes the folder only when "Delete the application data" is ticked on its confirm page, because an
  upgrade through Tauri's "Uninstall before installing" runs the old uninstaller too, and the settings must
  survive it. A command-line uninstall (`/S`, `/P`) shows no page and keeps the folder, unless it is given
  `/DELETEAPPDATA`, which Tauri's uninstaller takes as the box ticked (on the page, the box starts ticked); an
  upgrade never passes it. An upgrade through that choice removes the `Run` value and the identity key too:
  YAW writes both again at its next start, and the installer's finish page starts YAW by default. Ticking the
  box during an upgrade deletes the settings.
  Of the installer's own keys, Tauri's uninstaller removes the Settings > Apps entry every time, and
  `HKCU\Software\YAW\YAW` only when the box is ticked and not in update mode: an uninstall that keeps the
  settings keeps this key too, so the next install, like an upgrade, offers the folder chosen before. YAW's
  hook leaves the key to the installer.
- **Switching from a pre-release build.** Quit the old build before starting one with a different
  identifier. Single-instance handover uses the identifier, and both builds share the settings folder.
  Replacing the old build in place can leave its separate notification key behind. If the old build
  included the cleanup hook, uninstalling it normally before switching can remove that key. The new
  build neither migrates nor deletes another identifier's key.
- **Start with Windows:** once both files are read, the engine sets the entry whenever `startWithWindows`
  differs from what it last set successfully in this run. So every start registers YAW again (a moved
  `yaw.exe` is found) or removes the entry, and the toggle or a hand edit takes effect with the next message.
  A failure shows at the toggle (§4.5) and is retried with the next message. YAW writes only this per-user
  value: never `HKLM`, and never Windows' own startup switch for the entry (Task Manager, Settings > Apps >
  Startup), which stays the user's.
- **WebView2:** Tauri's `data_directory` points it to `%LocalAppData%\Yaw\WebView2` (instead
  of a second folder named after the app id), and the webview runs in InPrivate mode
  (`incognito`), so browsing data stays in memory. WebView2 still creates a few files of its
  own there.
- **Writing:** only the engine thread writes, except `icon.png`: the main thread writes it at start,
  before the engine thread starts, when it is missing or differs from the icon built into `yaw.exe`
  (§9.4). The store creates the folder on write, truncates
  `config.json.tmp` or `state.json.tmp`, writes all bytes, calls `sync_all`, closes the handle,
  then renames over the destination without deleting it first. A failed operation closes the
  temporary handle and best-effort removes the temporary file, preserving the original error.
  Stale temporary files are overwritten and never loaded. Setting config aside renames it over
  `config.broken.json`; a missing source leaves an existing broken file alone. Missing reads and
  modification times return no value; modification times come directly from filesystem metadata.
  Only permission-denied at the final rename is additionally treated as short-lived/not-ready:
  Windows uses it both for read-only destinations and files held without delete sharing. Other
  operations use the ordinary Windows failure mapper. The core retains pending values and retries.
  The core suppresses equal writes; the store always replaces all supplied bytes.
- **Times** are stored as absolute moments (UTC). "Until the next switch" is stored as a rule
  and recalculated, so schedule edits and time-zone changes move it correctly.

| Situation | What YAW does |
|---|---|
| `config.json` missing | First run: defaults (§7), written to disk |
| `config.json` can't be parsed, or comes from a newer YAW | Renames it to `config.broken.json`, starts with defaults, shows an error saying where the old file is |
| One value out of range | Uses the default for that value only; the error is shown next to that setting |
| `state.json` missing or unreadable | Resets runtime state and shows a one-time notice, except on a first run; settings are untouched |
| A file can't be read or saved | Shows a storage notice (§4.5), retains pending work and retries |

- **Versions:** both files have `"version"`. Migrations are pure functions in `yaw-core`. The
  repo keeps a sample file for every released version; CI checks each one still loads and
  migrates.
- **Starting and retrying:** config is read before state. Until both have been read, YAW
  drops commands and makes no desktop changes or file writes; a later successful first read is still
  initialization. First-run defaults are written without a missing-state notice. A broken or
  newer config must be set aside before defaults replace it. If that fails, the original stays
  untouched and the move is retried at most once per check; replacement or deletion cancels it.
  Failed writes retain the in-memory values and retry. The snapshot and unfinished marks must
  be written before wallpaper changes, so a failed write leaves the backgrounds alone.
  File access failures and serialization errors show **FilesNotAccessible**:
  "YAW can't read or save its files in %LocalAppData%\Yaw. It keeps trying."
  Serialization errors count as lasting failures and retain pending values; a failed prepared
  state serialization blocks wallpaper changes too. Storage outcomes are collected once per
  message, including initialization failures, with lasting failures taking precedence. A later
  successful retry in the same message does not erase an error. The notice clears on a clean
  message after both files have been read, no set-aside is pending, and both current models
  match what was loaded or saved. Invalid JSON that was successfully read is a loader outcome,
  not a file-access failure.
- **Hand edits:** YAW checks `config.json`'s modification time at every message and wake-up
  (at least once a minute). If it changed, YAW reloads, validates and applies it. No restart
  needed. YAW remembers the stamp after its own write or set-aside. If the stamp read after a
  successful write failed, the next read acknowledges matching bytes of that outstanding write
  once; other bytes load normally. An external edit matching an older write is still loaded.
  Valid loads become the persistence baseline without rewriting their formatting or fallback
  values. Successful writes clear value problems; the set-aside notice stays until the next load.
- **State consistency:** on initialization, unfinished marks without a snapshot are dropped;
  retained unfinished displays have no last-applied background. Missing-picture fallback entries
  are retained only for displays last applied as Own. Corrections are saved without a reset notice.

### 4.5 Errors

YAW writes no logs. A problem is state, not a log line.

| Problem | Shown at | YAW's behaviour |
|---|---|---|
| Folder missing, empty or unreadable | That Folder field; a collapsed display row shows ⚠ | Keeps the current background, checks again at the next step |
| Picture can't be applied, including Windows refusing it after a successful header check | Slideshow: "2 pictures skipped" on the folder line. Single: at the field | Skips it, or keeps the current background |
| `.jxr` on Windows before 24H2 | "3 HDR pictures need Windows 11 24H2" | Skips them |
| `.webp` while Windows' WebP decoder is missing or fails to start | "2 WebP pictures need Windows' WebP decoder. Install WebP Image Extensions from the Microsoft Store." at the folder line or the picture's field | Leaves them out and installs nothing; asks Windows again while WebP pictures are involved and shows them once the decoder works |
| Theme switch failed | Schedule status line | Retries at the next check |
| Wallpaper call failed (e.g. Explorer not ready after sign-in) | Only if it keeps failing | Retries quietly; reported after 3 failures in a row |
| Start with Windows couldn't be set or removed | Next to the toggle | Tries again with the next message |
| Windows Spotlight was on in the user's own background | That theme's background setting: "Windows spotlight was on. Turn it back on in Settings." with **Open Settings** | Shows the saved color; clears when the "Don't change" period ends (§5.4) |
| A saved picture of the user's own background is missing | That theme's background setting | Shows the saved color instead (§5.4); clears when the picture is back or the "Don't change" period ends |
| Broken config, reset state | Notice at the top of the window | §4.4 |
| Internal error | Notice at the top of the window | Rebuilt engine |
| Files can't be read or saved | Notice at the top of the window | Retains pending work and retries; temporary failures show after three failing messages, lasting failures at once |

- **Problems are state:** the engine keeps the current set, each tied to a setting (schedule,
  theme, display and theme, Start with Windows) or shown as a notice at the top of the window.
  Each problem comes from one check, such as switching the theme or reading a theme's picture
  folder, and a check has at most one problem at a time. A check that succeeds clears its own
  problem and no other. The set lives in memory only and travels in the snapshot.
- **Text** is written once, in the core (English), and shown by both the tray and the window.
  §6.6 lists every problem with its text.
- **Notifications:** one Windows notification when a problem first appears, none while it
  lasts, none while the settings window is open. Clicking it opens settings. The tray icon
  gets a warning dot; the tooltip says e.g. "Dark until 08:00 · 1 problem". A problem whose
  text changes while it lasts ("2 pictures skipped" becoming "3 pictures skipped") doesn't
  notify again; one that clears and comes back later does. One that appears while the window
  is open is shown there and never notified. A lasting condition notifies once however often
  it is checked; each check publishes only its final outcome within one message.
  The runner takes them after every snapshot it reports, the start and each rebuild included,
  with the window's state at that moment; problems still present after a rebuild notify again.
  A notification is titled YAW, carries the problem's text and opens settings when clicked (§9.4).
- **Short-lived vs lasting failures:** the platform labels each failure with `interfaces::Failure`:
  `FailureKind::{ShortLived, Lasting}` and
  `FailureCause::{NotFound, AccessDenied, Unsupported, NotReady, Other}`. Labels contain no text, paths
  or OS error codes. Short-lived means retry may help; lasting means external conditions must change.
  The core chooses retry/reporting. Retry-worthy ones (Explorer not ready, a busy call) are reported
  only after 3 in a row from the same check; lasting ones (access denied, file missing) at once.
  A success starts the count again. What YAW finds itself, such as an empty folder or skipped
  pictures, is shown at once, like a lasting failure.
- **`config.json` problems** are worked out again at every load: a value that was fixed loses
  its problem, and one that is still wrong keeps it without a new notification. The notice about
  a set-aside file stays until `config.json` next loads without being set aside.
- **Bugs:**
  - Workspace lints ban `unwrap`, `expect`, `panic!`, `todo!` and `unimplemented!` outside tests.
  - If a panic still happens on the engine thread, YAW drops that message, rebuilds the
    engine from `config.json` and `state.json`, and shows "YAW hit an internal error and
    recovered." The rebuilt engine records InternalErrorRecovered once, in memory only.
    The unwind boundary includes the factory, engine initialization, message handling, recovery,
    lock restoration, snapshot construction and report callback. Each rebuild uses fresh factory
    products and reloads both models from disk; the failed input is never replayed. Panic payloads
    are forgotten so their destructors cannot panic during recovery. Lock reports are remembered
    before handling: a rebuild performs the ordinary restart check, which may step an already-due
    slideshow once, then restores Locked before reporting. Later ticks retain the lock.
  - A panic counts for less than 10 minutes; the third that counts stops changes. Future
    instants still count if the clock moved backward. The tray says "YAW
    stopped because of an internal error" and offers **Restart YAW**.
    Rebuild panics count too, including repeated failures during the first initialization. On Stop
    the runner marks itself stopped, disposes of the engine and reports Stopped once; a panic in
    that final reporter is contained. Later inputs do nothing. Restart YAW starts YAW
    again as a new process (§9.4).
  - This needs unwinding panics: CI checks that the release profile never sets
    `panic = "abort"`.
- **Copy details (F11):** About copies the version, Windows build, current problems and the
  settings with paths replaced by placeholders, to the clipboard, only when clicked. Nothing
  is written or sent. The pure formatter redacts every set picture and folder in both shared
  themes and every per-display theme,
  including inactive selections; nulls and all other settings remain. Dialog, clipboard and
  Settings action failures are silent and leave settings unchanged.

### 4.6 Security

| Untrusted input | Risk | Defence |
|---|---|---|
| Webview | A bug or injected script uses the bridge to Rust | Exactly one command and three events; strict CSP; no navigation |
| Picture files | A malicious image exploits a decoder | YAW never decodes images itself; Windows' WIC does, patched by Windows Update. No SVG. Only the listed types. Before YAW uses a picture, WIC reads its header to find its format from the content, not the extension; that doesn't prove the whole picture decodes, so applying it can still fail. Thumbnails and preview images are made only from the listed formats. They follow the picture's EXIF orientation as WIC reports it, as the desktop does (§11). WebP needs a working WebP decoder in Windows: while it is missing or fails to start, YAW leaves WebP pictures out and says how to get it (§6.6); YAW never installs it. |
| Folders | Link loops, huge trees | The scan skips links and junctions, hidden and system files and folders (such as the Recycle Bin) and subfolders it can't read, and goes at most 8 subfolders deep. The folder the user chose is read even if it is a link, hidden or system. The number of files isn't capped. |
| `config.json` | Bad values from hand edits | The same validation as commands, with property tests |
| Dependencies | A compromised crate or npm package | Few dependencies, lockfiles, automated checks |

- **Webview lockdown:**
  - The app manifest in `build.rs` lists only the `send` command; Tauri generates its
    permissions into `src-tauri/permissions/autogenerated/` (committed). One capability, for the
    window labelled `settings` only, grants `send` plus listening (and unlistening) for
    `snapshot`, `thumbnails` and `preview`. Tauri's `core:default` set, plugins, window commands, emitting
    from the webview and the global Tauri object are not available to the webview. A mock-runtime
    test checks this against the real configuration.
  - **CSP:** only YAW's own files and the Tauri bridge; images only from the app or from
    Rust-made thumbnails and preview images (`data:`); nothing remote. The exact string is fixed
    in the skeleton.
  - The settings window exists only while it is open: Rust creates it on open (one at a time;
    opening it again focuses it), closing destroys it and its WebView2 processes end with it, and
    YAW stays in the tray. Measurements with cached runtime files put the median open-to-content
    time at about 0.33 s on an idle system (about 0.25 s starting WebView2), with sampled opens
    under full processor load taking about 0.7 to 1 s; keeping WebView2 running would save about
    0.3 s per reopen for about 70 MB of private working set while closed, so the current
    lifecycle stays (decision log, 2026-11-24).
    A second start (single instance, below) focuses the open window at once,
    or has the main thread open it after the hand-over message is answered, since WebView2 shouldn't
    start inside a message sent from another process. Its options are set in one place in Rust:
    WebView2's folder (§4.4) and InPrivate mode, browser arguments that turn off WebView2's own
    connections (below) and its graphics driver (it draws with Windows' software renderer, so the
    first frame doesn't wait for a new GPU process to load the driver), a navigation handler that
    refuses any URL except YAW's own origin (`http://tauri.localhost`; the Vite dev server
    `http://localhost:1420` in debug builds), new windows denied, native file drop off (also
    needed for HTML drag and drop on Windows; dropped files are ignored), a minimum size of
    500 x 400 (§9.1), and a background in the window color of the Windows app theme
    (`AppsUseLightTheme`, which the page's color scheme follows), set again when the theme
    changes, so no white or dark frame shows before the page paints. From build 22621, once Windows
    accepts Mica, the window and WebView2 backgrounds are transparent over Mica instead (§9.6).
  - DevTools exist only in debug builds.
  - `scripts/check-webview.mjs` verifies the CSP and configuration, the app manifest, the generated
    permissions, the one capability, the Rust command handler, that the app registers it, the
    emitted event names, and the UI's Tauri calls. Each allowed event must have a production Rust
    sender and UI listener; comments, quoted examples, tests and browser sources supply no coverage.
- **No network, enforced:** cargo-deny bans HTTP and network client crates; there is no
  updater or HTTP plugin; the CSP blocks connections. WebView2 also connects to Microsoft on
  its own, so the settings window starts it with browser arguments that turn this off: Edge's
  experimentation service (`--disable-background-networking`), component updates
  (`--disable-component-update`), proxy auto-detection (`--no-proxy-server`), the OneAuth
  sign-in library its browser process loads (`msOneAuthWAM` and `msForceOneAuthWAM` in
  `--disable-features`, after wry's three defaults, which the arguments replace) and every host
  name lookup except `localhost` (`--host-resolver-rules`). These are WebView2's own names, which
  an update may change: a test opens the window twice in one new WebView2 folder and fails on any
  TCP connection or lasting UDP socket in the first ten seconds of each start, and a milestone
  acceptance check confirms over several minutes that YAW and its WebView2 processes open no
  connections. Two things remain: when it loads YAW's page, WebView2 checks whether IPv6 is
  reachable with a UDP socket that sends nothing and closes within a millisecond; and its crash
  reports follow Windows' diagnostic data settings (README "Windows limits"). (The WebView2
  runtime itself is updated by Microsoft's Edge updater, outside YAW.)
- **Process and install:** per-user install through Tauri's NSIS installer: no admin rights (no UAC
  prompt), no download (WebView2 comes with Windows 11), no updater, no service, no scheduled task.
  The app manifest is `asInvoker`. Single instance is per user session: a second start hands
  over to the running YAW and exits before it starts a tray icon or an engine; the running YAW
  opens or focuses its settings window. The app and installer have no Windows publisher
  signature. Windows may warn or block execution even after successful download checks (§13).
- **Supply chain:** committed lockfiles used as is (`--locked`, `npm ci`); cargo-deny
  (advisories, licenses, bans, crates.io only); npm audit; a short npm list (solid-js,
  @tauri-apps/api, vite, vite-plugin-solid, typescript, vitest, Biome, and the Tauri CLI
  `@tauri-apps/cli`, build only: it packages the installer), and a new dependency
  needs a stated reason in its PR. GitHub Actions are pinned to exact commits. All workflows
  forbid the `secrets` context. CI, previews and release builds are read-only. Release uses
  no caches. Only two jobs in the reviewed release workflow may request write permissions,
  each on a fresh hosted runner without checkout or repository scripts. The provenance job
  has `contents: read`, `id-token: write` for OIDC and `attestations: write`. The draft job
  has only `contents: write`. These grants apply to the entire job. Only its final step
  maps the built-in `github.token` to `GH_TOKEN` for the GitHub CLI.
  The repository-format workflow checker accepts only a restricted block-YAML subset and flags
  unsupported structural syntax. It checks decoded scalar values, rejects every secrets-context
  reference (including whole-context expressions and implicit `if` expressions), and distinguishes
  expression code from quoted string literals. It requires the complete reviewed `release.yml`
  by SHA-256 and allows the three plain write grants only at their exact job and scope
  paths in that file. Actionlint checks GitHub syntax. A change to the checker itself
  needs review too. These checks cannot sandbox commands or make an untrusted revision safe.
  Gitleaks and a privacy script check repository content; Dependabot runs monthly, grouped.
  It skips solid-js major versions until vite-plugin-solid supports Solid 2: the plugin accepts only
  Solid 1, so a Solid 2 update would keep the whole grouped npm update from installing. Minor and patch
  updates of solid-js still come, and the rule holds back no security update.

### 4.7 Tests and guardrails

| Tier | What it covers | When | Time |
|---|---|---|---|
| Core unit + property | Rules, the engine with fake Windows, migrations, validation | Every development cycle, CI (Linux) | seconds |
| UI unit (Vitest) | Color math, timeline math, input drafts, state from snapshots | UI tasks, CI | seconds |
| Windows layer | Registry code against a scratch key (`HKCU\Software\YawTest\…`), never the real theme key; folder scan on temp folders; WIC decoding of generated images | Release gate, CI (Windows) | ~1 min |
| Desktop tests (opt-in) | Real theme switch and real wallpaper per display; they save and restore the desktop | Only on request, with the maintainer at the PC: milestones and Windows-layer tasks | minutes |
| Visual check | Headless Edge screenshots of the UI's browser mode for each fixture state, in light and dark, compared with the mockup by the Tester agent (no pixel diff) | UI tasks | minutes |
| Manual acceptance | Taskbar and Explorer refresh, flicker, notifications, HDR, zero network connections | Each milestone | ~15 min |

Desktop tests are the tests in `crates/yaw-windows/tests/desktop_<area>.rs`; each is marked
`#[ignore]`, so `cargo test` and `scripts/check.mjs` skip them. Only on request, with the
maintainer at the PC, run one file at a time:
`cargo test -p yaw-windows --test desktop_<area> -- --ignored --test-threads=1`.

The visual check runs `node scripts/screenshots.mjs --out <folder outside the repository>`. It builds browser
mode, serves it on 127.0.0.1 with the app's CSP, checks in headless Edge that each fixture shows its status and
problem texts, each problem inside its place (the notice at the top, the schedule, a theme's column, Start with
Windows), and saves `<fixture>-light.png` and `<fixture>-dark.png` at the mockup's window size, 1080 × 800.
A run without `--fixture` also checks that the controls page (§9.6), the colors pages (§9.3), the theme page
(§9.2) and the window pages of §9.1 (the Reset dialog, About, and the bar after a reset) render, and saves them as
`controls-light.png`, `controls-dark.png`, `colors-*.png`, `color-picker-*.png`, `theme-light.png`,
`theme-dark.png`, `reset-*.png`, `about-*.png` and `reset-done-*.png`.
These local test captures stay outside the repository (§8). Documentation may include reviewed
PNG screenshots made with synthetic data. Review the visible content as well as the metadata.

| Rule | Check | Where |
|---|---|---|
| Core does no I/O and no OS calls | Dependency allowlist + `clippy.toml` ban list | Every cycle, CI |
| Only `yaw` uses Tauri | Architecture script (`cargo metadata`) | CI |
| No `unwrap`/`expect`/`panic!` | Workspace lints, clippy `-D warnings` | Every cycle, CI |
| Release never uses `panic = "abort"` | Architecture script | CI |
| Webview has exactly one command and three events, and the exact CSP | Webview script reading `tauri.conf.json`, the capability files, the app manifest in `build.rs` and the permissions generated from it, the Rust command handler and emitted event names, and the UI's Tauri calls; a mock-runtime test of the permissions | CI |
| Contract types and fixtures up to date | Core integration tests regenerate TypeScript and JSON snapshots; clean-tree fails on diff | CI |
| Every released config version still loads | Sample files in core tests | Every cycle, CI |
| Core logic is tested | Line coverage of `yaw-core` ≥ 90%; cargo-mutants at milestones | CI; milestones |
| No network, licenses, known vulnerabilities | cargo-deny, npm audit | CI |
| Repository privacy and hygiene | Privacy, image metadata, local Markdown links, work notes and Git ignore rules (§8) | Every cycle, CI |
| Secrets in Git history | gitleaks | Release gate, CI |
| No local build paths in release files | Remap compiler paths and scan the app and NSIS installers | Windows CI (x64), release builds (x64 and ARM64) |
| Third-party notices and corresponding source | Check the reviewed inventory against locked inputs offline. Verify materials, tool trees, rendered install and removal commands and actual compressed bytes on both packaging routes | Guardrails and each Windows installer build |
| Pinned actions, restricted YAML, reviewed write grants only, no secrets context or release caches | Workflow checker over decoded values, expressions, keys, permissions, triggers and every `uses:` plus a whole-file pin for Release | Guardrails and CI |
| Only new public version tags reach provenance and draft creation. Only private dispatches upload previews | Graph and mutation tests check the four jobs, triggers, actions, step order and permissions | Every cycle, CI |
| Exactly two installers from the same run attempt and a matching checksum file reach one draft | Offline tests run the inline transfer checks with synthetic bytes and simulated GitHub responses, including failures | Every cycle, CI |
| Optional future Authenticode check for both apps and both installers | `verify-signatures` runs Windows SDK SignTool against an approved leaf certificate and rejects warnings | Standalone Windows check outside `dev`, `gate` and workflows |
| Format and lint | rustfmt, clippy, `tsc --strict`, Biome | Every cycle, CI |
| The uninstaller cleans up what YAW wrote; the installer is per-user and downloads nothing | Installer script reading `tauri.conf.json`'s bundle keys, the hooks file and the names in the Rust sources; after the installer build, a check of Tauri's generated NSIS script and the files it includes | Every cycle (guardrails); release gate (installer build) |

**CI layout:** a Linux job (core, UI, guardrails, privacy) and a Windows job (full build,
Windows-layer tests, Tauri app and NSIS installer build), both on every pull request and every push to `main`; one
combined **CI gate** check. Every check runs through `scripts/check.mjs` (groups `dev` and
`gate`), the same script developers and agents run locally. Details of the workflow around it
are in [ROADMAP.md](ROADMAP.md). Both the release gate and Windows CI build and check the NSIS installer (step `installer`).

The two release builds remap the checkout, home and Cargo cache paths to stable virtual paths
in Rust compiler output. Each build checks `yaw.exe`. Each installer step checks that same app
before bundling and every matching `*-setup.exe` after the generated NSIS script passes its
checks. Both use `tauri bundle --no-sign --no-binary-patching` to leave the app bytes intact.
YAW uses only NSIS and has no updater. The scanner looks for local paths in raw UTF-8 and
UTF-16LE strings, including paths to debug symbols. It cannot inspect compressed payloads,
which is why it checks the app separately.

The [notices check](../scripts/check-notices.mjs) compares both Windows runtime dependency
trees, UI packages, helper code, the Rust library, static WebView2 loaders and installer
components to [reviewed inputs](../scripts/notices.json). Each installer build prepares
verbatim resources under its own `target/notices` directory. A build-only Tauri override
maps exact files to the chosen install folder and selects checkout-local NSIS tools.
The bundler gets the verified compiler and configuration paths and an empty user config
directory. Both app architectures use the same x86 Unicode installer and plugins.
The expanded script establishes destinations and cleanup. Full 7-Zip separately streams
the app, resources and installer components for byte checks before any upload.

On a new, unforced version tag in the public upstream repository, `build_x64` and
`build_arm64` check the event commit, stable tag syntax, locked `yaw` package version
and `origin/main` ancestry before installing UI dependencies. Both run guardrails
and verify the app, NSIS installer and clean tree. Each uploads only its exact setup
as a raw, one-day Actions artifact. Either installer can become public before the other
build finishes. The separate `public-check` stays outside Release (§8).

After both builds succeed, `attest` checks each filename, artifact ID, SHA-256 and raw
upload digest against the same run, attempt and commit. It constructs `SHA256SUMS.txt`
and records public GitHub build provenance for the two installer subjects. On success,
`draft` independently validates both records and the checksum list's hash from `attest`,
downloads by ID and rebuilds the list from the checked bytes. It checks the remote tag and existing
releases before creating a draft, then rechecks the tag, draft and three uploaded assets.
These operations are non-atomic. Failures require inspection. Only the maintainer pushes
version tags and publishes after [draft review](RELEASING.md).

Manual runs build both unsigned installers even when dispatched on a tag. They never
attest or create a draft. Only private dispatches upload previews, retained for seven days.
Local `app-build-arm64` and `installer-arm64` steps are outside both `dev` and `gate`.
They need the Rust ARM64 target and Visual Studio ARM64 C++ tools. ARM64 runtime
validation needs an ARM64 PC.

The [standalone signature check](RELEASING.md#check-existing-signatures) is for possible
future signed builds. It fails on unsigned files and never signs or authorizes publication.

### 4.8 Repository layout

```
yaw/
├─ crates/
│  ├─ yaw-core/            # pure Rust: model, rules, engine, interfaces, fakes
│  └─ yaw-windows/         # Windows implementations; examples/ = risk tests
├─ src-tauri/              # crate yaw: Tauri app, engine thread, tray, window; installer/ = NSIS hooks
├─ ui/                     # SolidJS + TypeScript + Vite
│  └─ src/contract/generated/   # TypeScript generated from Rust (committed)
├─ scripts/                # guardrail and privacy checks
├─ .github/                # CI and release workflows, Dependabot
├─ design/
│  └─ mockup/index.html    # clickable UI mockup (visual reference)
└─ docs/
   ├─ DESIGN.md
   └─ ROADMAP.md
```

## 5. How switching works

### 5.1 Theme

YAW writes both values under
`HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize`:

| Value | Light | Dark |
|---|---|---|
| `AppsUseLightTheme` | 1 | 0 |
| `SystemUsesLightTheme` | 1 | 0 |

It then broadcasts `WM_SETTINGCHANGE` with `"ImmersiveColorSet"` so running apps,
the taskbar and Explorer refresh. Both values are always switched together; there's
no per-part toggle. Risk test 1 (§11) confirmed that this refreshes everything, so the
fallback it was meant to rule out (applying a generated `.theme` file) isn't needed.

`WindowsSystemTheme` writes `REG_DWORD` values in Apps/System order using
`RegSetKeyValueW`, creating missing keys and replacing wrong value types while preserving
unrelated values and subkeys. Only after both writes succeed does it broadcast with
`SendMessageTimeoutW`, `ImmersiveColorSet`, `SMTO_ABORTIFHUNG` and a 5000 ms timeout.
The timeout is per top-level recipient, so the total wait can exceed five seconds; the
engine thread waits for the call. A successful return does not prove that every recipient
visually refreshed.

Registry failures keep the existing platform labels (access denied is lasting). A failed
broadcast is short-lived/NotReady. Any values already written stay written; the engine
retains its last-applied marker and retries, with no new core retry policy or rollback.
The scratch constructor always selects a key beneath `HKCU\Software\YawTest` and never
broadcasts. The ignored desktop test requires an initial homogeneous Light or Dark theme,
restores what it found, and attempts restoration on panic too.

### 5.2 Background

Uses the `IDesktopWallpaper` COM interface. Each call sets up COM for itself, and also works
on a thread that has already set COM up in another way.

A change counts as done only once Windows reports it back: YAW reads the setting at once,
then every 50 ms, up to 101 readings (5 seconds). A reading that fails ends the call with its
error. A change that doesn't show in time, or Explorer not running or not answering, is a
short-lived failure ("not ready", §4.5); a display that isn't connected is a lasting one
("not found").

YAW lists the displays with their rectangles: a rectangle of positive size means connected,
an empty one or an unknown monitor ID means not connected, and any other error fails the
whole list. A display's key (§6.7) is a SHA-256 hash of its monitor path, in UTF-8 with ASCII
letters in lower case: the first eight bytes of the hash, as sixteen lower-case hex digits.

| YAW fit | `DESKTOP_WALLPAPER_POSITION` |
|---|---|
| Fill | `DWPOS_FILL` |
| Fit | `DWPOS_FIT` |
| Stretch | `DWPOS_STRETCH` |
| Tile | `DWPOS_TILE` |
| Center | `DWPOS_CENTER` |
| Span | `DWPOS_SPAN` |

- **Picture:** YAW sets Windows' shared fit and empty-space color, then the picture on each
  display; each picture call first checks the file with WIC. When every other connected
  display already shows exactly that path, YAW sets it on all displays at once (a null
  monitor ID). Under Span (§5.3) YAW sets the picture on all displays with one null-monitor-ID
  call, confirms it on every display it set it for, and then sets the Span fit again. The path
  is passed exactly as spelled, with no normalising.
- **Empty space color (F9):** with Fit or Center, `SetBackgroundColor(color)` fills the
  space around the picture. Defaults: white for Light, black for Dark.
- **Color:** `SetWallpaper(null, "")` to clear the image, then `SetBackgroundColor(rgb)`. The
  color persists across sign-out and restart (risk test 3, §11).
- **Don't change:** YAW restores the user's own background (§5.4) and then leaves it alone
  for the rest of the period.
- **Windows' own slideshow and Spotlight:** YAW runs its own slideshow engine (§6.3). It
  makes sure Windows' built-in slideshow and Windows Spotlight are off before applying a
  background. Setting a picture or a color turns both off, and they stay off after a restart
  (risk tests 2 and 3, §11).
- **Restarting Windows' slideshow** (only to restore the user's own background, §5.4): YAW sets
  the slideshow's items, then its shuffle and interval, and waits until Windows reports all of
  them. Windows keeps each display's current picture until the slideshow's next change, which
  can be a day away, so YAW then advances the slideshow once on every connected display, naming
  each display's monitor ID (a null ID advances only the display due to change next). This skips
  the picture each display would have shown next. YAW advances only a restart Windows has
  confirmed. Advancing is best effort: YAW tries every display, a display whose advance fails
  changes at the slideshow's next change, and advancing never fails the restore.
- **Order on a theme switch:** background first, then theme. This reduces visible flashing.
- **Virtual desktops:** Windows keeps a background per virtual desktop, and `SetWallpaper`
  changes only the current one (risk test 2, §11). YAW uses only this documented call, so
  it sets the background of the desktop that is current when it applies one; other desktops
  keep theirs. The README will say so (§13).

### 5.3 Several displays (M4)

Windows sets the picture **per display** (`SetWallpaper(monitorId, path)`), but the fit
(`SetPosition`) and the background color (`SetBackgroundColor`) are **one setting for all
displays**. Each message, the engine reads the screen once and a pure decision in the core
(`drawing.rs`) gives every connected display at most one operation: a change (its value
differs from the one last applied), a re-show (same value, shown again) or a preservation.

- **Windows' look:** with no held display, the **lead** picture supplies Windows' fit and
  empty-space color: the first target picture using shared settings, else the first HDR
  picture, else the first other picture (display-key order). YAW sets that look once when it
  sets any picture natively, a restored "Don't change" picture included.
- **Native when possible:** a picture whose fit and color match Windows' look is set as it
  is. The color counts only for Fit and Center, which leave empty space. With one value on
  every display nothing is drawn and the calls are v1's.
- **Drawn when needed:** otherwise YAW draws that display's picture at the display's exact
  size (physical pixels) with its fit and empty-space color baked in (WIC, in `yaw-windows`;
  the fit geometry and the EXIF orientation are pure code in the core), and sets the drawn
  file. Each display has **two drawn files**, `%LocalAppData%\Yaw\Rendered\<display>-a.png`
  and `-b.png`, used in turn, so the file a display shows is never rewritten. A drawn file is
  recorded with the requested picture, fit and color.
- **A color next to pictures is drawn:** Windows can't show a color on one display and a
  picture on another (risk test 4, §11). Colors are native only when every connected display
  shows the same YAW color (v1: clear, then set the color); otherwise each color is drawn as a
  solid picture.
- **HDR pictures (`.jxr`, or JPEG XR content) are never drawn**, which would turn them into
  SDR. They are set natively and use Windows' shared fit and color; Windows shows them as HDR
  per display (risk test 4). The UI explains this where it applies.
- **Look changes:** when the look YAW sets differs from the look on screen, every display
  that shows its own last-applied picture natively and no longer matches is drawn again.
- **Preservation:** when a message sets any picture, a display that shows no picture (Windows'
  color) is drawn with the color it shows, so it keeps it; this changes no state.
- **Held displays** (an unavailable selection, paused Next): YAW changes neither Windows' fit
  nor its color and starts no rotation; a picture is native when it matches the look on
  screen and drawn otherwise. A changed HDR picture with a new path is set natively and
  recorded with the look on screen; a look-only change of an HDR picture waits.
- **Span** stretches one picture across all displays. It works while no connected display has
  its own settings for that theme; the shared slideshow then shows one picture everywhere.
  While Span works, every change sets that picture on all displays with one call and then sets
  the Span fit again: a step, Next, a start or theme switch, a Fit change, a display joining.
  The displays count as applied once Span is set again. Windows doesn't span a picture set one
  display at a time; each display then shows it on its own (seen at the M4 sitting), and Windows
  ends up on Fill even when one picture is then set on all displays at once (desktop test).
  Otherwise YAW shows a Span picture as Fill (configuration unchanged). Span is never drawn:
  when no display is held and a drawn file is planned while Windows' fit is Span, YAW sets
  its fit first (the lead's, or Fill).
- **The Span barrier:** while a display is held and Windows' fit is Span, YAW can change
  neither, so it sets no drawn file at all, and it sets pictures one display at a time:

  | Needed | While held under Span |
  |---|---|
  | A picture with a new path | set natively; recorded with the look on screen when its own look differs |
  | A picture's look only (same path) | waits, no call |
  | A color | cleared natively only when every display shows that color already; otherwise waits |
  | A restored "Don't change" picture | set natively |
  | A "Don't change" display that can't show its picture | stays pending, no call |
  | A redraw | none; a display found showing a drawn file waits for the barrier to lift |

  Any picture waits, too, while a display shows no picture without a picture of its own in
  this message, since nothing could keep that display's color.
- **Failures:** a drawing that fails at its source is handled like a failed header check of
  that picture (a slideshow skips it; a single picture's problem holds its displays; a
  short-lived failure tries the same picture again). A drawing that fails at its output makes
  no wallpaper call in that message and reports the wallpaper problem. A re-show that fails
  stays unfinished, also after a restart, and is applied again as a change.
- **Virtual desktops:** Windows keeps one picture per virtual desktop, so a desktop switch
  shows that picture on every display and replaces per-display backgrounds until YAW
  applies them again (risk test 4). This is a known limitation (§13).
- **Display changes:** a "displays changed" system event (connect, disconnect, resolution
  change) makes YAW read the screen once at the next evaluation and draw again every display
  that shows a drawn file, at its new size. A held display or one under the barrier waits
  until it can be drawn. A restart reads nothing for this. While every display is "Don't
  change", nothing is read until a display gets a YAW value.

### 5.4 The user's own background

YAW remembers the background the user had before YAW changed it and puts it back when a
"Don't change" period starts. These rules are pure functions in the core; the engine reads
the background on screen and applies their result.

- **YAW changes a display** only when the background it wants there differs from the one it
  last applied there (§6.2). The screen isn't consulted for this, so the user's own changes
  stand until the next switch, slideshow step, settings change or command.
- **Snapshot:** just before YAW changes a background, it reads the one on screen **per
  display** (already in v1, since a user may have set per-display wallpapers in Windows):
  picture path per display, Windows' fit and background color, and whether Windows' own
  slideshow or Windows Spotlight was on. Windows' slideshow is saved exactly as it was: the
  one item it shows (normally a folder), or the pictures picked one by one in their order,
  with its interval and shuffle. When YAW starts it again, picked pictures deleted since are
  left out; if all of them are gone, starting it fails as not found.
  - `IDesktopWallpaper` doesn't report Spotlight (risk test 3, §11), so YAW reads Spotlight's
    own setting (`DesktopSpotlight\Settings\EnabledState`). That value is undocumented, so YAW
    only reads it and never writes it: a nonzero number (DWORD) means on; a missing key or
    value, or a value of another type, means off. Any other registry error fails the reading.
    YAW doesn't read `BackgroundType`.
  - YAW recognises its own backgrounds by comparing with what it last applied: a display
    shows YAW's background if it shows one of those pictures, or no picture and one of those
    colors, with Windows' slideshow and Spotlight off. Fit and empty-space color aren't
    compared.
  - Once there is a snapshot, a display also shows YAW's background if it shows a picture
    YAW's settings can show: the picture of either theme, or any file inside either theme's
    slideshow folder, in subfolders too. This holds whichever source a theme uses now, and
    also while Windows' slideshow or Spotlight is on. YAW changes only the current virtual
    desktop (§5.2), so after a desktop switch the screen may show a picture YAW applied there
    earlier; it is never saved as the user's. The cost: a user who sets one of these pictures
    by hand isn't noticed, and the snapshot keeps the background saved before. The first
    snapshot takes the screen as it is, since the user's own picture may well be one they
    also chose for YAW.
  - Every other display shows the user's background, and the snapshot takes it from the
    reading: a display the user changed, a display left in "Don't change", and a display YAW
    hasn't changed yet (for example one connected since), whose own picture is saved before
    YAW first changes it. Displays that show YAW's background keep their saved picture, or
    have none; displays not connected now keep theirs.
  - Windows' fit, color and slideshow or Spotlight are taken from the reading when the user
    changed a display YAW had applied to, or when there's no snapshot yet; otherwise they stay
    as saved.
  - The first snapshot is taken when YAW first puts a background of its own on screen. A
    "Don't change" period with no snapshot leaves the desktop alone.
  - The snapshot is saved before anything is applied.
- **Unfinished changes:** before any wallpaper call, YAW saves which displays it is changing
  and removes their last-applied entries. A picture finishes after its own call, a color after
  the color call, and a restore after every call including rotation. A failed operation need not
  roll back. Until retry finishes, that display's half-changed picture is never saved as the
  user's; while any unfinished display is connected, the snapshot's shared fit, color and rotation
  stay frozen too. Disconnected displays retain their marks and saved pictures until they return.
- **Restore:** the connected displays that enter "Don't change" now and those already in it
  are restored together, as one group. Each display gets its saved picture; a display the
  snapshot doesn't know, or saved without a picture, gets the first saved picture in
  display-key order. Windows' fit, color and slideshow are restored too. A restarted slideshow
  shows its next picture on every display right away (§5.2). Windows can't show the color on
  one display and a picture on another (risk test 4, §11), so YAW shows the color by clearing
  the pictures of all displays at once. If any of these pictures is missing,
  every connected display shows the saved color; otherwise YAW puts the pictures back on the
  displays entering the period and on those showing the color in place of a missing picture.
  A restore never mixes pictures and the color.
- **User changes during the period:** before YAW updates the snapshot or plans a call, it
  compares the screen with the snapshot as it was saved, to find what the user changed: a
  restored display that shows another picture than the one YAW put there, or another fit,
  color or Windows slideshow.
  - A display that shows the saved color in place of a missing picture is YAW's, not a user
    change: it keeps its saved picture, and the fit, color and slideshow stay as saved, also
    when the period ends. A display left with the color because Spotlight was on keeps the
    saved Spotlight when another display joins.
  - A restore that would clear pictures to show the color waits while the user has changed
    anything. A restore of pictures waits while the user has changed the fit, color or
    slideshow, and leaves out the displays whose picture the user changed.
  - Waiting keeps the snapshot as saved, makes no call, marks nothing as unfinished and
    doesn't count as a failed wallpaper change; YAW tries again at the next check. What the
    user changed is saved when the period ends.
  - Before the first call of a restore, YAW saves every display it will change as unfinished;
    the whole group is finished only when its last call has succeeded. A failed restore or
    recovery is tried again from the same snapshot at the next check or after a restart, and
    a half-changed screen is never saved as the user's.
- **Spotlight can't be restored:** no documented call turns Windows Spotlight on; only
  Settings can (risk test 3, §11). The snapshot still records that Spotlight was on. When it
  was, YAW shows the saved color, with no picture, on every display it restores, including
  one the snapshot doesn't know, and starts no rotation. It also shows the problem "Windows
  spotlight was on. Turn it back on in Settings." at the background setting of each restored
  display, with a button that opens Settings → Background (the documented
  `ms-settings:personalization-background` link). The problem clears when the "Don't change"
  period ends, that is when no display using that setting is in "Don't change" any more.
  If the user leaves Spotlight off, the saved color is on screen when YAW next takes over, so
  it becomes the new snapshot and the problem doesn't come back; if they turn Spotlight back
  on, the next snapshot records it again.
- **The user's changes win:** if the user changes the background during a "Don't change"
  period, YAW doesn't touch it. The next time YAW takes over, that background becomes the new
  snapshot, unless it is a picture YAW's settings can show (see Snapshot).
- **Missing file:** when a picture to restore is missing, the group shows the saved color
  (see Restore), and YAW remembers for each display the picture it should show there and the
  color it shows instead. Each restored display's background setting shows "Your own
  background picture no longer exists, so YAW shows your saved color." (§6.6), once per
  setting. When the snapshot had Windows' slideshow on, YAW starts it again and remembers no
  pictures; when it had Spotlight on, only the Spotlight problem shows.
  - At each check YAW waits quietly, without reading the screen, until it knows that every
    remembered picture of the connected displays exists again; if it can't tell, it waits
    too. Then it reads the screen once. If the user changed the fit, color or slideshow, YAW
    forgets the remembered pictures of the connected displays and makes no call. Otherwise it
    puts the pictures back on the displays that still show the saved color, without setting
    the fit or color again, and leaves the displays the user changed alone; once that
    succeeds, it forgets the remembered pictures of every connected display. Displays not
    connected now keep theirs for later.
  - If reading the screen or a call fails, YAW tries again later. Before its first call it
    saves the displays it will change as unfinished, and a failure retries them as a full
    restore. While work is unfinished, a problem already shown stays. The problem is worked
    out from the saved state, so after a restart in the same period it shows again.
- **Readings are current:** Windows applies a background asynchronously (risk test 2, §11). A
  reading that still showed YAW's previous background would save it as the user's, so the
  `Wallpaper` interface reports a change as done only once a reading shows it.
- The snapshot lives in `state.json` on this PC only (§7).
- **Mixed displays:** when an Own target has any connected display outside the Own targets,
  including a held display, restoration is pictures-only. Each entering display gets its own
  intended existing picture; no global color fallback or rotation runs. The snapshot keeps
  its saved fit, color and rotation. Global user-look edits during mixed operation are not
  saved, also when finished Own and YAW displays coexist or a connected change is unfinished.
  Raw Windows fit/color remain separate from this normalized ownership reading.
  A display that can't show its picture shows the snapshot's **saved color, drawn** (§5.3).
  With Spotlight on in the snapshot or no saved picture, it is then finished; a missing
  intended picture stays pending (unfinished), marked as showing its fallback, and the color
  is drawn again only without that marker or after a display change. Spotlight/missing-picture
  problems show at its setting, also after a restart; no picture has no diagnostic. Each
  message rechecks a pending reason without reading the screen merely for it; an unchanged
  reason writes nothing. When its picture returns, it can be restored independently. Under the
  Span barrier (§5.3) such a display stays pending without a call. All-Own without held displays
  uses the ordinary group restore and fallback above. With no snapshot yet, YAW captures the
  original screen before changing YAW targets: Own displays already showing pictures are
  untouched and finished, while those without pictures show the saved color, drawn, and are
  finished.
  Configured-picture protection includes both own themes of every display, disconnected
  ones too, regardless of their current source or mode.
- **Drawn files are never the user's:** a display that shows one of YAW's drawn files (§5.3)
  is read like an unfinished one: it is never saved in the snapshot and never counts as a
  user change.

## 6. Behaviour rules

### 6.1 Schedule

- The user sets two daily start times: *Light starts at* and *Dark starts at*, by typing or by
  dragging the handles on a 24-hour timeline.
- The UI shows them as intervals: Light 08:00–16:59, Dark 17:00–07:59.
- Light starts before Dark: the Light start time is earlier in the day than the Dark start time, so the Light
  period never runs past midnight. Two start times can't leave gaps or overlap.
- Each theme lasts from its start time until the other's, wrapping past midnight when needed. A start
  time is inclusive: at 08:00:00 the Light period has begun.
- **Local time:** start times are wall-clock times in the PC's current time zone. The core gets "now"
  with its time zone (§4.1) and keeps nothing between checks, so after a time-zone change the next check
  follows the new zone's clock.
- **Daylight saving:** a switch happens at the first moment the clock shows its start time or later.
  - When the clock jumps forward past a start time (02:30 on a night that goes from 02:00 to 03:00), the
    switch happens at the jump.
  - When the clock goes back and shows a start time twice, the switch happens the first time only.
  - If one jump skips both start times, the theme whose start time comes later applies after the jump;
    the other theme doesn't show that day.
- **Next switch:** the first moment after now at which the theme changes. The engine's timer (§6.2) and
  "until the next switch" (§6.4) use it.
- Equal start times, and a Dark start earlier in the day than the Light start, never come out of loading (§7) or
  `setSchedule` (§4.3). If the rules get equal times anyway, they use the default schedule (07:00 / 19:00), as
  loading does; if they get Dark first, each theme still lasts until the other's start.
- At the limits of jiff's supported range, a start before `Timestamp::MIN` counts as already reached and
  a start after `Timestamp::MAX` is left out. A switch inside the range is kept even if another reading
  of its civil time lies outside the range.

### 6.2 Evaluation

YAW works out the **desired** state (theme and background per display) and compares it with
**what YAW last applied**, not with what's on screen.

- YAW acts only when the desired state changes: a scheduled switch, a slideshow step, a
  config change, a command from the tray or the window, or a switch missed during sleep.
- **Between those, the user's own changes stand.** A theme switched by hand in Windows
  Settings stays until the next scheduled change. This matches "Don't change" (§5.4) and
  manual switches (§6.4).
- It re-checks:
  - on a timer, scheduled for the next switch time or slideshow change, whichever comes first;
  - at least once a minute (safety check, §4.2);
  - after waking from sleep or hibernation, after unlocking the session and at sign-in;
  - after a system clock or time-zone change, and when displays change;
  - when the config changes, including hand edits (§4.4).

| Situation | What YAW does |
|---|---|
| Laptop sleeps through 17:00 and wakes at 18:30 | Desired = Dark, last applied = Light → switches to Dark |
| The user sets Light by hand at 20:00 in Windows Settings | Nothing; Light stays until 08:00, then the schedule continues |
| Reboot at 21:00 after that manual change | Desired = Dark = last applied → nothing |

### 6.3 Slideshow

A picture slideshow shows the pictures of a folder, a color slideshow the colors of its list.
The rules are pure functions in the core; the engine scans the folder, applies the item and
saves the position.

- **Timing:** each item shows for N minutes from the moment it was shown; then the slideshow
  moves one step. The time keeps running while the theme is inactive.
- **When a theme becomes active,** its slideshow shows an item immediately: the item it
  showed last, if that one is still there and its N minutes aren't over; otherwise the next
  one. A slideshow that has never shown anything starts with its first item.
- **One step at most:** after sleep, a lock, a restart or a time with the theme inactive, a
  slideshow moves forward one step; it doesn't replay the changes it missed. Its next N
  minutes start then. If the clock was set back to before the item was shown, it also moves
  one step.
- **In order:** pictures play by path, folder by folder and name by name, ignoring case and
  with numbers in numeric order (`2` before `10`); colors play in the order of the list. After
  the last item comes the first. If the item on screen is gone, a picture slideshow continues
  with the picture that came after it, and a color slideshow starts again from the first
  color.
- **Shuffle** uses a *shuffle bag*: every item is shown once in random order before
  reshuffling, and the same item never shows twice in a row across a reshuffle. A new round
  is a random order of all items; if it would start with the item on screen, that item swaps
  places with a random other one. The random numbers come from a generator the shell passes
  in (§4.1).
- **Changes to the folder or the list** count from the next step: removed items leave the
  bag, and added ones join at the next round. A color listed twice shows once.
- **Turning shuffle off** continues in order after the item on screen; the first step in
  order ends the round. **Turning shuffle on** continues the open round if no step was
  taken while it was off; otherwise the next step starts a new round.
- Each slideshow keeps its position in `state.json`: the item on screen with the time it was
  shown, and the rest of the round (§7). So it continues where it was after a restart or
  theme switch.
- The picture folder is rescanned before each change, so added or removed files are
  picked up. Subfolders are included only when enabled; links and junctions are skipped.
- **When a slideshow refreshes:** on activation, changed active background settings, an unlocked
  deadline, Next background, or a current picture that has been skipped. A refresh shows the
  unexpired saved item or steps once when due or removed; Next background always steps. Settings
  changes made during a pause refresh when applying resumes. Move-on attempts reuse one scan
  per message. Every chosen picture's header is checked before its wallpaper calls.
- Supported image types: `.jpg .jpeg .jfif .png .bmp .gif .tif .tiff .webp`, and `.jxr`
  (HDR) on Windows 11 24H2 or later, in any case. Other files are ignored. Before 24H2,
  `.jxr` pictures are skipped and counted; files Windows can't apply are skipped and counted
  too (§4.5). Header failures and lasting picture refusals (unsupported, access denied, or a
  missing file confirmed absent) move to the next picture immediately. Skips are remembered for
  the run until the file leaves the folder or the selection changes. Temporary failures retry the
  same item; a not-found call for a still-existing picture is treated as a temporary platform failure.
- **WebP** pictures are recognized by their extension, like `.jxr`. While Windows' WebP decoder is
  missing or fails to start, a folder's `.webp` files are left out before any header check and
  counted in their own problem (not with the skipped pictures), and a `.webp` single picture isn't
  applied; its problem shows even while that picture is still on the desktop from before. YAW asks
  Windows at most once per message: at each rescan that lists `.webp` files, on every message while
  a `.webp` single picture is the active background, and on every unlocked message while the active
  slideshow's WebP problem shows; nothing is asked while paused. Once the decoder works, that
  slideshow rescans without moving on, so its WebP pictures rejoin within about a minute.
- If a selected folder is missing or has no supported picture, the current background stays
  and a problem appears (§4.5). With nothing chosen yet (no picture, no folder, or an empty
  color list), the current background stays without a problem.
- **While the session is locked, slideshows pause:** they don't change on their own. Theme
  switches still happen while locked, and the new theme's slideshow shows its item as above,
  so the screen is right on unlock. On unlock they move forward one step at most.
- While YAW is paused, automatic slideshow movement stops (§6.4). **Next background**
  still moves the on-screen theme's slideshow one step and restarts its N minutes, even
  while the session is locked. It does not switch the theme or end the pause.
- Own display slideshows have independent positions, bags and deadlines. Next steps every
  connected slideshow setting in use. Paused Next uses the last-applied theme and holds
  every non-slideshow display, including pending single-picture and fit/color edits.
  Activation still uses show semantics while locked; ordinary locked checks do not move
  an active slideshow. A message shares raw scans, including failures, by folder and
  subfolder flag, and successful header checks and the WebP answer; each consuming setting
  retains its own counts, skips and problems.
- **Different on each:** with at least two shared followers, the shared position is the
  dealer and its remaining bag is the shared round. Each follower's display slot stores
  its card at the dealer's instant, with an empty bag. A due unlocked check, activation
  when due, or Next deals a full group in key order. Retained valid cards keep their time;
  joiners and invalid/refused cards receive late cards at the old instant. If no card is
  retained but a follower already shows the valid, unexpired dealer card, the first such
  follower keeps it. Allocations avoid kept and newly dealt values until all distinct
  values are taken, then repetition is allowed. A lasting refusal replaces only the
  refused card, by a late card from the dealer as the allocation left it, at the
  allocation's instant; when every card kept from before is refused, the group is
  allocated again by these rules. A card whose picture left the folder since the last scan
  fails its header check on a message that doesn't rescan (a check before the deadline) and
  is replaced the same way, so its display may show the same picture as another until the
  next step, even while unused pictures remain: folder changes count from the next step.
  Temporary checks commit no allocation. Membership is
  remembered in memory; restart accepts every valid timestamp-matching saved card,
  including duplicates.
  Departures or hand-edited duplicate cards can therefore remain duplicated until the
  next full step; unrelated edits preserve membership. Same or a sole follower uses the
  ordinary shared position and does not write display slots.

### 6.4 Manual control

- **Tray icon:** click opens settings; right-click opens the menu (§9.4).
- **Switch to Light/Dark now** (tray menu and settings): stays in effect until the next
  scheduled switch, then the schedule takes over again. "Back to schedule" cancels it early.
  - YAW stores the theme and the moment of the switch (§7). The switch ends at the schedule's
    first switch after that moment, worked out again at every check with the current schedule
    and time zone: a schedule edit or a time-zone change moves the end, and an edit that puts a
    switch between that moment and now ends it at once.
  - Switching to the theme the schedule gives at that moment stores nothing and cancels an
    earlier switch, so "Back to schedule" is a switch to the scheduled theme.
- **Next background:** moves the active slideshows forward one item and restarts their timers.
  While paused, it steps the slideshow of the theme YAW last applied, using that theme's
  current settings, without applying another theme or ending the pause. No last-applied theme
  or no slideshow means no background work. Other pending theme/settings changes wait for
  resume or a manual switch. A failure keeps the normal retry markers and problems, but
  automatic messages stay frozen during the pause; another Next steps again, while Resume
  rechecks the current item. A still-active manual switch keeps its anchor and end.
- **Pause** (tray menu and the settings window): *For 1 hour*, *Until the next switch* or
  *Until I resume*. While paused, the theme and background stay until an explicit command;
  slideshows do not move automatically. A manual "Switch to … now" still works: it follows the same
  stored rule as above and applies that theme and its background once. "Back to schedule"
  clears the manual switch and applies the scheduled theme and its background once. Both
  commands leave the pause in place. On resume, YAW re-checks immediately. There's no
  separate on/off toggle; "Until I resume" covers it.
  - *For 1 hour* ends one hour of elapsed time later, a fixed moment that schedule edits,
    time-zone changes and daylight saving don't move.
  - *Until the next switch* ends at the schedule's first switch after the moment of pausing,
    worked out again at every check like a manual switch.
  - *Until I resume* never ends by itself.
  - Pausing again replaces the pause. Pausing and resuming do not reset a manual switch's
    end: it may expire during the pause, or remain in effect after resume until its own end.
    A rule ends at its end instant, including one missed during sleep. When a pause ends,
    YAW re-checks as a resume does.
- **Reset all… (F10):** after a confirmation, the schedule goes back to Light 07:00 /
  Dark 19:00 and every background (shared and per display) to "Don't change", so the user's
  own background comes back. Start with Windows and recent colors stay.
- **Closing the window** keeps YAW running in the tray. **Exit** stops it until the next sign-in.

### 6.5 Saving and applying

- Every change is saved immediately; there's no Save button.
- A change to the theme that's currently active applies to the desktop right away.
- A change to the inactive theme is only saved.

### 6.6 Errors

See §4.5. No log files; problems are shown next to the setting concerned and in the tray.

Every problem YAW shows, with its exact text and what clears it. "Background" is that theme's
background setting (from M4, a display's own settings when it has them). `{n}` is a count of 2 or
more; `{pointer}` is where the value sits in `config.json`, such as `/light/background/source`.

| Problem | Text | Shown at | Clears when |
|---|---|---|---|
| ThemeNotApplied | Couldn't switch the theme. YAW will try again at the next check. | Schedule | A theme switch succeeds |
| WallpaperNotApplied | Couldn't change the background. YAW keeps trying. | Background | The background applies |
| FolderMissing | This folder doesn't exist. The current background stays. | Background | The folder can be read again |
| FolderUnreadable | YAW can't read this folder. The current background stays. | Background | The folder can be read again |
| FolderEmpty | This folder has no pictures YAW can show. The current background stays. | Background | The folder has a picture YAW can show, or is no longer selected |
| PictureMissing | This picture doesn't exist. The current background stays. | Background | The picture applies |
| PictureNotApplied | Windows can't show this picture. The current background stays. | Background | The picture applies |
| PicturesSkipped | 1 picture skipped, or {n} pictures skipped | Background | No picture is skipped, or that selection ends |
| HdrNeedsNewerWindows | 1 HDR picture needs Windows 11 24H2, or {n} HDR pictures need Windows 11 24H2 | Background | No unsupported HDR picture remains, or that selection ends |
| WebpDecoderMissing | 1 WebP picture needs Windows' WebP decoder. Install WebP Image Extensions from the Microsoft Store. With {n}: {n} WebP pictures need Windows' WebP decoder. Install WebP Image Extensions from the Microsoft Store. | Background | Windows' WebP decoder works (asked about every minute while the problem shows), no WebP picture remains, or that selection ends |
| WebpDecoderFailsToStart | 1 WebP picture can't be shown because Windows' WebP decoder doesn't start. Update or reinstall WebP Image Extensions from the Microsoft Store. With {n}: {n} WebP pictures can't be shown because Windows' WebP decoder doesn't start. Update or reinstall WebP Image Extensions from the Microsoft Store. | Background | Windows' WebP decoder works (asked about every minute while the problem shows), no WebP picture remains, or that selection ends |
| SpotlightWasOn | Windows spotlight was on. Turn it back on in Settings. | Background | The "Don't change" period ends |
| OwnPictureMissing | Your own background picture no longer exists, so YAW shows your saved color. | Background | The picture is back, or the "Don't change" period ends |
| StartWithWindowsFailed | YAW couldn't change whether it starts with Windows. | Start with Windows | Setting or removing the entry succeeds |
| InvalidValue | The value at {pointer} in config.json isn't valid, so YAW uses its default. | The value's setting (below) | `config.json` loads with the value fixed or removed |
| SameStartTimes | In config.json, Light and Dark start at the same time, so YAW uses 07:00 and 19:00. | Schedule | `config.json` loads with different start times |
| DarkBeforeLight | In config.json, Dark starts before Light, so YAW uses 07:00 and 19:00. | Schedule | `config.json` loads with Light before Dark |
| ConfigUnreadable | YAW couldn't read its settings and started with the defaults. The old file is %LocalAppData%\Yaw\config.broken.json. | Notice at the top | `config.json` loads without being set aside |
| ConfigFromNewerYaw | These settings come from a newer version of YAW, so YAW started with the defaults. The old file is %LocalAppData%\Yaw\config.broken.json. | Notice at the top | `config.json` loads without being set aside |
| StateReset | YAW couldn't read its saved state, so slideshows start over and any pause or manual switch has ended. Your settings are unchanged. | Notice at the top | YAW next starts with valid saved state |
| InternalErrorRecovered | YAW hit an internal error and recovered. | Notice at the top | YAW next starts |
| FilesNotAccessible | YAW can't read or save its files in %LocalAppData%\Yaw. It keeps trying. | Notice at the top | A message has no storage error, both files have been read, no set-aside is pending, and current config/state match their loaded or saved values |

FolderMissing, FolderUnreadable, FolderEmpty, PictureMissing, PictureNotApplied, PicturesSkipped,
HdrNeedsNewerWindows, WebpDecoderMissing and WebpDecoderFailsToStart also clear when that setting's
picture, folder, subfolder inclusion, source or type changes, including for an inactive theme.
Each own setting has independent checks identified by theme and display key. Removing an
own setting clears all its checks and playback cache. An Own period lasts while a connected
display resolves to that setting's "Don't change", even when held, unfinished or excluded
by paused Next. Evaluation clears ended periods only for the evaluated settings and other
themes; disconnected same-theme own settings retain their periods until evaluated or removed.
StateReset is not shown on a first run.
InvalidValue, SameStartTimes and DarkBeforeLight also clear after YAW successfully writes the corrected config.

SpotlightWasOn also offers **Open Settings**, which opens Windows' background settings (§5.4).
WebpDecoderMissing and WebpDecoderFailsToStart have no button: their text says where to get WebP Image
Extensions, and YAW installs nothing. A `.webp` single picture's problem also shows while that picture
is still on the desktop from before, because YAW couldn't apply it again.
A state-reset notice lasts for the run; it can appear again if saved state still cannot be read
at the next startup.

An invalid value in `config.json` is shown at its setting: schedule values at the schedule,
`startWithWindows` at its toggle, a theme's values at that theme's background, and anything else,
such as a recent color, in the notice at the top. Some problems replace each other because only one
can be true at a time: the start times are the same, or Dark starts first; a folder is missing,
unreadable or empty; a picture is missing or can't be shown, or some slideshow pictures are skipped;
Windows' WebP decoder is missing or fails to start; and with Windows Spotlight on, the Spotlight problem replaces a missing own picture (§5.4).

### 6.7 Several displays (M4)

- **Shared settings first:** each theme column has its settings, and every display uses
  them until it is customized.
- **Customizing is per display and per theme:** display 2 can have its own Light settings
  while its Dark settings stay shared. **Customize** copies the column's settings as a
  starting point; **Use the settings above again** drops them (with Undo).
- **Shared slideshows on several displays:** an option, *the same picture/color on all* or
  *different on each* (one shuffle bag dealt out to the displays). Defaults: different
  pictures, the same color. Shown only when two or more displays use the shared settings.
  While Span works (§5.3), the shared picture slideshow shows one picture across all displays,
  and the option is grayed out with the reason (§9.5).
- **When every display has its own settings** for a theme, that theme's shared settings
  gray out and lock until a connected display uses them again; they still apply to displays
  connected later, which show them until the user changes them or customizes the display.
- **A disconnected display keeps its settings,** listed as "not connected", so undocking a
  laptop loses nothing.
- **Identity:** a display is recognised by a one-way hash of Windows' monitor path, plus its
  model name for the UI (§8). Plugging a monitor into a different port can make it look
  new; it then uses the shared settings, and its old settings stay listed.
  Names come from `QueryDisplayConfig` / `DisplayConfigGetDeviceInfo`'s target monitor name,
  with controls removed and surrounding whitespace trimmed; unavailable or blank names are omitted.
  With stored display entries, the engine refreshes reported names on first evaluation,
  display-change events and changes to the entry keys. A failed read retries next message
  without a problem. Unreported names remain, and unchanged names do not rewrite config.
  With no entries there is no name query or name-driven rewrite of historical v1 settings.
- **Numbers:** YAW numbers the displays itself, from the layout Windows reports (`display_layout`), read at
  start, after each display change and until a read succeeds, never by a snapshot: connected displays first, the
  one at the desktop's origin (the main display) first, then by left edge, top edge and key; then displays that
  aren't connected but have own settings, by key. Windows' own numbers aren't available to apps (README, "Windows
  limits"), so Identify displays shows YAW's numbers.
- **Customize** gives a listed display (connected, or with an entry) a copy of the theme's shared settings and its
  reported name. A shared Span fit (single picture or slideshow) is copied as Fill, since a display with its own
  settings never spans (§5.3); the shared settings keep their Span. For a shared slideshow it seeds the display's position from the shared one (current with its
  instant, and the bag), unless the display shows its own Different card, which it keeps. The message then
  continues like any settings change, so the display goes on showing what it showed: nothing moves unless ordinary
  evaluation would move it (a due step, a removed picture, the group of the remaining followers).
- **Use the settings above again** drops a display's own settings of the theme, and an entry left without own
  settings. **Undo** brings the last dropped settings back once (with the entry's name if the entry was removed);
  it is kept in memory only, one at a time, and a newer drop replaces it.

## 7. Configuration model

`%LocalAppData%\Yaw\config.json` is currently written as version 2. This retained historical
version 1 example shows the original shared settings, which still load:

```json
{
  "version": 1,
  "startWithWindows": true,
  "schedule": { "lightStart": "08:00", "darkStart": "17:00" },
  "light": {
    "background": {
      "source": "picture",
      "mode": "slideshow",
      "picture":          { "path": null, "fit": "fill", "fill": "#FFFFFF" },
      "pictureSlideshow": { "folder": "C:\\Users\\<you>\\Pictures\\Day", "includeSubfolders": false,
                            "intervalMinutes": 1, "shuffle": false, "fit": "fill", "fill": "#FFFFFF" },
      "color":            { "value": "#FFFFFF" },
      "colorSlideshow":   { "colors": [], "intervalMinutes": 5, "shuffle": false }
    }
  },
  "dark": {
    "background": {
      "source": "color",
      "mode": "slideshow",
      "picture":          { "path": null, "fit": "fill", "fill": "#000000" },
      "pictureSlideshow": { "folder": null, "includeSubfolders": false,
                            "intervalMinutes": 5, "shuffle": false, "fit": "fill", "fill": "#000000" },
      "color":            { "value": "#000000" },
      "colorSlideshow":   { "colors": ["#1E3A8A", "#4C4A48", "#000000", "#5C4033"],
                            "intervalMinutes": 2, "shuffle": false }
    }
  },
  "recentColors": []
}
```

- `source` is `none` | `picture` | `color`. `mode` is `single` | `slideshow` and is ignored
  when `source` is `none`.
- Both themes keep all four sub-configs. Switching Source or Mode back and forth in the UI
  doesn't lose earlier choices.
- Fit and `fill` (the empty-space color) apply only to pictures.
- The file is written atomically, validated on load, and migrated by version (§4.4).
- First-run defaults: Start with Windows on; Light at 07:00, Dark at 19:00; both backgrounds
  **Don't change** (`source: none`, `mode: single`); recent colors empty. Pictures have null paths,
  Fill fit, and white fill for Light or black fill for Dark. Picture slideshows have null folders,
  no subfolders, 5-minute intervals, shuffle off, and the same fit/fill. Single colors are white for
  Light or black for Dark. Color slideshows have empty lists, 5-minute intervals and shuffle off.
- Loading accepts one leading UTF-8 BOM. Missing keys quietly use their contextual defaults;
  invalid values fall back with setting problems. An invalid container replaces its whole subtree
  with one problem; invalid color-list items alone are dropped, preserving the others' order.
  Unknown keys are ignored, and inactive sub-configs are still validated. Equal effective schedule
  times, or a Dark start earlier in the day than the Light start, reset both to 07:00 / 19:00 with a schedule
  problem (SameStartTimes or DarkBeforeLight, §6.6).
- Unreadable files, invalid versions and newer versions are set aside (§4.4). Version 1 is the first
  supported version. Loaded invalid values are not automatically rewritten, so their problems remain
  until fixed.

**Version 2** adds per-display settings and the shared-slideshow option. The new fields
below accompany the unchanged shared background fields (only additions are shown):

```json
{
  "version": 2,
  "light": { "spread": { "pictureSlideshow": "different", "colorSlideshow": "same" } },
  "dark": { "spread": { "pictureSlideshow": "different", "colorSlideshow": "same" } },
  "displays": {
    "<one-way hash of the Windows monitor path>": { "name": "OLED 27″",
      "light": { "background": { "…": "the display's own settings" } },
      "dark": null }
  }
}
```

`displays` is an object keyed by opaque display keys, written in sorted key order, rather
than a list with repeated key fields. Shared spread belongs directly to each theme, outside
its background; own display themes contain only a background. `same` means a shared slideshow
uses the same picture or color on every participating display; `different` deals different
items to them. Both themes default to different pictures and the same color. Displays default
to an empty object. The engine resolves these settings independently for each connected
display and theme; with no shared followers it does not compute the shared selection.

Each display writes `name`, `light`, then `dark`, including explicit nulls. Missing/null names
mean no reported name; any nonempty string is retained. Missing/null themes mean shared
settings; an object means own settings, with missing background fields defaulting to that
theme's white/black defaults, independently of customized shared settings. Invalid names or
themes fall back independently. Invalid display entries (including empty keys) are dropped;
an invalid displays container becomes empty. A missing spread defaults quietly; an invalid
spread container defaults both leaves, while invalid leaves default separately. Only the
case-sensitive values `same` and `different` are accepted. Problems follow schema order and
display-key order, with dynamic pointer segments escaping `~` as `~0` and `/` as `~1`.

Version 1 migrates purely in memory: root `displays` and each immediate shared theme's
`spread` are discarded as formerly unknown fields, then the v2 reader supplies defaults.
All other values still undergo normal validation. Valid v1 bytes stay on disk through startup
and external reload; neither loading nor migration rewrites them. The next settings change
writes version 2, with two-space indentation and one final LF. Versions 1 and 2 load; version
3 and later are newer and set aside. Older v0.1 YAW treats v2 as newer and sets it aside.
Runtime state stays version 1. Reset all resets both shared themes including spread and clears
display settings, retaining startup and recent colors.

`%LocalAppData%\Yaw\state.json` holds runtime state only:

- the position of each picture/color slideshow, for each theme, shared and keyed per
  display: positions identify item values, not indices, and bags preserve the remaining
  round's order (§6.3);
- a display slot stores either its own slideshow position or its shared Different card
  at the dealer instant with an empty bag; disconnected positions remain saved;
- the manual switch and pause, which can coexist (§6.4): time fields are absolute UTC
  instants; a timed pause stores its end instant, while a manual switch and a next-switch
  pause store a `since` anchor and the rules recalculate their next scheduled switch;
- the snapshot of the user's own background (§5.4): an optional picture per display,
  Windows' shared fit and color, and an optional rotation: Windows' slideshow of a folder
  or of chosen pictures, or Spotlight;
- what YAW last applied: theme and background per display (§6.2), with `own` marking a
  restored snapshot rather than duplicating it. `lastApplied.unfinished` lists displays
  whose change has been prepared but not finished; `lastApplied.ownMissing` maps a display
  to its missing saved `picture` and fallback `color` (§5.4). Both fields are omitted when
  empty, so existing v1 files keep their shape and load with empty markers.

Version 1 example: a Light picture and a Dark color slideshow, each with its current item and
the bag of the round's remaining items; the user's own background snapshot for two displays
(keyed by display key, one without a picture); and the background YAW last applied to each.
Empty slideshow positions are retained for both themes and kinds. The format is pinned by the
core's sample `crates/yaw-core/tests/samples/state-v1.json`; this example differs only in the
path placeholder.

```json
{
  "version": 1,
  "slideshows": {
    "shared": {
      "light": {
        "picture": {
          "current": { "item": "C:\\Users\\<you>\\Pictures\\Day\\beach.jpg", "at": "2026-11-13T07:00:00Z" },
          "bag": ["C:\\Users\\<you>\\Pictures\\Day\\hills.png", "C:\\Users\\<you>\\Pictures\\Day\\lake.jpg"]
        },
        "color": { "current": null, "bag": [] }
      },
      "dark": {
        "picture": { "current": null, "bag": [] },
        "color": {
          "current": { "item": "#1E3A8A", "at": "2026-11-13T17:02:00Z" },
          "bag": ["#000000", "#4C4A48"]
        }
      }
    },
    "displays": {}
  },
  "manualSwitch": { "theme": "light", "since": "2026-11-13T20:00:00Z" },
  "pause": { "kind": "nextSwitch", "since": "2026-11-13T20:05:00Z" },
  "ownBackground": {
    "pictures": { "a1b2c3d4": "C:\\Users\\<you>\\Pictures\\mine.jpg", "e5f6a7b8": null },
    "fit": "fill",
    "color": "#000000",
    "rotation": null
  },
  "lastApplied": {
    "theme": "dark",
    "backgrounds": {
      "a1b2c3d4": { "kind": "color", "value": "#1E3A8A" },
      "e5f6a7b8": { "kind": "color", "value": "#1E3A8A" }
    }
  }
}
```

Missing, unreadable or newer state resets the complete runtime state with a one-time
notice (suppressed on a first run), leaving settings untouched. Reset means empty positions,
bags and maps, no manual switch, pause or snapshot, and no last-applied theme. The caller persists the
reset state; loading it again produces no notice. This first state version implements
no migration; future incompatible state may reset.

## 8. Privacy and public-readiness

YAW keeps settings and wallpaper choices on the user's PC. Keep personal data and
machine-specific details out of contributions to the public repository.

### App

- **No network access.** No telemetry, analytics or update checks, enforced by checks
  (§4.6). If auto-update is added for a public release, it will be a separate, explicit
  decision.
- **No logs.** Problems exist only in memory (§4.5). Copy details (F11) puts them on the
  clipboard only when the user asks.
- **Stores only what YAW needs to work,** in `%LocalAppData%\Yaw\` (§4.4): settings, slideshow
  positions, the snapshot of the user's own background and what YAW last applied. No machine
  name, user name or usage history. Hardware IDs are never stored as they are: per-display
  settings identify a display by a one-way hash of its Windows monitor path, plus the
  monitor's model name for display in the UI. Both stay in `config.json` on this PC.
  No other raw Windows display IDs, monitor paths, EDID manufacturer/product codes or connector
  instances are stored or exposed by the display-name interface.
- **No disk caches:** folder thumbnails and preview images are generated in Rust and kept in
  memory. The only generated images on disk are the drawn per-display pictures (M4, §5.3): two
  files per display, used in turn, because Windows needs a file to show. `icon.png` is a copy of
  YAW's own icon, for the same reason: Windows shows a notification's icon only from a file (§9.4).
- **No secrets.** No accounts, tokens or keys.
- **Locked-down webview** (§4.6).
- **Clean uninstall:** removes the autostart entry and the notification identity, and
  `%LocalAppData%\Yaw\` when "Delete the application data" is ticked (§4.4). The installer's key with the
  install folder and language stays with kept settings and goes with them (§4.4). Windows' own records
  about an app that ran stay (README "Windows limits").

### Repository

- No machine-specific paths, user names or personal data in code, docs or tests.
  Examples use placeholders such as `C:\Users\<you>\...`.
- Never commit `config.json`, `state.json`, IDE user files or build output (`.gitignore`).
- Keep the original attributions, including upstream contact details, in the generated
  files only. Commit review metadata and digests. Build-time HTTPS requests use fixed
  sources or verified upstream coordinates. Neither the app nor the installer downloads
  notices or opens them in the webview.
- Test data is either generated during the test or small synthetic files. The mockup's
  sample pictures are drawn in code.
- Keep signing certificates and keys outside the repo. No workflow has Authenticode
  signing access or uses the secrets context. The two privileged jobs use GitHub's built-in
  permissions (§4.6). Treat tag artifacts and provenance as public even on an incomplete
  run. Keep private previews out of public releases. Supply any future approved thumbprint
  only to the standalone check, which reports fixed categories without certificate data.
- No files from the development pipeline (state, reports, screenshots); they live outside
  the repo (ROADMAP.md).
- CI runs the repository checks and gitleaks (§4.7). The privacy check looks for home and
  drive paths, network shares, private addresses, internal origins, email addresses and keys.
  Local runs also check the current user and computer names. Use placeholder home names as
  above and keep synthetic drive roots confined to the fixtures that need them.
  - To check additional names or phrases, set `YAW_PRIVACY_DENYLIST` to the absolute path of a
    UTF-8 file outside the repository. Put one literal per line. The check trims whitespace,
    ignores blank lines and lines starting with `#`, and matches whole terms without regard
    to case in filenames and text. An explicit list also applies in CI. An unreadable or
    invalid list fails the check. Review unfamiliar names and machine details by hand.
  - The image check inspects PNG chunks and each ICO frame, rejecting text and EXIF chunks,
    malformed containers and unsupported raster formats. It does not review the pixels.
  - The hygiene check verifies local Markdown file and directory links with exact case.
    It skips anchors and external destinations. It also checks for unfinished work notes
    and tests the ignore rules with Git against private and intentionally tracked examples.
  - Run `node scripts/check.mjs public-check` separately to check current documentation,
    the license and package and app metadata. It runs outside `dev`, `gate`, CI and release
    builds. Before any visibility change, follow the [release policy](RELEASING.md#current-workflow)
    to drain private runs, prevent reruns and reuse of old revisions, remove or expire
    private previews and review drafts.

## 9. UI

The clickable mockup at `design/mockup/index.html` is the visual reference. Open it in a
browser. It runs a fake Windows desktop with a simulated clock and up to three simulated
displays, so you can watch the theme, taskbar, window and backgrounds switch. It uses fake
data and makes no network requests.

The window follows the current Windows theme, so it switches along with the desktop.

### 9.1 Layout: side by side

One window, no navigation, no tabs:

- **Schedule** (top): the status line, a **Pause ▾ / Resume** button, a 24-hour timeline with
  draggable ☼ and ☾ handles and a red "now" marker, and the two start times as text fields.
  - The status line is the snapshot's text; while paused it starts with a pause icon and the timeline is dimmed.
  - **Pause ▾** opens a flyout: *For 1 hour*, *Until the next switch*, *Until I resume* (§6.4). The arrow keys,
    Home and End move in it; Esc closes it. While paused the button is **Resume**.
  - The timeline shows the Light period on the night-blue bar, the hours every 3 h, the now marker at the
    snapshot's time (it moves with each snapshot, at least once a minute) and the handles with their times; when
    the two times would overlap they move apart, and at the ends they reach no further past the bar than a handle.
    Dragging a handle moves in 5-minute steps and stops a handle's width before the other one, so the handles never
    cross or cover each other: a drag keeps their order on the bar, so Light stays before Dark (§6.1). If the pressed
    handle can't move at all (for example two typed times close together at an end), the other one moves. Its field
    follows, and one `setSchedule` is sent on release. Pressing a handle first finishes a typed time as leaving its
    field would; one pointer drags at a time. Cancellation sends no drag change; a time already sent by that handoff
    stays sent.
  - The fields take HH:MM, H:MM, HHMM or HMM, with a colon or a dot. A time is sent on Enter or when the field
    loses focus, not while typing: a half-typed time such as 1:21 on the way to 12:15 is a valid time, and a
    schedule change may switch the theme at once. A typed time that isn't a time, equals the other start or would
    put Dark before Light (§6.1) is refused: it is marked and never sent. After Enter or leaving the field it stays
    there, marked, and the line between the fields, otherwise "Drag the handles or type a time", says why. Typing in
    that field edits it again; Esc there, typing in the other field, a drag, or a snapshot with a different schedule
    restores the shown time. A sent time shows until its reply, and the other start in the command is the one the
    card shows, so two quick edits don't undo each other.
  - The timeline is for the pointer; the two fields are the keyboard and screen-reader way to set the times.
  - The timeline is drawn as SVG with its positions as percentage attributes, so it needs no inline style under
    the CSP (§9.6).
- **Light** and **Dark** (side by side below): each theme's settings, so the two setups can be
  compared at a glance. The active theme is outlined and marked "On now".
- **Problems** show at the setting they concern (§4.5, §6.6). The schedule's show under its status line. A
  theme's show under its Background row, but the picture and folder problems show under the Picture or Folder
  field while that column shows a picture background. Start with Windows's show under its toggle. The rest are
  notices at the top of the window, which stay while the problem lasts. A problem with an action shows its button,
  such as **Open Settings**.
- **Footer:** the Start with Windows toggle, "Changes are saved automatically.", **Identify displays** (with two
  or more listed displays), **Reset all…** and **About YAW**.
  - Identify displays shows each connected listed display's number at the bottom left of its screen for about
    2.5 s: topmost, click-through windows that never take the focus; a second click replaces them. YAW reads the
    layout again for it; failures show nothing.
  - Reset all asks first ("Reset all settings?", with the defaults it restores; focus starts on Cancel, and Esc
    cancels). After the reply, the bar says "All settings are back to their defaults." (F10).
  - About shows the version and **Copy details** (F11). Copy details gives no "Copied" message, because its reply
    doesn't say whether the clipboard took the text (§4.5).
- **Notifications in the window** appear as a bar at the top, with × to close and **Undo** where it applies. No
  notification has Undo in v1; "Use the settings above again" does (§9.5). A new notification replaces the bar.
  The bar closes by itself after 9 s, but not while the pointer is over it or focus is in it.
- **Window:** opens at 1080 x 800 and can't be made smaller than 500 x 400, the size at which every
  card fits (narrower than 960 px the columns stack; the content scrolls). The content has 20 px of
  space on every side, under the title bar too, maximized included. Until the first snapshot the
  window shows only its backdrop, Mica or the current theme's window color (§4.6, §9.6);
  the cards appear with the first snapshot.

### 9.2 Theme settings

- A live preview: a mini desktop with a mini window and taskbar in that theme's colors, drawing the current
  background of the snapshot (what YAW shows or would show) with its fit and empty-space color. A picture,
  single or in a slideshow, shows its preview image (the `preview` event, §4.3). Until that arrives it
  shows the picture's folder thumbnail if there is one, and a placeholder when there is neither or the picture
  can't be decoded. Center and Tile are drawn approximately (the image doesn't carry the picture's
  size). The caption names the picture (HDR tagged) or the color, or says why there is nothing to
  show. The time range runs from the theme's start to a minute before the other start.
- **Background:** Don't change | Picture | Color. **Type:** Single | Slideshow (hidden for
  Don't change). Don't change explains that the user's own background comes back (§5.4).
- **Picture + Single:** file, Fit. **Picture + Slideshow:** folder, picture count (and HDR
  count), include subfolders, thumbnails (HDR ones badged), change every N minutes, shuffle,
  Fit. The field shows the path; Browse… asks Rust to open the dialog (`choosePicture`/`chooseFolder`).
  Thumbnails come from the `thumbnails` event, are kept per theme, and are shown while the saved folder and
  subfolder choice match them: the first six, with "+N" for the rest.
- **Empty space** (with Fit or Center): quick color choices and Custom…; Custom… also makes the color the newest
  recent color.
- **Color + Single:** palette (24 presets), recent colors and **Custom color…**; the chosen color is marked.
  **Color + Slideshow:** the list of colors (drag a color, or Ctrl+Left/Right on it, to move it; × or Delete
  removes it; keyboard focus stays on the moved color, or goes to the next one after a removal; the color on
  screen is outlined; with fewer than two it says "Add at least 2 colors"); the palette, recent colors and
  Custom color… add or remove colors (listed ones show a check); change every N minutes, shuffle.
- The window's background changes (both columns, colors included) are sent one at a time, in order, each built
  from the newest snapshot. Until the last reply arrives each column shows what was sent, so quick changes build
  on each other.
- **Switch to Light/Dark now** on the other column; **Back to schedule** on the shown theme's column during a
  manual switch, also while paused (§6.4); otherwise "On the desktop now" (disabled).

### 9.3 Custom color picker

"Custom color…" opens YAW's own picker in the platform's style, not the browser's built-in
one. On Windows 11 it follows the system's "Pick a custom color" dialog:

- a hue and saturation spectrum with a ring thumb, and a vertical swatch showing the new
  color above the current one;
- a brightness slider;
- **More** reveals Hex, Red, Green and Blue fields;
- **Done** (single color) or **Add** (slideshow), and **Cancel**. Esc cancels.

The picker opens with the theme's color, or for a slideshow with the color on screen (#3A6EA5 when there is
none). Dragging or clicking moves the thumbs; on the keyboard the arrow keys move them (on the spectrum, left
and right change the hue, up and down the saturation; Home and End take brightness to its ends). The fields
take a value 300 ms after typing stops or on release, like the number input (§9.6); Hex takes `#RRGGBB` or
`RRGGBB` in either case. A gray keeps the hue it had, and black keeps hue and saturation, so the thumbs don't
jump. Done or Add saves the color (Add appends it unless it's listed) and makes it the newest recent color: the
core keeps up to 8, newest first, each once (`addRecentColor`, §4.3), and handles it like any settings change.
Palette and recent clicks don't change the recent colors.

The CSP allows no inline styles (§9.6), so swatches and the picker draw colors with SVG fill and gradient
attributes.

Other platforms get a picker in their own style when they're added; the logic stays the same.

### 9.4 Tray

- **Tooltip:** "YAW: " and the status, such as "YAW: Dark until 08:00", plus " · 1 problem" or
  " · {n} problems" when there are problems (the count words come from the core). Before the
  engine's first report it says "YAW"; after the panic limit, "YAW stopped because of an internal
  error".
- **Icon:** follows the snapshot's "On now" theme, including manual switches and pauses: a white sun
  on yellow for Light, a gray-white crescent on deep blue for Dark. Before the first snapshot it uses
  the Windows app theme. The settings window's small title-bar and big taskbar/Alt+Tab icons switch
  with the tray on the main thread. A problem adds the existing red warning dot in the lower-right
  corner; after YAW stops, the last logo stays with the dot. Icons use dedicated sizes selected at
  system DPI; Windows rescales them on other monitor scales or after a scale change.
  The exe, shortcuts, Settings > Apps, installer, uninstaller and notifications keep the fixed split-circle
  icon with a small sun in its yellow half and a crescent in its blue half, selected by one generator
  parameter. Notification identity registration is unchanged.
- **Click** opens settings; after YAW stopped it opens the menu instead.
- **Right-click** opens the menu:

```
YAW
Dark until 08:00
──────────────────────────
Switch to Light now
Next background
Pause                    ▸ For 1 hour / Until the next switch / Until I resume
                           (Resume while paused)
──────────────────────────
Open settings…
Exit
```

- "Switch to … now" names the theme that isn't shown. **Next background** is available only when
  the shown theme's background is a picture or color slideshow.
- The menu sends the window's commands (§4.3): each becomes the same engine message through
  `contract::request` and goes into the engine's inbox without waiting for a reply.
- After 3 internal errors in 10 minutes (§4.5) the menu shows only the stopped text, **Restart
  YAW** and **Exit**. Restart YAW starts YAW again as a new process, with a fresh count.
- **Notifications** (§4.5): one Windows notification per new problem, titled "YAW", with the
  problem's text; clicking it opens settings. Windows shows a desktop app's notifications only
  under an app identity registered with it, so at every start, before its first notification, YAW
  registers its identifier for the current user with the name "YAW" and its icon (§4.4). Windows
  keeps the name and icon it knew at an identity's first notification, so this comes first; where
  the identity already notified unregistered, Windows goes on showing the identifier as the
  heading, without the icon. A build run from Cargo's `target\debug` or `target\release` folder
  registers nothing and notifies under PowerShell's identity, and so does a YAW that could not
  register its name and icon (README, "Windows limits").
- The engine thread never waits for the tray: it posts each change to the main thread, which
  updates the tooltip, icon and menu only where they differ from what is shown.

### 9.5 Displays list (M4)

With two or more listed displays, or a listed display with own settings for either theme (so a single display's
own settings stay reachable), each theme column ends with a **Displays** list:

- one row per listed display, in number order: a small preview of what it shows in the display's shape, its
  number and name ("Display 3" without a name), and a status line, with " · not connected" for a display that
  isn't connected (dimmed);
- a display that uses the column's settings is a grayed row ("Uses the settings above") with
  a **Customize** button; after its reply the row expands;
- a customized display is a normal row with a summary ("Own: HDR folder, every 1 min,
  Fill"); it starts collapsed and expands to its own settings, which end with **Use the
  settings above again**; after its reply the row collapses and the bar says "Display 2 uses the shared Light
  settings again." with **Undo**, which reopens the row;
- the spread line (*the same / different pictures or colors*) sits at the top of the list while the column shows
  a slideshow on two or more connected displays that use it; while Span works (§5.3) it is grayed out and can't be
  changed, with "Span shows one picture across all displays." under it, and it keeps the saved choice, which
  applies again when Span stops;
- a display's problems show at its row: under its head, or, expanded, under its own Background row and path field;
  problems of displays that aren't listed stay in the column;
- while no connected display uses the column's settings, the column shows "Not used now" ("Every display has its
  own Light settings below. These apply to displays you connect later."), its rows are dimmed and locked (no clicks,
  no focus; screen readers read them as unavailable), and its problems show above them. The rows unlock as soon as a
  connected display uses the column's settings again: a display connected later, or one set back with "Use the
  settings above again";
- Span needs every connected display to use the column's settings: while a connected display has own settings,
  the column's Span is disabled, with the reason under it in the open list, and a saved Span stays "Span" in the
  closed box with a note that it shows as Fill; a display's own fit never offers Span (its list says why), and
  Customize copies a shared Span as Fill;
- where a display's own fit or empty-space color can't apply to HDR pictures, its settings
  show a note (§5.3);
- Reset all adds " Displays lose their own settings." while a display has own settings.

With one listed display and no own settings there is no list, and the window is the single-display one.

### 9.6 Style and controls

The window's look is a style layer in `ui/src/style/`, so other platforms can get their own later. Windows 11 is
the first:

- **Colors:** the mockup's tokens, each with a light and a dark value. The window follows the Windows app theme
  through the webview's color scheme, so it switches along with the desktop. A preview can force one theme on its
  part of the window. A dropdown's open list is opaque (the mockup's menu color without its transparency, as the
  window draws no blur behind it).
- **Type and spacing:** Segoe UI Variable (Text for body text, Display for headings), 14 px body text, and the
  mockup's sizes, spacing and corners. Buttons, switches, segmented controls and dropdowns show a focus ring when
  used from the keyboard; number fields show an accent bottom border. There is no animation when Windows asks for
  reduced motion.
- **Window background:** the native window opens in #F3F3F3 light / #202020 dark. From Windows 11 22H2,
  build 22621, YAW requests Mica through a checked Windows call. Only success clears the native and WebView2
  backgrounds; the settings page is transparent. An older or unknown build, or a refused attempt, keeps the
  solid window following the theme. Windows may draw Mica's own solid material when inactive or transparency
  effects are disabled. Browser mode paints the solid color.
- **No inline styles:** the CSP allows only YAW's own style sheets (§4.6), so state shows through classes and
  attributes.
- **Columns:** Light and Dark stand side by side; in a window narrower than 960 px they stack.

The base controls in `ui/src/controls/` are YAW's own: button, toggle switch, segmented control, dropdown (YAW's
own list, not the browser's), number input, dialog, info bar and the line icons. Each shows the value it is given,
which comes from the snapshot, and reports what the user chose; only a dropdown's open list and a number input's
draft are their own.

- **Segmented control:** a group of radio buttons; the arrow keys move the choice.
- **Dropdown:** Enter, Space, Alt+Down or an arrow key opens the list at the selected option; the arrow keys, Home
  and End move over the options that can be chosen; Enter or Space chooses; Esc, Tab or a click outside closes the
  list without a change. An option that can't be chosen may carry a short reason, shown on a line under its label in
  the open list, which is at most 280 px wide; the closed box shows only the chosen option's label. A disabled
  dropdown takes no focus and doesn't open.
- **Number input** (the editing feel of §4.3): while the user types, the field keeps the typed text as a draft,
  and snapshots don't overwrite it. 300 ms after typing stops, or on release (Enter, or focus leaving the field),
  a valid changed value is sent once, compared with the value shown at the start of the edit until the first
  send, and with the last value sent afterwards. Returning to the starting value after sending another value
  sends it too. Text that isn't a whole number in range is marked and never sent. Release or Esc drops the typed
  draft; a value already sent stays sent. While its latest reply is pending the field shows the last value sent,
  then shows the current snapshot value. Repeated release or Esc while waiting changes nothing. Up and Down step
  by 1 within the range.
- **Dialog:** a modal window with a title, its content and two buttons: the accent action and Cancel or Close.
  Esc, the second button or the dialog closing by itself dismiss it, once. Focus starts on the first control, or
  on the second button where the dialog asks for it, and goes back where it was when the dialog goes. The color
  picker (§9.3), Reset all and About (§9.1) use it.
- **Info bar:** an info or warning icon in the accent or warning color, the text, its buttons and, for a notice,
  × to close it. The window's own problems and its notification bar (§9.1) use it.
- **Line icons:** one 16-unit grid with 1.25 strokes in the text color, all in `controls/icons.tsx`.

Browser mode shows the button, toggle switch, segmented control, dropdown and number input on one page,
`browser.html?page=controls`, and the dialog and info bar on the color and window pages, for the visual check
(§4.7).

## 10. User flows

1. **First run:** install, and settings opens with the defaults (§7). The user sets times
   and backgrounds; changes save automatically. YAW registers itself to start with Windows.
2. **Every day:** YAW runs silently in the tray, switches at the scheduled times and runs the
   active theme's slideshow. It starts again after every restart.
3. **Editing:** open settings from the tray or Start menu and change something. It saves
   and applies immediately.
4. **Temporary change:** switch or pause from the tray menu (§9.4) or the settings window.
   A manual switch lasts until the next scheduled switch; a pause lasts as long as chosen.
5. **Stop:** tray → Exit stops YAW until the next sign-in.
6. **One display differs (M4):** in the Light column's Displays list, Customize the OLED,
   choose its own folder and interval. Its Dark settings stay shared.

## 11. Risks to test first

These get a small Rust prototype (`yaw-windows/examples/`) before the Windows layer is built:

1. **Theme refresh:** check that the registry change plus `WM_SETTINGCHANGE` fully refreshes
   the taskbar, Start and Explorer on current Windows 11 builds. Fallback: apply a
   generated `.theme` file.

   **Result (2026-11-13, Windows 11 26H2, build 26300, two displays; command
   `examples/theme.rs`):** in both directions the taskbar, Start, Explorer, Settings and the
   open apps switched fully, with no flicker and nothing left in the old theme. The broadcast
   returned in about 0.3 s. YAW keeps the registry values plus `WM_SETTINGCHANGE` (§5.1); the
   `.theme` fallback is dropped.
2. **Virtual desktops:** check whether `IDesktopWallpaper.SetWallpaper` affects every
   Windows 11 virtual desktop or only the current one. If only the current one, covering all
   needs an undocumented interface that changes between Windows builds: a decision to make.

   **Result (2026-11-13, same PC, command `examples/wallpaper.rs`):** only the current one.
   Windows keeps a background per virtual desktop (in the registry under
   `Explorer\VirtualDesktops\Desktops\{id}`), and a new desktop starts with a copy of the
   current desktop's background. Three cases, each picture set from desktop 1:

   | Before | Other desktops |
   |---|---|
   | Windows' own slideshow on, desktops 2 and 3 new | followed |
   | Slideshow off (the call above turned it off) | kept their background |
   | Slideshow off, desktop 4 new | kept the copy it was created with |

   Only the first case reached other desktops, and it depends on Windows' slideshow, which
   YAW always turns off (§5.2). So in practice YAW changes the current desktop only.

   **Decided (2026-11-13): A, the current desktop only.** The options were:
   - **A. The current desktop only.** Documented API; nothing new to build. Other desktops
     keep the background they had; the README says so.
   - **B. Re-apply after a desktop switch.** Still the documented API, plus watching the
     registry value that names the current desktop (a documented watch on an undocumented
     value). Every desktop ends up with YAW's background, but each switch can show the old one
     for a moment. Not tested.
   - **C. The undocumented virtual-desktop interface** (`IVirtualDesktopManagerInternal`),
     which sets every desktop at once. Its interface IDs change between Windows builds, so a
     Windows update could break YAW.

   Also seen:
   - `SetWallpaper` turns Windows' slideshow off (part of item 3).
   - The change is asynchronous: reading the background right after the call can still
     return the previous picture for a moment. Comparisons with the last applied background
     (§5.4) must allow for this.
   - Every `SetWallpaper` adds the picture to the "Recent images" list in Settings (five
     entries), pushing out the user's own. A YAW slideshow fills that list. **Decision
     (2026-11-22):** YAW leaves the list as Windows keeps it. Putting the user's entries back
     would mean writing the undocumented values `BackgroundHistoryPath0` to `4` (under
     `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Wallpapers`) after every change,
     and a Windows update could change or ignore them. The README says that YAW's pictures
     show there; the user's own pictures can still be chosen again with Browse in Settings.
   - Windows' slideshow can be read (folder, shuffle, interval) and turned back on through
     `IDesktopWallpaper` (`GetSlideshow`, `SetSlideshow`, `SetSlideshowOptions`). The test
     restored the maintainer's own slideshow this way, which the snapshot restore (§5.4)
     needs.
3. **Solid color:** check that it persists across sign-out, and that Windows' built-in
   slideshow and Windows Spotlight are reliably turned off.

   **Result (2026-11-13, same PC, command `examples/wallpaper.rs`):** the color persists,
   and setting it turns both off.
   - Windows' slideshow on, then `SetWallpaper(null, "")` and `SetBackgroundColor`: the
     slideshow stopped at once (`GetStatus` without the slideshow bit), and no picture came
     back in the next 75 seconds.
   - Windows Spotlight on (chosen in Settings), then the same calls: Spotlight turned off at
     once, and so did its setting (`DesktopSpotlight\Settings\EnabledState` in the registry).
   - After a restart, which includes signing out, the color was still on both displays, and
     neither the slideshow nor Spotlight came back. Settings showed "Solid color" with that
     color.
   - The registry value `Explorer\Wallpapers\BackgroundType` (1 color, 2 slideshow, 3
     Spotlight) kept its old value until Settings was opened. It's a copy that Settings
     refreshes, not the state; YAW doesn't read it.
   - `IDesktopWallpaper` doesn't report Spotlight: with Spotlight on, `GetStatus` shows no
     slideshow, and `GetWallpaper` returns Spotlight's current picture, a file under
     `C:\Windows\SystemApps\...\DesktopSpotlight\Assets\Images\`. Only the undocumented
     `EnabledState` value says that Spotlight is on.
   - No documented way to turn Spotlight on was found; Settings is the only one. This
     affects restoring a snapshot that had Spotlight on (§5.4).

   **Decided (2026-11-13): A.** YAW reads Spotlight's setting only to detect it. A restore
   that would need Spotlight shows the saved color and a problem with a button to Settings
   (§5.4). The other option was to turn Spotlight on through the undocumented registry value
   or interface, which a Windows update could break, like option C in item 2.
4. **Several displays:** a picture per display; a solid color on one display next to a
   picture on another; whether display IDs survive sleep, docking and reconnecting; HDR
   `.jxr` per display; how all of this interacts with virtual desktops.

   **Result (2026-11-13, same PC: two 3840×2160 displays, the left an OLED with HDR on; no
   dock):**

   | Case | Result |
   |---|---|
   | A picture per display, `SetWallpaper(monitorId, path)` | Works. |
   | A color on one display, a picture on the other | Not possible through Windows. Clearing one display's picture (`SetWallpaper(monitorId, "")`) brings back an older picture Windows remembers for that display, not the color. Clearing all shows the color everywhere, but a picture set on one display then brings the remembered picture back on the other. A solid-color picture file works, so YAW draws one (§5.3). |
   | An HDR `.jxr` on the HDR display, a normal picture on the other | Works. Levels above SDR white showed brighter than a white window, so Windows shows the picture as HDR rather than converting it to SDR. Tested with a synthetic scRGB JPEG XR file. |
   | Display IDs (`GetMonitorDevicePathAt`) after sleep and after a restart | Unchanged, in the same order. |
   | A monitor switched off and on with its power button | It stayed in Windows' display list; nothing changed. |
   | Docking, unplugging and plugging back in | Not tested (no dock on this PC). |
   | Per-display pictures and virtual desktops | They don't survive a desktop switch. Windows keeps one picture per desktop and shows it on every display after a switch. A picture set on one display doesn't become the desktop's own background; a picture set on all displays does. |

   For M4 (§5.3): a color next to pictures is always drawn; `.jxr` pictures can be set per
   display as they are; and a virtual desktop switch replaces per-display backgrounds until
   YAW applies them again.

5. **EXIF orientation:** check whether the desktop follows a picture's EXIF orientation tag.

   **Result (2026-11-17, command `examples/wallpaper.rs`, Fit):** a generated landscape JPEG with
   Orientation 6 (rotate 90° clockwise) showed as a portrait picture, turned clockwise. So the
   desktop follows the tag. YAW's thumbnails and preview images apply it too: all eight values,
   wherever WIC reports `System.Photo.Orientation`. Only JPEG was checked on the desktop.

WebView2 is the lowest-risk webview of the three desktop platforms, and Windows 11 already
includes it.

## 12. Out of scope for v1

Sunrise/sunset schedule, lock screen images, accent color, keyboard shortcuts, pausing on
battery saver, localization, other platforms. Per-display backgrounds are planned after
v0.1 (M4).

## 13. Before a public release

- YAW uses the [MIT License](../LICENSE).
- Before tagging, confirm distribution rights and review the [bundled notices and source](RELEASING.md#third-party-notices-and-source)
  for both architectures. Retain matching source and verify recipient access to option-ext
  and the NSIS LZMA module. Check the delivered files again on both final installers.
- Restrict release tags to the maintainer and the reviewed, tested commit on `main`.
  Verify both unsigned draft installers against `SHA256SUMS.txt` and GitHub build provenance
  for that tag, commit and workflow. Verify installed bytes, install, upgrade and uninstall
  on native Windows 11 x64 and ARM64. Document SmartScreen and Smart App Control behavior.
- The maintainer reviews the draft and publishes manually through GitHub Releases following
  the [release policy](RELEASING.md). Authenticode remains optional future work.
  Update discovery stays outside YAW (§8).
- Review the repo history against §8.
- Verify that branch protection on `main` requires **CI gate** to pass and blocks force
  pushes and deletion.
- Review the README's "Windows limits" list against this document, including that YAW
  changes the background of the current virtual desktop only (§5.2) and, from M4, that
  per-display backgrounds last only until the next virtual desktop switch (§5.3).

## Decision log

| Date | Decision |
|---|---|
| 2026-11-12 | The schedule is two start times, not two independent intervals. |
| 2026-11-12 | Apps and system mode always switch together; no per-part toggle. |
| 2026-11-12 | Each theme can choose "Don't change" to leave the background alone. |
| 2026-11-12 | Private first, public-ready: no logs, no telemetry, no secrets, no machine info. |
| 2026-11-12 | Windows 11 only for now; the core stays portable for later platforms. |
| 2026-11-12 | Named YAW (Yet Another Wallpaper), replacing the working name, which was too close to the band "Bee Gees". Code uses `Yaw`. |
| 2026-11-12 | YAW runs its own slideshow engine instead of Windows' built-in slideshow. |
| 2026-11-12 | Chose a Rust core, Tauri 2 and SolidJS/TypeScript for a small tray app with a portable core. This replaces the earlier C#/WinUI 3 plan. |
| 2026-11-12 | One process (tray + core); the settings window is created on demand and destroyed on close. |
| 2026-11-12 | The webview gets no general permissions; everything goes through typed Rust commands. Strict Content Security Policy. |
| 2026-11-12 | No heavy machinery: autostart through `tauri-plugin-autostart` is the only persistence mechanism. |
| 2026-11-12 | The UI is approved through a clickable mockup before implementation. |
| 2026-11-12 | Layout: side by side (one window, schedule on top, Light and Dark next to each other). The pages layout is dropped. |
| 2026-11-12 | "Don't change" restores the user's own background (snapshot before YAW's first change) instead of keeping whatever the other theme set. |
| 2026-11-12 | Pause freezes everything (theme, background, slideshows). The "Automatic switching" toggle is merged into Pause. Pause options: for 1 hour, until the next switch, until I resume. |
| 2026-11-12 | Custom color uses YAW's own picker in the platform's style (Windows 11 first), not the browser's built-in picker. |
| 2026-11-13 | Three crates: `yaw-core` (model, rules, engine, interfaces), `yaw-windows` (Windows code), `yaw` in `src-tauri` (shell). Replaces the `src-tauri/src/platform/windows` module. |
| 2026-11-13 | The engine lives in the core and works through interfaces; the core has no I/O, clock, threads or randomness of its own, enforced by a dependency allowlist and a clippy ban list. |
| 2026-11-13 | Date and time with jiff; the shell passes "now" into the core. |
| 2026-11-13 | One engine thread owns all state; everything else sends it messages. State is saved on every change, nothing on exit. |
| 2026-11-13 | The user's manual changes win until the next scheduled change: the engine compares the desired state with what it last applied, not with the screen. |
| 2026-11-13 | A safety re-check runs at least once a minute. Slideshows pause while the session is locked. |
| 2026-11-13 | One Tauri command plus a full snapshot for every reply and update; the tray uses the same commands; the UI only displays state and never sends file paths. |
| 2026-11-13 | Contract types generated with ts-rs and committed; CI checks they are current. Rust writes snapshot fixtures for the UI's browser mode. |
| 2026-11-13 | Everything on disk lives in `%LocalAppData%\Yaw\`, including WebView2's folder, with the webview in InPrivate mode. |
| 2026-11-13 | Broken config is set aside as `config.broken.json`; invalid single values fall back to their defaults; versioned files with migrations and a sample per released version. |
| 2026-11-13 | Hand edits of `config.json` are picked up within a minute. |
| 2026-11-13 | Empty space color (per theme) and Reset all are part of v1. |
| 2026-11-13 | Per-display backgrounds come after v0.1 (M4); the architecture is display-aware from day one, and the snapshot of the user's own background is per display already in v1. |
| 2026-11-13 | Customizing a display is per theme. Shared slideshows offer "the same / different on each display". |
| 2026-11-13 | Where Windows can't apply a display's own fit or color natively, YAW draws one file per display; HDR pictures are never redrawn, and the UI says so. `.jxr` is supported on 24H2+. |
| 2026-11-13 | Displays are identified by a one-way hash of the monitor path plus the model name; the privacy rule is reworded accordingly. |
| 2026-11-13 | No display tabs: each theme column ends with a Displays list (grayed rows with Customize; customized rows collapsed by default). Resetting a display is per theme. |
| 2026-11-13 | Problems are state, shown at their setting and in the tray, with one notification when they first appear. Short-lived failures are retried quietly. |
| 2026-11-13 | Panics are banned by lints, recovered per message by rebuilding the engine from disk, and stop YAW safely after 3 in 10 minutes. Copy details in About replaces logs. |
| 2026-11-13 | The webview gets exactly one command and two events; strict CSP; no navigation, no native file drop, DevTools only in debug builds. |
| 2026-11-13 | Images are decoded only by Windows (WIC); no network is enforced by dependency bans and an acceptance check; supply-chain checks in CI. |
| 2026-11-13 | Test tiers with opt-in desktop tests; the guardrail checks of §4.7 in CI; Biome for TypeScript; `yaw-core` coverage floor of 90% and mutation testing at milestones; visual checks via headless screenshots instead of pixel diffs. |
| 2026-11-13 | Risk test 1: the theme switches through the two registry values plus `WM_SETTINGCHANGE`; the `.theme` file fallback is dropped. |
| 2026-11-13 | Risk test 2: YAW sets the background of the current virtual desktop only, through the documented `IDesktopWallpaper`; no undocumented virtual-desktop interface. YAW's pictures filling Settings' "Recent images" list is accepted for v1. |
| 2026-11-13 | Pure interfaces use SystemTheme, small confirmed wallpaper calls with OwnBackground snapshots, unfiltered folder queries and named Store files. Typed failure kind/cause leaves policy in the core; testing-only shared model fakes record calls and script failures. Path filesystem queries are banned in the core. |
| 2026-11-13 | Schedule switches follow the local wall clock: a start time skipped by daylight saving switches at the jump, a repeated one only the first time; the rules keep no state, so time-zone changes apply at the next check. |
| 2026-11-13 | The user's own background: a display shows YAW's background if it shows one YAW last applied (the picture, or no picture and the color); every other display's background is the user's. The snapshot is taken before YAW first shows a background of its own and then updated display by display from the user's backgrounds on screen, so a newly connected display's own picture is saved before YAW first changes it. "Don't change" with no snapshot leaves the desktop alone; a display the snapshot doesn't know gets the picture all saved displays share, or the saved color. |
| 2026-11-13 | Risk test 3: a solid color persists across sign-out and restart, and setting a picture or a color turns Windows' slideshow and Spotlight off. YAW detects Spotlight by reading its undocumented setting, never writing it; a restore that would need Spotlight shows the saved color and a problem with a button to Settings. |
| 2026-11-13 | Risk test 4: a color next to pictures on other displays is drawn as a solid picture, because Windows can't show it; `.jxr` pictures are set per display as they are and show as HDR; per-display backgrounds last only until a virtual desktop switch, a known limitation. |
| 2026-11-13 | Manual control: a manual switch and an "until the next switch" pause end at the schedule's first switch after the moment they were made, worked out again with the current schedule and time zone; a 1-hour pause ends at a fixed moment. Switching to the scheduled theme cancels a manual switch, which is what "Back to schedule" does. While paused, a switch is stored and applied once; pause and resume do not reset its end. |
| 2026-11-13 | Each problem comes from one check: short-lived failures show at the third in a row, lasting failures and what YAW finds itself at once; a success clears only that check's problem; one notification per appearance. All problem texts live in the core (§6.6). |
| 2026-11-13 | Slideshows: an item shows for N minutes from when it was shown, and a slideshow then moves exactly one step however long it was asleep, locked, off or inactive; a theme becoming active shows the last item if its time isn't up, otherwise the next. In order, pictures sort by path ignoring case with numbers in numeric order; colors keep the list's order. Shuffle rounds come from a random generator passed in by the shell and never start with the item on screen; a round ends only when it runs out or a step is taken in order; folder and list changes count from the next step, new items from the next round. |
| 2026-11-13 | Folder scans skip links and junctions, hidden and system entries and subfolders they can't read, and go at most 8 subfolders deep; the chosen folder is always read, and no extension filtering is done there. `PictureFolder::check` reports a picture's format from its content through WIC, reading only the header, so a picture can still fail when applied; JPEG XR counts as HDR without measuring the pixels. Thumbnails are PNG, made by WIC in memory, fitted without enlarging and without EXIF orientation. WebP works only where Windows has its WebP decoder. |
| 2026-11-13 | A restore whose snapshot had Windows Spotlight on shows the saved color with no picture on every restored display and starts no rotation; the snapshot still records Spotlight. The core records SpotlightWasOn, or OwnPictureMissing for missing saved pictures, at each restored display's background setting, and clears them when no display using that setting is in "Don't change" any more. |
| 2026-11-14 | The core engine persists snapshots and unfinished displays before wallpaper changes, completes displays individually, and recovers missing own pictures only on the exact saved color fallback. Empty selections stay without a problem. Store failures show FilesNotAccessible, defer unread work and retry writes or set-aside without overwriting unread files; own writes use a bounded stamp acknowledgement. Problems publish once per check and selection changes end their old appearances. Slideshows share one scan per message, check every chosen picture and skip lasting picture refusals immediately; explicit Next also steps the last-applied theme's slideshow while paused. Saved markers are normalized on initialization. First runs suppress StateReset; recovered panics show one notice, and the third panic younger than ten minutes stops changes. |
| 2026-11-14 | Storage errors, including serialization, share one notice and count once per failing message, with lasting errors taking precedence. It clears only on a clean message with both files read and no pending save or set-aside. Next background works during a pause using the on-screen theme's current slideshow settings, restarts its timer and preserves the theme, pause and active manual rule; automatic movement still waits for resume. |
| 2026-11-14 | The pure UI contract routes path-free commands and projects read-only per-theme snapshots with evaluated status text and scan-derived counts. Core integration tests regenerate committed TypeScript and browser fixtures; shell wiring and displays follow separately. |
| 2026-11-14 | The theme adapter leaves completed writes in place on failure and lets the engine retry; its scratch constructor stays beneath HKCU\Software\YawTest without broadcasting. Desktop tests use ignored per-area targets and run only on request with the maintainer present. |
| 2026-11-14 | Windows wallpaper calls confirm native read-back for up to five seconds. Slideshow snapshots retain every selected shell item. Own restores use pictures throughout the connected group or color throughout; missing pictures recover together, user changes defer destructive work, and every group target is persisted unfinished until all calls succeed. |
| 2026-11-14 | System events use a hidden top-level window on their own thread and a nonblocking shell sink. Startup requires a known initial lock state; existing engine messages map wake, lock, unlock/logon, clock and display notifications. An owned event stops the worker independently of message posting. The shell retries failed startup and restarts ended workers. Repeats are harmless; the minute check does not reconstruct lock state or bypass jiff's system-zone cache. |
| 2026-11-15 | Read the Windows build through RtlGetVersion and report HDR wallpaper support from build 26100 (Windows 11 24H2). All six fits are available on every supported Windows build, so the capability report has no fit field. |
| 2026-11-15 | Browser mode is a second page built only on request. Its fake backend records commands and answers with the fixture unchanged. The screenshot script serves it with the app's CSP, checks each fixture's texts and screenshots every fixture in light and dark with headless Edge. |
| 2026-11-15 | The Windows 11 style layer keeps the mockup's color tokens as light and dark pairs that follow the system theme, with no inline styles under the CSP. The base controls are YAW's own, the dropdown included. A number input sends a valid value 300 ms after typing stops or on release, and never an invalid one. |
| 2026-11-15 | The shell owns the engine on an explicit COM worker with one inbox, bounded timer and independent event-source retry cadence. File replacements flush and close a named temporary file before rename. Panic recovery rebuilds from disk, restores remembered lock state after the restart check and stops after the third retained panic; reporting is inside the unwind boundary. |
| 2026-11-15 | Start with Windows is YAW's own value `YAW` in `HKCU\…\Run` (the quoted path of `yaw.exe`), which the engine sets through the `Autostart` interface at every start and on every change, instead of `tauri-plugin-autostart`: the plugin can write a machine-wide entry when elevated, doesn't quote the path and turns Windows' own startup switch back on. Single instance uses `tauri-plugin-single-instance`: a second start hands over to the running YAW and exits before the setup. |
| 2026-11-15 | The tray is built from each engine report: tooltip, warning dot and menu come from the snapshot, and its commands are the window's, routed through `contract::request` into the inbox. The engine thread only posts tray changes and notifications to the main thread. The runner takes notifications after each report with the window's state at that moment. Notifications use `tauri-winrt-notification`, the crate Tauri's notification plugin uses on Windows, instead of the plugin and its 46 crates; a build in Cargo's target folder notifies as PowerShell, as the plugin does. Restart YAW restarts the process. |
| 2026-11-15 | The window reaches Rust through one async `send` command, routed on the engine thread against the current config, whose reply is the full snapshot after it. The `snapshot` event goes only to the open settings window. The window is created on open and destroyed on close, so no WebView2 process runs while it is closed. The Rust-only requests (dialogs, clipboard, Windows Settings) and the thumbnails payload are deferred. |
| 2026-11-16 | Windows' WebP decoder has three states (works, missing, installed but failing to start), asked through WIC and kept in the snapshot's capabilities. While it doesn't work, YAW leaves WebP pictures out by extension, counts them in their own problem whose text says how to get WebP Image Extensions from the Microsoft Store (no button for now), and doesn't apply a WebP single picture; it installs nothing and opens no connection. It asks Windows again while WebP pictures are involved, so the problem clears within about a minute after the user installs or repairs the decoder (maintainer decision). |
| 2026-11-16 | The user's own background: once a snapshot exists, a picture YAW's settings can show (either theme's picture, or any file inside either theme's slideshow folder, whatever source the theme uses now) counts as YAW's and is never saved as the user's, so a YAW picture still showing on another virtual desktop doesn't replace the user's saved background. A user who sets one of these pictures by hand isn't noticed. The first snapshot takes the screen as it is, so a wallpaper that lies in the folder chosen for YAW is kept (maintainer decision). |
| 2026-11-16 | The schedule card sends a typed start time on Enter or when the field loses focus, never while typing, and a dragged one on release; each send carries the other start as the card shows it, and pressing a handle first finishes a typed time. The timeline is SVG with percentage attributes, so it needs no inline styles. |
| 2026-11-16 | Colors (§9.2, §9.3): a color chosen in the custom picker becomes the newest recent color through a new command, `addRecentColor`; the core keeps 8, newest first, each once. Palette clicks don't count. Color changes go out one at a time, in order. Swatches and the picker draw colors as SVG fills, since the CSP allows no inline styles. |
| 2026-11-16 | The settings window's WebView2 opens no connection of its own: its browser arguments turn off Edge's experimentation service, component updates, proxy auto-detection and the OneAuth sign-in library, and make every host name but localhost unknown; they replace wry's defaults and keep its three disabled features. A test opens the window twice in one WebView2 folder and fails on any TCP connection or lasting UDP socket; a milestone check covers minutes. What remains: a sub-millisecond IPv6 reachability socket that sends nothing, and WebView2's crash reports under Windows' diagnostic data settings. |
| 2026-11-16 | Native requests use owned STA dialogs outside the engine, one per app, and chosen paths reconcile hand edits. Handler-time enqueueing and per-request replies preserve command order; unique exact-integer snapshot revisions prevent backend rollback. Report-owned thumbnail demand uses bounded workers, current-call reservations and window-lifetime invalidation. |
| 2026-11-16 | Theme columns (§9.2): all background changes of the window, colors included, go through one write queue. The preview shows a picture only from the folder thumbnails, with a placeholder until a preview of the current picture exists. Back to schedule is offered while paused. |
| 2026-11-16 | Schedule timeline: a dragged handle stops a handle's width (32 px, in whole 5-minute steps) before the other one, so the handles never cross or cover each other; any order can still be typed (§6.1). If the pressed handle can't move, the other one is dragged. The two time labels move apart when they would overlap, and at the ends they reach no further past the bar than a handle. |
| 2026-11-16 | The settings window (§4.6, §9.1): the window and its WebView2 get the window color of the Windows app theme (`AppsUseLightTheme`, which the page's color scheme follows) when they are created and again when the theme changes, so no white or dark frame shows while WebView2 starts and the page loads; the page itself shows nothing until the first snapshot. Showing the window only once the page is ready was not chosen: nothing would appear for the whole start after the click. The window can't be made smaller than 500 x 400, where every card fits. The native title bar stays, so the content has its own 20 px space at the top, as at the other sides. WebView2 draws with Windows' software renderer (`--disable-gpu`): loading the graphics driver into a new GPU process delayed the page's first content by about 0.2 s in measurements on 2026-11-23. WebView2 isn't kept running between opens (maintainer decision, confirmed 2026-11-24), which would save about 0.3 s per reopen for about 70 MB of private working set while the window is closed. When the Mica effect comes (§9.6), the native background becomes transparent with the page's, and Mica is checked with software drawing. |
| 2026-11-17 | Schedule: Light starts before Dark (§6.1), so the Light period never runs past midnight; this replaces "any order can still be typed" of the 2026-11-16 timeline row. A config.json with Dark first loads like one with equal start times: YAW uses 07:00 and 19:00 and shows DarkBeforeLight until the schedule is fixed; the file isn't rewritten and its version stays. `setSchedule` refuses Dark first; the window refuses such a typed time, and a drag can't make one. A refused typed time stays in its field, marked, and the line between the fields says why (maintainer decision). |
| 2026-11-17 | The preview shows each theme's current picture, single or slideshow, from a new `preview` event (`PreviewImage`: theme, display path, nullable PNG data URL). The thumbnail workers make it in a 416-pixel box, with one current-picture worker per theme beside the folder worker. A folder thumbnail of the same picture stands in until it arrives. No path comes from the UI. |
| 2026-11-17 | The desktop follows a picture's EXIF orientation (§11 item 5), so thumbnails and preview images apply it too: all eight values as WIC reports them, fitted on the displayed size. This replaces "without EXIF orientation" in the 2026-11-13 row. |
| 2026-11-17 | Problems in the settings window (§9.1) show at their setting by the problem's place. A theme's picture and folder problems show at the Picture or Folder field while the column shows a picture background, and otherwise under Background, so the field and its problem agree while a change is being sent. The notification bar closes after 9 s, unless the pointer or focus is on it. Reset all's dialog opens with focus on Cancel. |
| 2026-11-17 | No notification offers Undo in v1 (maintainer decision). The mockup's only Undo is M4's "Use the settings above again". Reset all has its confirmation, and undoing it would need a new command: the reset clears picture and folder paths, which the window never sends. The bar keeps an Undo slot for M4. |
| 2026-11-17 | Copy details shows no "Copied" message (maintainer decision). Its reply is the same snapshot whether or not the clipboard took the text (§4.5), so such a message could be false. About says what Copy details copies. |
| 2026-11-18 | Windows stores a notification sent under an app identity it doesn't know but never shows it, so a YAW outside Cargo's target folder showed none. At every start such a YAW registers its identifier for the current user (`HKCU\Software\Classes\AppUserModelId`: name and icon), as unpackaged apps do, before its first notification. Windows keeps what it knew at an identity's first notification (seen within one sign-in; a restart was not tested), so the name and icon are registered together or not at all, and a run that can't do both notifies as PowerShell. YAW keeps a copy of its icon as `icon.png` in its folder for this. No COM activator: a notification clicked after YAW has exited does nothing. |
| 2026-11-22 | A panic in a thumbnail or preview job no longer leaves its worker's slot busy until YAW restarts: each job runs inside the worker's unwind boundary, so the failed job publishes nothing and is not retried, its payload is forgotten (§4.5), and the slot takes its next job. It is not an engine panic: no rebuild, no count toward the stop, nothing shown. |
| 2026-11-22 | The settings window uses a checked system backdrop call and full-client frame extension for Mica, since Tauri's effects hide application failure. Only success clears the native and WebView2 backgrounds; older or unknown builds and refused attempts preserve the 2026-11-16 solid fallback and its theme updates. The page is transparent in settings and solid in browser mode. Real compositing with the current WebView2 runtime and software drawing remains a manual verification item. |
| 2026-11-22 | Settings' "Recent images" list (§11 item 2): YAW leaves it as Windows keeps it, so YAW's pictures show there and can push out the user's own. YAW doesn't restore the user's entries through the undocumented `BackgroundHistoryPath0-4` values, which a Windows update could change or ignore; the README's Windows limits say so. This replaces "accepted for v1" in the 2026-11-13 risk test 2 row (maintainer decision). |
| 2026-11-22 | After YAW restores the user's Windows slideshow, it advances the slideshow once on every connected display, by monitor ID (maintainer decision), so no display keeps the picture it had (the saved one, the saved color or YAW's) until the slideshow's next change, which can be a day away. This skips one picture on each display. Advancing is best effort and never fails the restore: the slideshow is already running and confirmed, and a display whose advance fails changes at its next change. |
| 2026-11-22 | The installer is Tauri's NSIS per-user installer with one hooks file, using Tauri's default folder, which is YAW's own folder. The uninstaller removes the start-with-Windows value and the notification identity, and YAW's folder only when "Delete the application data" is ticked, because Tauri's GUI upgrade runs the old uninstaller without update mode. The installer downloads nothing. |
| 2026-11-23 | The tray and settings window icons follow the snapshot badge theme, including manual and paused states; startup uses the Windows app theme. Dedicated small and big pictures are installed together on the main thread, and stopped keeps the last logo with its warning dot. Fixed places (exe, shortcuts, Settings > Apps, installer, uninstaller and notifications) use the split circle. Icon selection uses system DPI; Windows rescales at other scales. |
| 2026-11-23 | Version tags on main build x64 and ARM64 per-user installers into a draft release for maintainer review; manual runs produce workflow artifacts only. Only the isolated release job has contents write permission; no workflow uses secrets and release builds use no caches. Local ARM64 builds require the Rust target and Visual Studio ARM64 C++ tools, and stay outside dev/gate. Builds remain unsigned until code signing for the public release. |
| 2026-11-24 | Fixed icon: the diagonal split circle carries a white sun in its yellow half and a pale crescent in its blue half. The 16px sun and crescent and the 20px sun are pixel-snapped for legibility; from 24px the symbols use the exact reference geometry. Theme-following tray and window logos stay unchanged (maintainer decision). |
| 2026-11-24 | The settings window continues to start WebView2 on open and end it on close (maintainer decision after measuring). With cached runtime files, median time to first content was 345 ms from Rust's open call in the release probe, and 335 ms from a second process launch in the installed app (315 ms from the solid window appearing): about 0.33 s overall, with about 0.25 s spent starting WebView2 in the probe and about 0.1 s on page load, listener registration, the first snapshot, render and paint. Sampled opens under full processor load took about 0.7 to 1 s; these observations are not upper bounds, and a first open with a cold OS file cache after reboot was not measured. Keeping the window hidden gave content in its first frame on reopen, saving about 0.3 s, but kept about 70 MB of private working set (about 100 MB committed in six observed WebView2 processes) while closed, compared with about 10 MB of private working set for YAW alone. Keeping only a blank webview saved about half as much for nearly the same memory; keeping only the environment object kept no browser process running. Hidden-window retention, prewarming at startup and delayed destruction are declined. The page also stays unchanged: no early first snapshot, static skeleton or lighter first render; listener registration and the first render together measured about 50 ms. The probe used a release build, the real UI and bridge, and fake Windows interfaces; the installed app confirmed the overall open time. |
| 2026-11-24 | The installer's own key `HKCU\Software\YAW\YAW` (the install folder and the installer's language) stays after an uninstall that keeps the settings, as Tauri's uninstaller leaves it, and goes with them when "Delete the application data" is ticked. It holds no settings, and keeping it lets the next install offer the folder chosen before, as an upgrade does, so it is documented rather than removed in YAW's hook. Every uninstall removes the Settings > Apps uninstall entry. |
| 2026-11-24 | Config v2 stores shared slideshow spread directly under each theme and display settings in an object keyed by opaque hashes. Defaults are different pictures and the same color; null own themes use shared settings. Pure v1 migration removes only formerly unknown v2 fields and preserves loaded bytes until a settings change. DisplayNames reads sanitized Windows target names, omits unavailable names and exposes only hashed keys; no other raw display IDs are stored. Copy details redacts paths in own themes too. The engine continues applying shared settings until per-display behavior is wired. |
| 2026-11-24 | Per-display engine settings resolve per theme, with independent playback and problems. Shared Different uses one dealer and retained display cards, late cards for joiners, and restart preservation including departure duplicates until the next full step. Native application uses the lead picture/color until drawing; held displays block global look changes and defer look edits. Mixed Own restores only pictures, freezes saved global values and keeps unshown targets unfinished; Own problem lifetimes follow resolved settings, including held displays. Configured protection includes every own theme; stored names refresh on startup, display events and entry-key changes. |
| 2026-11-25 | The Displays list: YAW numbers displays itself from the layout Windows reports (connected displays first, the main display first, then left to right, top to bottom and by key; then not-connected displays with own settings), read through a provided `DisplayNames::display_layout` method so names-only implementations list nothing; Identify displays shows those numbers in topmost, click-through labels. The list also shows for a single listed display with own settings, so they stay reachable. Customize copies the shared settings and seeds the display's position so it continues; Use the settings above again has a one-step, in-memory Undo. The window offers Span only while no connected display has own settings and shows the HDR note for a display's own HDR pictures; the engine's rules for both are in §5.3. The label's look (a dark rounded box with the white number, bottom left, a sixth of the display's shorter side) is provisional until the maintainer has seen it on real screens. |
| 2026-11-24 | Per-display looks are drawn (M4): one pure decision per message gives each display one operation (change, re-show, preservation). The lead (shared followers first, then HDR, then other pictures) sets Windows' look once when a picture is set natively, restored pictures included; a picture is native when its look matches (the color counts only for Fit and Center), otherwise drawn at the display's physical size into one of two files used in turn. Colors are native only when every display shows the same YAW color. HDR is never drawn. A look change redraws native pictures that no longer match; a display showing Windows' color keeps it, drawn, when pictures are set. Held displays keep the look on screen; under Span with a held display no drawn file is set (the barrier). Span works only while no connected display has own settings, otherwise it shows as Fill, and a shared slideshow shows one picture under Span. Every display change reads the screen once and redraws drawn displays; drawn files are never the user's. "Don't change" next to other displays shows the saved color drawn: finished for Spotlight and no picture, pending with its marker for a missing picture. Source failures of a drawing follow the header-check rules; output failures make no wallpaper call; failed re-shows stay unfinished. |
| 2026-11-29 | A dropdown's open list is opaque in light, dark and under Mica: the mockup's menu color loses its transparency, which the mockup paired with a blur the window doesn't draw, and dimmed rows ("Not used now") show at full opacity while one of their lists is open, since a list takes its rows' opacity. |
| 2026-11-29 | Customize copies a shared Span as Fill (a display with its own settings never spans); the shared settings keep Span and no message is shown. A dropdown option that can't be chosen gives its reason on a line under its label in the open list (at most 280 px wide); the closed box shows only the short label, so a disabled saved Span reads "Span" with its note below. |
| 2026-11-29 | Under Span YAW sets the picture once for all displays, through the provided `Wallpaper::set_picture_everywhere` (on Windows one `SetWallpaper` call with a null monitor ID, confirmed on every display it is set for), and then sets the Span fit again, because a shared slideshow stopped spanning at its next step: Windows doesn't span a picture set one display at a time, and after such pictures it ends up on Fill even when one picture is then set on all displays at once. The displays count as applied once Span is set again. The Span barrier and every other fit keep per-display calls. |
| 2026-11-29 | In a shared Different picture slideshow, a card whose picture was deleted between steps is replaced on a message that doesn't rescan like any lasting refusal, from the current cards and the dealer, so one display may show the same picture as another until the next step even while unused pictures remain in the folder. This is intended and documented in §6.3 rather than changed: folder changes count from the next step, and the next step deals from a fresh scan. |
| 2026-11-29 | While Span works the spread line stays, grayed out and unclickable, with "Span shows one picture across all displays." under it; it shows the saved choice, which applies again when Span stops. Span works by the core's rule (§5.3): a connected display with own settings for the theme stops it, a display that isn't connected doesn't. |
| 2026-11-29 | While no connected display uses a theme's shared settings, the column's rows are locked, not only dimmed: no clicks, no focus, no drag, no list opens, no hover feedback; screen readers read them as unavailable, and they fade once, as before. There is no way to unlock them: a display connected later shows the shared settings until the user changes them (the rows unlock as soon as a connected display uses them) or customizes it. The column's problems show above locked rows, so an action stays usable. Dimmed rows no longer brighten on hover or while a list is open (no list opens). The maintainer chose this over an "Edit anyway" switch and over a summary line with Change. Color chips now carry an explicit draggable="true", so dragging reorders them as §9.2 describes: the bare attribute they had never enabled dragging. |
| 2026-12-03 | Dependabot skips solid-js major versions: the npm entry has an ignore rule for `version-update:semver-major` of solid-js, because vite-plugin-solid accepts only Solid 1, so a Solid 2 proposal made the whole grouped npm update fail to install. Minor and patch updates of solid-js still come. Security updates are not held back: Dependabot applies an ignore rule's update types to version updates only, and the rule names no versions. The rule goes when vite-plugin-solid supports Solid 2. |
| 2026-12-05 | Tauri 2.13 (crate, build, API and CLI together). Its NSIS template moves the uninstaller's confirm page, with the "Delete the application data" checkbox, into include files next to the generated script, so the generated-script check reads the script with the files it includes; it also checks that `/DELETEAPPDATA` appears only as the uninstaller's own option. Tauri's uninstaller now takes `/DELETEAPPDATA` as the box ticked; YAW's hook follows the box, so the flag deletes YAW's folder too, and an upgrade never passes it. tauri-build 2.8 links Tauri's app manifest into the test programs, so YAW's build script no longer embeds its own: two manifests don't link. |
| 2026-12-19 | Use `io.github.tsaygree.yaw-desktop` to tie the Windows notification identity and single-instance handover to this project's desktop app (§4.4). Keep YAW (Yet Another Wallpaper) because searches for both names found no exact match for a Windows wallpaper app in the results reviewed. Public GitHub results included unrelated `yaw` projects and YAWM (Yet Another Wallpaper Manager for Linux and Windows). WinGet found only unrelated substring matches. Microsoft Store searches in the configured market found neither name. On crates.io, `yaw` is a YAML editor. YAW's crates remain unpublished. |
| 2026-12-19 | Block release tags after validation and remove the draft job until protected signing is ready. Keep all workflows read-only and free of secrets. Allow seven-day unsigned previews only on private manual runs. Preserve both app binaries during NSIS bundling and offer a standalone check of all four signatures against one approved certificate. |
| 2026-12-21 | Ship reviewed third-party notices and option-ext source beside the app. Pin both local NSIS tool trees and check the generated script and actual compressed payload separately on each packaging route. |
| 2026-12-27 | Ship unsigned x64 and ARM64 installers for v0.1 with `SHA256SUMS.txt` and GitHub build provenance. Isolate attestation and draft creation from read-only builds. The maintainer tags reviewed commits and publishes drafts manually. Authenticode remains optional for later. |
