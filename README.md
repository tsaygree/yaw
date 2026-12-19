# YAW — Yet Another Wallpaper

Scheduled light/dark theme and wallpapers for Windows 11.

Automatically switch Windows 11 between light and dark mode on a schedule, with a separate
desktop background for each mode: a picture, a solid color, or a slideshow of either.

> **Status:** early development. The app skeleton is in place (a tray icon, no features yet). See
> [docs/DESIGN.md](docs/DESIGN.md), the plan in [docs/ROADMAP.md](docs/ROADMAP.md) and the clickable UI
> mockup in [design/mockup/index.html](design/mockup/index.html) (open it in a browser).

## Planned features

- Daily schedule: choose when light mode and dark mode start.
- Switches both app and system mode, so everything that follows Windows' theme follows YAW.
- Per-mode background: leave unchanged, a single picture, a single color, a picture slideshow
  from a folder, or a color slideshow.
- Slideshow options: change every N minutes, shuffle, and fit (Fit, Fill, Stretch, Tile,
  Center, Span), with a color of your choice around pictures that don't fill the screen.
- Color palette with a custom color picker.
- Tray icon: switch now, next background, pause.
- Reset all settings in one step.
- Later (after v0.1): different backgrounds per display, for example HDR screenshots on an
  OLED display that change every minute.

## Windows limits

Things Windows doesn't allow or makes hard, found in YAW's risk tests
([docs/DESIGN.md](docs/DESIGN.md) §11), and what YAW does about each. The list grows as new
ones turn up.

