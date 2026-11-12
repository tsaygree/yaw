# YAW — Design

**Status:** Draft v0.4. The tech stack is approved; the UI is being reviewed with a clickable
mockup (`design/mockup/index.html`). Implementation has not started.

## 1. Goal

YAW (*Yet Another Wallpaper*) switches Windows 11 between light and dark mode on a daily
schedule and gives each mode its own desktop background: a picture, a solid color, or a
slideshow of either.

Inspired by [Auto Dark Mode](https://github.com/AutoDarkMode/Windows-Auto-Night-Mode).
The architecture follows the desktop client of [Zerus](https://github.com/ufna/zerus)
(Rust core, Tauri 2, SolidJS), scaled down to a small tray utility.

### Example setup

| | Light | Dark |
|---|---|---|
| Time | 08:00 – 16:59 | 17:00 – 07:59 |
| Background | Picture slideshow from a folder, every 1 min, Fill | Color slideshow `[blue, gray, black, brown]`, every 2 min |

## 2. Requirements

### Functional

| ID | Requirement |
|---|---|
| F1 | Daily schedule with two start times (light start, dark start), minute precision. |
| F2 | Switching changes **both** Windows modes (apps and system) together. Anything that follows the system theme follows YAW. |
| F3 | Each theme has a background source: **Don't change**, **Picture**, or **Color**. Picture and Color are either **Single** or **Slideshow**. |
| F4 | Slideshow options: change every N minutes (1–1440) and shuffle. Picture backgrounds also have a fit: Fill, Fit, Stretch, Tile, Center, Span. |
| F5 | Color selection uses a preset palette, a custom color picker (with hex input) and a list of recent colors. |
| F6 | Tray icon: click opens settings; the right-click menu has switch now, next background, pause, open settings, exit. |
| F7 | Start with Windows, so switching continues after a restart or sign-out. |

### Non-functional

- Windows 11 only (21H2 / build 22000 or later), x64 and ARM64.
- Private first, ready to go public later (see §8): no logs, no telemetry, no secrets, no machine info.
- Small footprint while it waits in the tray: no webview runs while the settings window is closed.
- The core logic doesn't depend on Windows, so other platforms can be added later.
- No heavy machinery. YAW only needs to keep working across restarts; there's no service
  handoff, watchdog, update system, skins or migration layer.

## 3. Tech stack

| Area | Choice | Reason |
|---|---|---|
| Core logic | Rust crate `yaw-core` | Config, schedule and slideshow logic with no OS code; unit-tested; reusable on other platforms. |
| Windows integration | Rust, [`windows`](https://crates.io/crates/windows) crate | Registry and the `IDesktopWallpaper` COM interface. |
| App shell | Tauri 2 | One small process with a tray icon; a settings window uses the system WebView2, which Windows 11 already includes. Tiny download. |
| UI | SolidJS + TypeScript + Vite | Small and fast, proven inside Tauri (Zerus). Our own CSS with Windows 11 colors, spacing and Mica. |
| Tauri plugins | `tray-icon` (built in), `autostart`, `single-instance`, `dialog` | Each is called from Rust only (see §4). |
| Storage | JSON files in `%LocalAppData%\Yaw\` | Easy to read and diff. |
| Tests | `cargo test` for `yaw-core`; Vitest for UI logic | |
| Installer | Tauri's NSIS per-user installer | Decided during implementation. |

Rejected: WinUI 3 (Windows only), Avalonia (C#, heavier, not web), Electron (Chromium
would stay in memory all day in the tray), a localhost web UI (opens a port and breaks the
no-network rule).

## 4. Architecture

```
yaw.exe  (one process, starts at sign-in)
├─ yaw-core            config, schedule, slideshow (no OS code, unit-tested)
├─ platform/           traits: Theme, Wallpaper, Autostart, SystemEvents
│   └─ windows/        registry + IDesktopWallpaper   (macos/, linux/ possible later)
├─ scheduler           one timer: next theme switch or next slideshow step
├─ tray                icon, tooltip, menu
└─ settings window     WebView2, created when opened, destroyed when closed
     └─ SolidJS UI  ⇄  typed Tauri commands and events
```

- **One process.** The tray, scheduler and core always run. The settings window is created on
  demand and destroyed on close, so the webview's memory is released.
- **The UI is a view.** It reads state and sends commands such as `get_state`,
  `update_theme`, `set_schedule`, `switch_now`, `next_background`, `pick_folder` and
  `pick_picture`. The Rust side validates every command, saves the config and applies changes.
  Events tell an open window about changes (current item, theme switch, errors).
- **The webview has no permissions of its own.** No Tauri plugin capability is granted to it:
  file dialogs, autostart and everything else are called from Rust. A strict Content Security
  Policy allows only the bundled UI files and blocks all remote content.
- **Each platform backend reports its capabilities**, such as which fit modes it supports. The
  UI hides what a platform can't do, so a new platform doesn't need UI changes.
- **Single instance:** a second launch focuses the existing window and exits.

### Proposed repository layout

```
yaw/
├─ crates/
│  └─ yaw-core/            # pure Rust: config, schedule, slideshow
├─ src-tauri/              # Tauri app: tray, window, commands
│  └─ src/platform/windows/
├─ ui/                     # SolidJS + TypeScript + Vite
├─ design/
│  └─ mockup/index.html    # clickable UI mockup (visual reference)
└─ docs/
   └─ DESIGN.md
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
no per-part toggle.

### 5.2 Background

Uses the `IDesktopWallpaper` COM interface.

| YAW fit | `DESKTOP_WALLPAPER_POSITION` |
|---|---|
| Fill | `DWPOS_FILL` |
| Fit | `DWPOS_FIT` |
| Stretch | `DWPOS_STRETCH` |
| Tile | `DWPOS_TILE` |
| Center | `DWPOS_CENTER` |
| Span | `DWPOS_SPAN` |

- **Picture:** `SetPosition(fit)`, then `SetWallpaper(null, path)`. Passing `null`
  applies it to all monitors.
- **Color:** `SetWallpaper(null, "")` to clear the image, then `SetBackgroundColor(rgb)`.
- **Don't change:** YAW never touches the background for that theme. Whatever is on the
  desktop stays, including a background the other theme set.
- **Windows' own slideshow:** YAW runs its own slideshow engine (§6.3). It makes sure
  Windows' built-in slideshow is off before applying a background.
- **Order on a theme switch:** background first, then theme. This reduces visible flashing.

## 6. Behaviour rules

### 6.1 Schedule

- The user sets two daily start times: *Light starts at* and *Dark starts at*, by typing or by
  dragging the handles on a 24-hour timeline.
- The UI shows them as intervals: Light 08:00–16:59, Dark 17:00–07:59.
- Two start times can't leave gaps or overlap. The only check is that the two times differ.

### 6.2 Evaluation

YAW works out which theme is correct for the current time and applies it if the
current theme differs. It doesn't rely on one-shot alarms. It re-checks:

- on a timer, scheduled for the next switch time or slideshow change, whichever comes first;
- after waking from sleep or hibernation;
- after unlocking the session and at sign-in;
- after a system clock or time-zone change;
- when the config changes.

A laptop that sleeps through 17:00 is dark as soon as it wakes.

### 6.3 Slideshow

- When a theme becomes active, its first item shows immediately. After that it changes
  every N minutes.
- Shuffle uses a *shuffle bag*: every item is shown once in random order before
  reshuffling, and the same item never shows twice in a row across a reshuffle.
- Each theme keeps its slideshow position in `state.json`, so it continues where it was
  after a restart or theme switch.
- The picture folder is rescanned before each change, so added or removed files are
  picked up. Subfolders are included only when enabled.
- Supported image types: `.jpg .jpeg .jfif .png .bmp .gif .tif .tiff .webp`. Files Windows
  can't apply are skipped.
- If the folder is empty or missing, the current background stays and an error appears
  (see §6.6).
- After waking from sleep, YAW moves forward one step at most; it doesn't replay the
  changes it missed.

### 6.4 Manual control

- **Tray icon:** click opens settings; right-click opens the menu (§9.3).
- **Switch to Light/Dark now** (tray menu and settings): stays in effect until the next
  scheduled switch, then the schedule takes over again. "Back to schedule" cancels it early.
- **Next background:** moves the active slideshow forward one item and restarts its timer.
- **Pause** (for 1 hour / until tomorrow / until resumed): stops theme switching and
  slideshows. On resume, YAW re-checks immediately.
- **Automatic switching off:** YAW changes nothing until it's turned back on.
- **Closing the window** keeps YAW running in the tray. **Exit** stops it until the next sign-in.

### 6.5 Saving and applying

- Every change is saved immediately; there's no Save button.
- A change to the theme that's currently active applies to the desktop right away.
- A change to the inactive theme is only saved.

### 6.6 Errors (no logs)

YAW writes no log files. Errors, such as a missing folder, an unreadable image or a
failed theme switch, are kept in memory only and shown:

- in the tray icon tooltip, with one notification per new error;
- in the settings window, next to the setting concerned.

## 7. Configuration model

`%LocalAppData%\Yaw\config.json`:

```json
{
  "version": 1,
  "enabled": true,
  "startWithWindows": true,
  "schedule": { "lightStart": "08:00", "darkStart": "17:00" },
  "light": {
    "background": {
      "source": "picture",
      "mode": "slideshow",
      "picture":          { "path": null, "fit": "fill" },
      "pictureSlideshow": { "folder": "C:\\Users\\<you>\\Pictures\\Day", "includeSubfolders": false,
                            "intervalMinutes": 1, "shuffle": false, "fit": "fill" },
      "color":            { "value": "#FFFFFF" },
      "colorSlideshow":   { "colors": [], "intervalMinutes": 5, "shuffle": false }
    }
  },
  "dark": {
    "background": {
      "source": "color",
      "mode": "slideshow",
      "picture":          { "path": null, "fit": "fill" },
      "pictureSlideshow": { "folder": null, "includeSubfolders": false,
                            "intervalMinutes": 5, "shuffle": false, "fit": "fill" },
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
- Fit applies only to pictures, so colors have no `fit`.
- `version` allows the format to change later with automatic migration.
- The file is written atomically: write a temp file, then rename.
- First-run defaults: Light at 07:00, Dark at 19:00, background **Don't change** for both themes.

`%LocalAppData%\Yaw\state.json` holds runtime state only: each theme's slideshow
position and shuffle bag, and the active override or pause with its expiry time.

## 8. Privacy and public-readiness

The first version is private, but the app and the repo follow these rules from day one so
the repo can be made public without cleanup.

### App

- **No network access.** No telemetry, analytics or update checks. If auto-update is added
  for a public release, it will be a separate, explicit decision.
- **No logs.** Diagnostics exist only in memory (§6.6).
- **Stores only what the user configures:** settings and slideshow position, in
  `%LocalAppData%\Yaw\`. No machine name, user name, hardware IDs or usage history.
- **No disk caches:** folder thumbnails are generated in Rust and kept in memory.
- **No secrets.** No accounts, tokens or keys.
- **Locked-down webview:** no plugin permissions and a strict Content Security Policy (§4).
- **Clean uninstall:** removes `%LocalAppData%\Yaw\` and the autostart entry.

### Repository

- No machine-specific paths, user names or personal data in code, docs or tests.
  Examples use placeholders such as `C:\Users\<you>\...`.
- Never commit `config.json`, `state.json`, IDE user files or build output (`.gitignore`).
- Test data is either generated during the test or small synthetic files. The mockup's
  sample pictures are drawn in code.
- No signing certificates or keys in the repo. Code signing for a public release comes
  from CI secrets.

## 9. UI

The clickable mockup at `design/mockup/index.html` is the visual reference. Open it in a
browser. It runs a fake Windows desktop with a simulated clock, so you can watch the theme,
taskbar, window and background switch. It uses fake data and makes no network requests.

### 9.1 Layout (being decided)

The mockup has two layouts; one will be chosen:

- **Side by side:** one window with the schedule on top (a 24-hour timeline with draggable
  handles) and the Light and Dark settings next to each other. Everything is visible at once.
- **Pages:** Windows 11 Settings style, with a left navigation for Schedule, Light, Dark
  and Settings.

### 9.2 Theme settings (both layouts)

- A live preview: a mini desktop with the chosen background and fit, a mini window and
  taskbar in that theme's colors. Slideshows cycle in the preview.
- **Background:** Don't change | Picture | Color. **Type:** Single | Slideshow (hidden for
  Don't change).
- **Picture + Single:** file, Fit. **Picture + Slideshow:** folder, picture count, include
  subfolders, thumbnails, change every N minutes, shuffle, Fit.
- **Color + Single:** palette (24 presets), recent colors, custom color.
  **Color + Slideshow:** the list of colors (drag to reorder, remove), palette to add or
  remove colors, change every N minutes, shuffle.
- **Switch to Light/Dark now**, or **Back to schedule** during a manual override.

### 9.3 Tray

- The tooltip shows the status, such as "YAW: Dark until 08:00".
- **Click** opens settings.
- **Right-click** opens the menu:

```
YAW
Dark until 08:00
──────────────────────────
Switch to Light now
Next background
Pause                    ▸ For 1 hour / Until tomorrow / Until I resume
──────────────────────────
Open settings…
Exit
```

## 10. User flows

1. **First run:** install, and settings opens with the defaults (§7). The user sets times
   and backgrounds; changes save automatically. YAW registers itself to start with Windows.
2. **Every day:** YAW runs silently in the tray, switches at the scheduled times and runs the
   active theme's slideshow. It starts again after every restart.
3. **Editing:** open settings from the tray or Start menu and change something. It saves
   and applies immediately.
4. **Temporary change:** use the tray menu (§9.3); the schedule resumes at the next switch.
5. **Stop:** tray → Exit stops YAW until the next sign-in.

## 11. Risks to test first

These get a small Rust prototype before any UI work:

1. **Theme refresh:** check that the registry change plus `WM_SETTINGCHANGE` fully refreshes
   the taskbar, Start and Explorer on current Windows 11 builds. Fallback: apply a
   generated `.theme` file.
2. **Virtual desktops:** check whether `IDesktopWallpaper.SetWallpaper` affects every
   Windows 11 virtual desktop or only the current one.
3. **Solid color:** check that it persists across sign-out, and that Windows' built-in
   slideshow and Windows Spotlight are reliably turned off.

WebView2 is the lowest-risk webview of the three desktop platforms, and Windows 11 already
includes it.

## 12. Out of scope for v1

Sunrise/sunset schedule, a different background per monitor, lock screen images, accent
color, keyboard shortcuts, pausing on battery saver, localization, other platforms.

## 13. Before a public release

- Choose a license.
- Re-check the name for conflicts. As of 2026-11-12 there's no winget package or known
  Windows app named YAW; the nearest is YAWD (Yet Another Wallpaper Downloader).
- Code-sign releases so SmartScreen doesn't block them.
- Choose distribution: GitHub Releases, winget, or Microsoft Store.
- Review the repo history against §8.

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
| 2026-11-12 | Stack: Rust core + Tauri 2 + SolidJS/TypeScript, following Zerus's desktop client. Replaces the earlier C#/WinUI 3 plan. |
| 2026-11-12 | One process (tray + core); the settings window is created on demand and destroyed on close. |
| 2026-11-12 | The webview gets no permissions; everything goes through typed Rust commands. Strict Content Security Policy. |
| 2026-11-12 | No heavy machinery: autostart through `tauri-plugin-autostart` is the only persistence mechanism. |
| 2026-11-12 | The UI is approved through a clickable mockup before implementation. |
