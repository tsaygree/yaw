# YAW — Design

**Status:** Draft v0.3 — design approved in principle, implementation not started.

## 1. Goal

YAW (*Yet Another Wallpaper*) switches Windows 11 between light and dark mode on a daily schedule and gives
each mode its own desktop background: a picture, a solid color, or a slideshow of either.

Inspired by [Auto Dark Mode](https://github.com/AutoDarkMode/Windows-Auto-Night-Mode).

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
| F4 | Slideshow options: change every N minutes (1–1440) and shuffle. Picture backgrounds also have a fit: Fit, Fill, Stretch, Tile, Center, Span. |
| F5 | Color selection uses a preset palette, a custom color picker (with hex input) and a list of recent colors. |
| F6 | Tray menu: status, switch theme now, next background, pause, open settings, exit. |
| F7 | Option to start with Windows. |

### Non-functional

- Windows 11 only (21H2 / build 22000 or later), x64 and ARM64.
- Private first, ready to go public later (see §8): no logs, no telemetry, no secrets, no machine info.
- The always-running part stays light: no UI framework is loaded until the user opens settings.

## 3. Tech stack

| Area | Choice | Reason |
|---|---|---|
| Language / runtime | C# on .NET 10 (LTS) | Direct access to the Windows registry and COM (`IDesktopWallpaper`); same approach as Auto Dark Mode. |
| Settings UI | WinUI 3 (Windows App SDK), unpackaged, self-contained | Includes `ColorPicker`, `TimePicker`, `NavigationView`, `ToggleSwitch` and Mica; looks like Windows 11 Settings. |
| Win32 / COM interop | CsWin32 source generator | Generates typed P/Invoke and COM declarations with no hand-written signatures. |
| Background agent | Plain .NET WinExe, Win32 tray icon | No UI framework, small memory use; can be compiled with NativeAOT. |
| Storage | JSON files in `%LocalAppData%\Yaw\` | Easy to read; also the channel the settings app uses to talk to the agent. |
| Autostart | `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` | Per-user, no admin rights, works for unpackaged apps. |
| Installer | Velopack or Inno Setup | Decided during implementation. |
| Tests | xUnit for `Yaw.Core` | Schedule and slideshow logic is pure and fully testable. |

Rejected: WPF (no built-in color or time picker), Tauri (web UI plus Rust COM interop adds
work without benefit), Electron (too heavy for a tray app), Python (packaging).

## 4. Architecture

```
┌──────────────────────┐   writes config.json    ┌───────────────────────────┐
│  Yaw.exe             │ ──────────────────────▶ │  Yaw.Agent.exe            │
│  (WinUI 3 settings)  │                         │  (tray, starts at logon)  │
│  opened on demand    │ ◀── named pipe ───────▶ │  • Scheduler              │
└──────────────────────┘  status / commands      │  • Slideshow engine       │
          │                                      │  • Theme + wallpaper apply│
          └─────────── both use ─────┐           └───────────────────────────┘
                          ┌──────────▼──────────┐
                          │  Yaw.Core           │  config model, schedule math,
                          │  (pure, unit-tested)│  slideshow sequencing
                          └─────────────────────┘
```

- **Settings → Agent (configuration):** the settings app saves `config.json` atomically
  (write a temp file, then rename). The agent watches the file and reloads it.
- **Settings ↔ Agent (commands):** a per-user named pipe carries `GetStatus`,
  `SwitchNow(theme)`, `NextBackground`, `Pause` and `Resume`.
- **Single instance:** each process holds a per-user named mutex. If the agent isn't
  running when settings opens, settings starts it.
- **Settings needs no pipe to show the schedule:** "Now: Dark, switches at 08:00" is
  computed from the config with `Yaw.Core`.

### Proposed repository layout

```
yaw/
├─ src/
│  ├─ Yaw.Core/            # config model, schedule math, slideshow sequencing (no Windows APIs)
│  ├─ Yaw.Platform/        # theme registry, IDesktopWallpaper, autostart, power/session events
│  ├─ Yaw.Agent/           # tray process
│  └─ Yaw.Settings/        # WinUI 3 settings app (Yaw.exe)
├─ tests/
│  └─ Yaw.Core.Tests/
└─ docs/
   └─ DESIGN.md
```

## 5. How switching works

### 5.1 Theme

The agent writes both values under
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
| Fit | `DWPOS_FIT` |
| Fill | `DWPOS_FILL` |
| Stretch | `DWPOS_STRETCH` |
| Tile | `DWPOS_TILE` |
| Center | `DWPOS_CENTER` |
| Span | `DWPOS_SPAN` |

- **Picture:** `SetPosition(fit)`, then `SetWallpaper(null, path)`. Passing `null`
  applies it to all monitors.
- **Color:** `SetWallpaper(null, "")` to clear the image, then `SetBackgroundColor(rgb)`.
- **Don't change:** YAW never touches the background for that theme.
- **Windows' own slideshow:** YAW runs its own slideshow engine (§6.3). It makes sure
  Windows' built-in slideshow is off before applying a background.
- **Order on a theme switch:** background first, then theme. This reduces visible flashing.

## 6. Behaviour rules

### 6.1 Schedule

- The user sets two daily start times: *Light starts at* and *Dark starts at*.
- The UI shows them as intervals: Light 08:00–16:59, Dark 17:00–07:59.
- Two start times can't leave gaps or overlap. The only check is that the two times differ.

### 6.2 Evaluation

The agent works out which theme is correct for the current time and applies it if the
current theme differs. It doesn't rely on one-shot alarms. It re-checks:

- on a timer, scheduled for the next switch time or slideshow change, whichever comes first;
- after waking from sleep or hibernation;
- after unlocking the session and at logon;
- after a system clock or time-zone change;
- when the config changes.

A laptop that sleeps through 17:00 is dark as soon as it wakes.

### 6.3 Slideshow

- When a theme becomes active, its first item shows immediately. After that it changes
  every N minutes.
- Shuffle uses a *shuffle bag*: every item is shown once in random order before
  reshuffling, and the same item never shows twice in a row across a reshuffle.
- Each theme keeps its slideshow position in `state.json`, so it continues where it was
  after a reboot or theme switch.
- The picture folder is rescanned before each change, so added or removed files are
  picked up. Subfolders are included only when enabled.
- Supported image types: `.jpg .jpeg .jfif .png .bmp .gif .tif .tiff .webp`. Files Windows
  can't apply are skipped.
- If the folder is empty or missing, the current background stays and an error appears
  (see §6.6).
- After waking from sleep, YAW moves forward one step at most; it doesn't replay the
  changes it missed.

### 6.4 Manual override and pause

- **Switch to Light/Dark now:** stays in effect until the next scheduled switch, then the
  schedule takes over again.
- **Next background:** moves the active slideshow forward one item and restarts its timer.
- **Pause** (1 hour / until tomorrow / until resumed): stops both theme switching and
  slideshows. On resume, YAW re-checks immediately.

### 6.5 Saving and applying

- Settings save automatically, about 500 ms after the last change, as in Windows 11 Settings.
- A change to the theme that's currently active applies to the desktop right away.
- A change to the inactive theme is only saved.
- **Preview on desktop** applies that theme's background immediately. This counts as a
  manual override (§6.4).

### 6.6 Errors (no logs)

YAW writes no log files. Errors, such as a missing folder, an unreadable image or a
failed theme switch, are kept in memory only and shown:

- as the tray icon tooltip, with one notification per new error;
- in a status bar in the settings window.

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
      "colorSlideshow":   { "colors": ["#1E3A8A", "#6B7280", "#000000", "#5C4033"],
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
- **No secrets.** No accounts, tokens or keys.
- **Clean uninstall:** removes `%LocalAppData%\Yaw\` and the autostart entry.

### Repository

- No machine-specific paths, user names or personal data in code, docs or tests.
  Examples use placeholders such as `C:\Users\<you>\...`.
- Never commit `config.json`, `state.json`, IDE user files or build output (`.gitignore`).
- Test data is either generated during the test or small synthetic files.
- No signing certificates or keys in the repo. Code signing for a public release comes
  from CI secrets.

## 9. UI

Settings window: Windows 11 style, Mica backdrop, left navigation, follows the current
system theme.

### 9.1 Schedule

```
┌─ YAW ───────────────────────────────────────────────────────────┐
│ ◷ Schedule  │  Automatic switching                    [■ On ]   │
│ ☼ Light     │                                                   │
│ ☾ Dark      │  ☼ Light starts at   [ 08 : 00 ]                  │
│ ⚙ Settings  │  ☾ Dark starts at    [ 17 : 00 ]                  │
│             │                                                   │
│             │  0h      6h      12h     18h     24h              │
│             │  ▓▓▓▓▓▓▓▓░░░░░░░░░░░░░░░░░░▓▓▓▓▓▓▓▓               │
│             │  Light 08:00–16:59 · Dark 17:00–07:59             │
│             │                                                   │
│             │  Now: Dark — switches to Light at 08:00 (in 9h)   │
└─────────────┴───────────────────────────────────────────────────┘
```

### 9.2 Light / Dark (identical layout)

```
│  Source  [ Don't change | Picture | Color ]                      │
│  Mode    [ Single | Slideshow ]         (hidden for Don't change)│
│                                                                  │
│  Picture + Single:                                               │
│  File           C:\Users\<you>\Pictures\day.jpg   [ Browse… ]    │
│  Fit            [ Fill          ▾ ]                              │
│                                                                  │
│  Picture + Slideshow:                                            │
│  Folder         C:\Users\<you>\Pictures\Day       [ Browse… ]    │
│                 42 images · ☐ Include subfolders                 │
│  Change every   [ 1 ] minutes        Shuffle  [ Off ]            │
│  Fit            [ Fill          ▾ ]                              │
│  ┌───┐┌───┐┌───┐┌───┐┌───┐ +37                                   │
│  └───┘└───┘└───┘└───┘└───┘                                       │
│                                                                  │
│  Color + Single:                                                 │
│  Palette   ■ ■ ■ ■ ■ ■ ■ ■ ■ ■ ■ ■                               │
│            ■ ■ ■ ■ ■ ■ ■ ■ ■ ■ ■ ■     [ Custom color… ]         │
│  Recent    ■ ■ ■                                                 │
│                                                                  │
│  Color + Slideshow:                                              │
│  Colors (drag to reorder)                                        │
│  [■ ×][■ ×][■ ×][■ ×]                                            │
│  Palette / Custom / Recent  (click a color to add it)            │
│  Change every   [ 2 ] minutes        Shuffle  [ Off ]            │
│                                                                  │
│                                        [ Preview on desktop ]    │
```

- **Palette:** about 24 preset colors, including blue, gray, black and brown.
- **Custom color…** opens the WinUI `ColorPicker`, which has a hex field.
- **Recent:** the last 8 custom colors used.

### 9.3 Settings

```
│  Start with Windows                     [■ On ]                  │
│  Background agent        Running        [ Restart ]              │
│  About YAW               version, link to repository             │
```

### 9.4 Tray menu

```
YAW — Dark until 08:00
──────────────────────────
Switch to Light now
Next background
Pause                    ▸ 1 hour / until tomorrow / until resumed
──────────────────────────
Open settings…
Exit
```

## 10. User flows

1. **First run:** install, and settings opens with the defaults (§7). The user sets times
   and backgrounds; changes save automatically. The agent starts and registers itself to
   start with Windows.
2. **Every day:** the agent runs silently, switches at the scheduled times and runs the
   active theme's slideshow.
3. **Editing:** open settings from the tray or Start menu and change something. It saves
   and applies within about a second.
4. **Temporary change:** use the tray menu (§9.4); the schedule resumes at the next switch.
5. **Stop:** tray → Exit stops the agent until next logon. Settings shows "Agent not
   running" with a Start button.

## 11. Risks to test first

These get a small console prototype before any UI work:

1. **Theme refresh:** check that the registry change plus `WM_SETTINGCHANGE` fully refreshes
   the taskbar, Start and Explorer on current Windows 11 builds. Fallback: apply a
   generated `.theme` file.
2. **Virtual desktops:** check whether `IDesktopWallpaper.SetWallpaper` affects every
   Windows 11 virtual desktop or only the current one.
3. **Solid color:** check that it persists across sign-out, and that Windows' built-in
   slideshow and Windows Spotlight are reliably turned off.

## 12. Out of scope for v1

Sunrise/sunset schedule, a different background per monitor, lock screen images, accent
color, keyboard shortcuts, pausing on battery saver, localization.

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
| 2026-11-12 | C# / .NET 10, WinUI 3 settings app + separate tray agent, YAW runs its own slideshow engine. |
| 2026-11-12 | The schedule is two start times, not two independent intervals. |
| 2026-11-12 | Apps and system mode always switch together; no per-part toggle. |
| 2026-11-12 | Each theme can choose "Don't change" to leave the background alone. |
| 2026-11-12 | Private first, public-ready: no logs, no telemetry, no secrets, no machine info. |
| 2026-11-12 | Windows 11 only. |
| 2026-11-12 | Named YAW (Yet Another Wallpaper), replacing the working name, which was too close to the band "Bee Gees". Code uses `Yaw`. |