| Windows | What YAW does |
|---|---|
| Apps can set the background of the current virtual desktop only. | Changes the current desktop; your other desktops keep their backgrounds. |
| Every background an app sets is added to "Recent images" in Settings, pushing out your own. | Leaves the list as Windows keeps it: YAW's pictures appear there and can push out your own, which you can still choose again with Browse. YAW doesn't write Windows' undocumented history of that list. |
| Apps can't turn Windows Spotlight on, and Windows' wallpaper interface doesn't say whether it's on. | Reads Spotlight's setting without changing it. When your own background used Spotlight, YAW shows your saved color and a button that opens Settings, where you turn Spotlight back on. |
| The fit and the color around a picture are one setting for all displays. | From v0.2, draws a display's picture with that display's own fit and color when they differ. |
| A display can't show a solid color while another display shows a picture. | From v0.2, draws a solid-color picture for that display. |
| HDR pictures (`.jxr`) can't be redrawn without losing HDR. | HDR pictures always use Windows' shared fit and color. |
| Switching virtual desktops shows one picture on every display, replacing per-display pictures. | A known limitation from v0.2: YAW's per-display backgrounds come back the next time it changes the background. |
| Windows reads WebP pictures only with a working WebP decoder, and not every Windows 11 installation has one (some have one that fails to start). | Leaves WebP pictures out while Windows' WebP decoder is missing or fails to start, and says how to get it (Microsoft Store); YAW installs nothing. |
| Windows' wallpaper interface doesn't say whether it can show HDR (`.jxr`) pictures. | Uses Windows 11 24H2 (build 26100) or later for HDR pictures; skips them with a message on older builds. |
| Replacing a read-only file and replacing a file another program holds without delete sharing can both report access denied. | Treats access denied during the final file rename as short-lived, retains pending settings and state, and retries the replacement. |
| Windows keeps its own on/off switch for each startup entry (Task Manager, Settings > Apps > Startup), separate from the entry itself. | Writes only its own entry and never changes that switch: if YAW is turned off there, it stays off until the user turns it back on there. |
| Windows stores a desktop app's notifications under any app identity, but shows them only under one registered with it (by an installer's shortcut or a per-user registry key), and it keeps the name and icon it knew at that identity's first notification. | At every start, before its first notification, YAW registers its identity for the current user (`HKCU\Software\Classes\AppUserModelId`, with its name and icon). Where that identity already notified unregistered, as with earlier builds, notifications appear under the identifier, without the icon. A build run from Cargo's `target\debug` or `target\release` folder registers nothing and notifies under PowerShell's identity, so its notifications say "Windows PowerShell"; so does a YAW that could not register its name and icon. |
| A program that uses Common Controls 6 (Tauri does) doesn't start without an application manifest naming it, and that includes the test programs that link Tauri. | Relies on Tauri's build step, which from tauri-build 2.8 on links its manifest into the test programs too. YAW's build script adds no manifest of its own: a second one doesn't link. |
| On Windows, module lookup ignores letter case, so TypeScript can select `timeline.ts` for an import intended for `Timeline.tsx`. | Uses distinct module stems (`timeline.ts` and `ScheduleTimeline.tsx`). |
| WebView2, which shows YAW's settings window, connects to Microsoft on its own (Edge's experiments, component updates, a sign-in library), and only browser arguments turn this off, some of them WebView2's internal feature names. | Starts WebView2 with browser arguments that turn these off. A WebView2 update could change those names; YAW's tests open the window and fail on any connection. |
| WebView2 sends its crash reports to Microsoft as Windows' diagnostic data settings allow, unless the app turns on WebView2's own crash-reporting option when it creates WebView2, which Tauri doesn't offer. | Accepted for now: if the settings window's WebView2 crashes, Windows' diagnostic data settings decide whether its report goes to Microsoft. |
| Each time WebView2 (Chromium) loads a page, it checks whether the PC can reach IPv6: it connects a UDP socket to a public IPv6 address, which sends no packet, only to learn whether Windows has a route, and so whether its host lookups should ask for IPv6 addresses. No browser argument turns the check off. | Accepted: nothing leaves the PC, and the socket closes within a millisecond. The settings window loads only YAW's own page, and every host name but `localhost` is unknown to it. |
| Windows file dialogs require an STA and a valid owner window; a modal dialog can otherwise block application work. | Opens dialogs on their own STA thread, owned by the settings window, with one dialog per app; the engine and system events remain responsive. |
| WebView2 and a new window paint white until the page paints its first frame, whatever the Windows theme. | YAW gives the settings window and its WebView2 the current theme's window color when it opens the window, and again when the theme changes. |
| WebView2 loads the graphics driver into a new GPU process each time it starts, which delayed the page's first content by about 0.2 s in measurements. | The settings window's WebView2 draws with Windows' software renderer (`--disable-gpu`). |
| WebView2 has a per-start cost: about 0.25 s in measurements with cached runtime files; keeping the measured settings window hidden instead used about 70 MB of private working set. | Starts WebView2 when settings open and ends it on close. First content took about a third of a second on an idle system and about 0.7 to 1 s in sampled opens under full processor load; YAW alone used about 10 MB of private working set while settings were closed. |
| System backdrops for Win32 are documented from Windows 11 22H2 (build 22621) and need transparent window and WebView2 content. | YAW requests Mica only from that build and clears both backgrounds only after Windows accepts; otherwise, including on 21H2, it retains the solid theme color. |
| Windows records a process's parent id when the process starts and gives the ids of ended processes to new ones, so a new process can look like the parent of older processes it never started. | YAW's tests that watch the settings window's WebView2 processes count a process as a child only if it started no earlier than its parent. |
| Windows' slideshow, when an app starts it again, keeps each display's current picture until its next change, and advancing it without naming a display moves only the display due to change next. | After restoring your slideshow, YAW advances it once on every display, so each shows one of your slideshow's pictures at once; this skips the picture each display would have shown next. |
| Windows keeps its own records about an app that ran: Task Manager's startup switch, notification settings and history, tray icon settings. | YAW never writes them, and its uninstaller leaves them. Unless "Delete the application data" is ticked, the uninstaller also keeps the installer's key `HKCU\Software\YAW\YAW` (the install folder and the installer's language, offered again by the next install) along with your settings. |
| Windows takes the exe, shortcut, installer, Settings > Apps and notification icons from fixed pictures; a notification identity keeps the icon it first knew. System icon metrics use system DPI, so Windows rescales on another monitor scale or after a scale change. | YAW switches its tray and window's small and big icons with the current theme and keeps the split circle with a small sun in its yellow half and a crescent in its blue half elsewhere. It selects dedicated sizes at system DPI; per-monitor icon refresh is not implemented. |
| Windows may warn about or block unsigned downloads, including through Smart App Control when enabled. | Installers remain unsigned until code signing for the public release; review them before use. |
| Windows' monitor path can change when a display moves to another port. | YAW hashes the path for identity; a changed path uses shared settings, while the old display settings stay remembered. |
| Windows may not report a monitor model name. | YAW omits an unavailable or blank name; the hashed display identity still works. |
| Windows' own display numbers (the ones its Settings show) aren't available to apps. | YAW numbers displays itself: the main display first, then left to right. Identify displays shows YAW's numbers on the screens, so the numbers in the window can be matched to the displays. |
| Span is part of Windows' one fit for all displays. | Span works while no connected display has its own settings for that theme; otherwise YAW shows a Span picture as Fill. |
| Under Span, pictures set one display at a time don't span: each display shows its picture on its own, and Windows ends up on Fill even when one picture is then set on all displays at once. | Sets a Span picture on all displays with one call, then sets Span again. |

## Requirements

Windows 11. HDR pictures (`.jxr`) need Windows 11 24H2 or later.

## Development

YAW is Rust (a pure core, a Windows layer and a Tauri 2 app shell) with a SolidJS settings window.
You need Rust through rustup (the version comes from `rust-toolchain.toml`), Node.js 24 LTS and,
for the app, Windows 11 with the Visual Studio C++ build tools.

```
node scripts/check.mjs ui-install   # once: the UI packages
node scripts/check.mjs dev          # the development checks
node scripts/check.mjs ui-build app-build   # build target/release/yaw.exe
node scripts/check.mjs ui-build app-build installer   # also the NSIS installer, in target/release/bundle/nsis
```

The installer step's first run downloads NSIS into the Tauri CLI's cache.

To cross-build ARM64, also install Visual Studio's ARM64 C++ tools, then run:

```
rustup target add aarch64-pc-windows-msvc
node scripts/check.mjs ui-build app-build-arm64 installer-arm64
```

The ARM64 steps belong to neither `dev` nor `gate`. The installer is in
`target/aarch64-pc-windows-msvc/release/bundle/nsis`; runtime testing needs an ARM64 PC.

The rules for contributors and agents are in [AGENTS.md](AGENTS.md).

## Releases

The version lives in the `yaw` package in `Cargo.toml`. A maintainer tags a commit on main
with `v<version>` and pushes that tag. The Release workflow checks the version and main
ancestry, builds `YAW_<version>_x64-setup.exe` and `YAW_<version>_arm64-setup.exe`, and creates
a draft release. The maintainer reviews the installers and publishes the draft. Agents never
push version tags. A manual workflow run is a dry run that produces workflow artifacts only.

These builds are unsigned: Windows may warn or block them, including Smart App Control when
enabled. Code signing remains required before the public release.

## Privacy

YAW makes no network calls, writes no logs and collects nothing. It stores only your
settings, in `%LocalAppData%\Yaw\`.

## License

YAW uses the [MIT License](LICENSE). Dependencies retain their own licenses.
