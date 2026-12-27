# YAW — Yet Another Wallpaper

YAW switches Windows 11 between light and dark mode on a daily schedule. The taskbar,
Explorer and apps that follow the Windows theme switch together.

Show a folder of photos during the day and a solid color at night, or keep your current
wallpaper in both modes. You can choose a different background for each display.

| Light from 08:00 · Picture slideshow | Switched to Dark early · Color slideshow |
| --- | --- |
| ![YAW in Light mode with a folder of daytime pictures](docs/images/settings-light.png) | ![YAW in Dark mode with the option to return to the schedule](docs/images/settings-dark.png) |

## Requirements

- Windows 11 21H2 (build 22000) or later, x64 or ARM64.
- Microsoft Edge WebView2 Runtime for the settings window. Windows 11 normally includes it.
- YAW supports JPEG, PNG, BMP, GIF and TIFF. WebP needs a working Windows WebP decoder.
  HDR pictures (`.jxr`) need Windows 11 24H2 or later.

## Installation and updates

**Before the first public release**, you can [build from reviewed source](#development)
where your PC's policy permits it. **YAW and its installer are unsigned.** Neither has a
Windows publisher signature. Check the [Windows limits](#startup-notifications-and-installation)
before installing.

Once a release is published, use the project's [GitHub Releases](https://github.com/tsaygree/yaw/releases)
page. Check **Settings → System → About → System type**. Download `SHA256SUMS.txt` and
just **one** installer from the same release into a new, empty folder.

| Processor | Installer |
| --- | --- |
| x64 | `YAW_<version>_x64-setup.exe` |
| ARM64 | `YAW_<version>_arm64-setup.exe` |

### Verify your download

Get the stable tag (`vMAJOR.MINOR.PATCH`) and its full 40-character commit ID from the
[upstream repository](https://github.com/tsaygree/yaw). Check that the tag points to the
reviewed revision on `main` you trust, including its [Release workflow](.github/workflows/release.yml).
Use the commit ID even for an annotated tag. Never take these values from a checksum file.

Install a current [GitHub CLI](https://cli.github.com/) and sign in with `gh auth login`
for GitHub.com. Open PowerShell in the download folder. Replace both placeholders and
set `$arch` to `x64` or `arm64`. Run the whole block **before running setup**.

```powershell
& {
    $ErrorActionPreference = 'Stop'
    $tag = '<trusted-stable-tag>'
    $commit = '<full-reviewed-commit>'
    $arch = 'x64'
    if ($tag -cnotmatch '\Av(0|[1-9][0-9]*)(\.(0|[1-9][0-9]*)){2}\z' -or
        $commit -cnotmatch '\A[0-9a-f]{40}\z' -or $arch -cnotin 'x64','arm64') {
        throw 'Check the tag, commit and architecture.'
    }
    $version = $tag.Substring(1)
    $file = "YAW_${version}_${arch}-setup.exe"
    $items = @(Get-ChildItem -LiteralPath . -Force)
    if ($items.Count -ne 2) { throw 'Use a folder with only the two downloads.' }
    foreach ($name in $file, 'SHA256SUMS.txt') {
        if ($items.Name -cnotcontains $name) { throw 'Unexpected filename.' }
        $item = Get-Item -LiteralPath $name
        if ($item.PSIsContainer -or $item.Length -le 0 -or
            ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw 'Unexpected file.' }
    }
    $bytes = [IO.File]::ReadAllBytes((Get-Item -LiteralPath 'SHA256SUMS.txt').FullName)
    $text = [Text.Encoding]::ASCII.GetString($bytes)
    $pattern = '\A([0-9a-f]{64})  ' + [regex]::Escape("YAW_${version}_x64-setup.exe") +
               '\n([0-9a-f]{64})  ' + [regex]::Escape("YAW_${version}_arm64-setup.exe") + '\n\z'
    $checks = [regex]::Match($text, $pattern)
    if (!$checks.Success) { throw 'Invalid or ambiguous checksum list.' }
    $index = if ($arch -ceq 'x64') { 1 } else { 2 }
    $hash = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($hash -cne $checks.Groups[$index].Value) { throw 'Installer checksum mismatch.' }
    gh attestation verify "$file" --repo tsaygree/yaw `
        --signer-workflow tsaygree/yaw/.github/workflows/release.yml `
        --source-ref "refs/tags/$tag" --source-digest "$commit" --deny-self-hosted-runners
    if ($LASTEXITCODE -ne 0) { throw 'Build provenance verification failed.' }
    "Verified $file"
}
```

**Stop on any error, missing evidence or mismatch.** A matching checksum detects changes
to the file, but someone could replace both downloads. [Build provenance](https://cli.github.com/manual/gh_attestation_verify)
links the installer bytes to the GitHub-hosted workflow and source revision. It covers
the two installers. The checksum list itself is outside that attestation. Neither check
establishes Windows publisher trust or guarantees the software is safe.

### Install and update

After successful verification, run the exact installer you checked if Windows permits it.
It installs for your Windows account without administrator rights.

Open `THIRD-PARTY-NOTICES.txt` next to `yaw.exe` for licenses and source instructions.
The `ThirdParty` folder includes the unmodified option-ext source, its MPL-2.0 license
and Rust library notices. These files follow your chosen install folder. Uninstalling
removes them even if you keep your settings.

YAW doesn't check for updates. Compare **About YAW** with the latest published release.
For each upgrade, [verify the new download](#verify-your-download), choose **Exit** from
the tray menu and install over your existing version, keeping your application data.
See the [release policy](docs/RELEASING.md) for the checks before publication.

## Set up your day

1. Start YAW and click its sun or moon icon in the system tray to open settings. By default,
   Light starts at 07:00 and Dark at 19:00. Both leave your wallpaper alone.
2. Drag the handles on the timeline or type two local times. Light must start before Dark.
   In the example above, Light starts at 08:00 and Dark starts at 17:00.
3. In each column, choose **Picture** or **Color**, then **Single** or **Slideshow**.
   For a slideshow, pick a folder or make a list of colors, set the interval (1–1440 minutes)
   and choose whether to shuffle. Picture slideshows can include subfolders. For pictures,
   choose **Fill**, **Fit**, **Stretch**, **Tile**, **Center** or **Span**. With Fit or Center,
   you can also pick the color around the picture.
4. Close settings. YAW saves changes automatically and keeps running in the tray.
   **Start with Windows** is on by default.

Choose **Don't change** to bring back the background you had before YAW changed it and
leave it alone during that period. **Reset all…** restores the default times and backgrounds
after confirmation. It keeps your recent colors and startup preference.

### Temporary changes

Right-click the tray icon to switch modes now, advance slideshows with **Next background**
or **Pause** automatic changes for an hour, until the next switch or until you resume.
A manual switch lasts until the next scheduled switch. Choose **Back to schedule** in
settings to end it early.

### Multiple displays

All displays follow the same schedule. A shared slideshow can show the same picture or
color on every display or a different one on each. To give one screen its own settings,
click **Identify displays**, then **Customize** beside its number in the Light or Dark
column. The other column stays as it was. YAW remembers your choices when you disconnect
a display.

![Display 2 uses its own HDR folder in Light. Both displays share a color in Dark.](docs/images/displays.png)

## Privacy

YAW makes no network requests and writes no logs. It has no accounts, telemetry or analytics.
WebView2 runs only while settings are open. If it crashes, Windows' diagnostic data settings
determine whether a crash report goes to Microsoft.

YAW saves settings, including picture and folder paths, in `%LocalAppData%\Yaw\config.json`.
It identifies displays by a hash of the Windows monitor path and saves model names when
available. In the same folder, `state.json` records slideshow positions, your previous background
settings and what YAW last applied. YAW also keeps its notification icon, WebView2 data
and any pictures it renders for individual displays there. Previews and thumbnails stay in memory.

**About YAW → Copy details** puts the version, Windows build, current problems and settings
on your clipboard. It replaces picture and folder paths with placeholders. You decide
whether to share the report.

To remove saved data when uninstalling, select **Delete the application data**. The
uninstaller removes YAW's startup entry and notification registration either way.

## Windows limits

### Wallpapers and displays

| Windows behavior | What to expect in YAW |
| --- | --- |
| Windows changes the wallpaper on the current virtual desktop only. | Other virtual desktops keep their backgrounds. Switching desktops can put one picture on all displays until YAW next applies their individual backgrounds. |
| Each wallpaper goes into **Recent images** in Windows Settings. | A slideshow can push your pictures off the list. YAW leaves the history alone. Use **Browse** to choose a picture again. |
| Applying a background turns off Windows Spotlight. Windows offers no documented way for an app to turn it back on. | YAW reads the Spotlight setting. When restoring your background, it shows your saved color and offers **Open Settings** so you can turn Spotlight back on. |
| Windows runs one slideshow across displays and keeps the old pictures when it restarts. | YAW restores the Windows slideshow when all displays return to **Don't change**. It advances each display once to show the slideshow immediately, skipping one picture. While other displays still use YAW backgrounds, it restores individual pictures or the saved color instead. |
| Windows shares one fit and background color across displays. It can't mix a solid color on one display with a picture on another. | YAW renders a picture at the display's size when it needs a different fit or border color. It renders solid colors as pictures when needed, too. |
| Redrawing HDR pictures would lose HDR. Windows doesn't report HDR wallpaper support. | YAW uses the shared Windows fit and color for HDR pictures. It skips `.jxr` files with a message before Windows 11 24H2 (build 26100). |
| **Span** applies to all displays. Pictures set one display at a time don't span. | YAW sets one picture across all displays and reapplies Span. If any connected display has its own settings for that mode, YAW uses **Fill** without changing the saved choice. |
| Windows may lack a working WebP decoder. | YAW skips WebP files and points you to WebP Image Extensions in the Microsoft Store. It installs nothing. |
| Windows doesn't expose its display numbers to apps. | YAW numbers the main display first, then the others from left to right. **Identify displays** shows YAW's numbers on the screens. |
| Changing ports can change a monitor's path. Windows may also omit its model name. | A new path gets shared settings. YAW remembers the old settings and can identify a display without its name. |

### Startup, notifications and installation

- Windows has its own startup switch. If YAW is disabled in **Settings → Apps → Startup**,
  turn it back on there. YAW only manages its own startup entry.
- Windows remembers the name and icon from an app's first notification. YAW registers both
  at startup. Older installations may still show the app identifier. Notifications say
  **Windows PowerShell** if registration fails or you run YAW from `target\debug` or `target\release`.
- Windows keeps its own startup switch, notification settings and history, and tray preferences
  after uninstall. Keeping application data also keeps the installer's folder and language preferences.
- [Microsoft Defender SmartScreen](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/smartscreen-reputation)
  may warn about the unsigned download. On Windows 11, [Smart App Control](https://support.microsoft.com/en-us/windows/security/threat-malware-protection/smart-app-control-frequently-asked-questions)
  in enforcement mode can block both setup and the installed app if their reputation
  is insufficient. Keep Windows protection on. Where policy allows, you can
  [build from reviewed source](#development). Windows may block a local build too.
- Windows tar can unpack the build inputs but can't inspect the solid LZMA NSIS setup.
  The installer build uses full 7-Zip to check the compressed files without running setup.
  Installing YAW needs no archive tools.

<details>
<summary>WebView2, window appearance and implementation details</summary>

| Windows behavior | How YAW handles it |
| --- | --- |
| WebView2 can contact Microsoft for experiments, component updates and sign-in. | YAW disables these background connections with browser arguments. Since feature names can change, tests watch for TCP connections and lasting UDP sockets on startup. |
| WebView2 checks for an IPv6 route on page load. | The brief UDP socket sends no packet. YAW loads only its own page and blocks host lookups other than `localhost`. |
| WebView2 crash reporting depends on Windows diagnostics. | Tauri doesn't expose the WebView2 option to handle these reports separately. Windows settings determine whether a report goes to Microsoft. |
| Starting WebView2 takes time, especially when loading graphics drivers. Keeping a hidden window uses memory. | YAW starts WebView2 on demand, uses software rendering and shuts it down when settings close. |
| A new window can flash white. Mica needs transparent content and Windows 11 22H2 or later. | YAW starts with the current theme's solid color and updates it on theme changes. It enables transparency only if Windows accepts Mica. |
| Windows uses fixed images for shortcuts, installers, executables and notifications, and rescales icons on displays with different scaling. | YAW changes the tray and window icons with the theme. It selects sizes at system DPI and keeps the split sun and moon icon elsewhere. |
| Windows file dialogs need an owner window and a single-threaded apartment. | YAW opens one dialog at a time on a separate thread, with the settings window as its owner, so switching can continue. |
| A file lock and a read-only file can both cause access denied during replacement. | YAW keeps pending settings and state and retries the final rename. |
| Windows reuses process IDs. | WebView2 tests check process start times to avoid counting an older process as a child. |
| Common Controls 6 needs an application manifest, including for tests that link Tauri. | Tauri's build step supplies the manifest. Adding a second one would break linking. |
| Windows module lookup ignores case. | The timeline modules use distinct names, `timeline.ts` and `ScheduleTimeline.tsx`. |

See the [Windows risk tests](docs/DESIGN.md#11-risks-to-test-first) for the observations behind these choices.

</details>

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

For either installer build, use Windows tar and a trusted full 7-Zip installation in
`%ProgramFiles%\7-Zip`, or set `YAW_7ZIP` to the absolute path to `7z.exe` beside
`7z.dll` outside the checkout. The first build verifies and unpacks NSIS 3.13 and the
Tauri plugin under `target/.tauri`. Each build checks those tools, fetches pinned
notice inputs over HTTPS and verifies the setup. See the
[release checks](docs/RELEASING.md#third-party-notices-and-source) for details.

To cross-build ARM64, also install Visual Studio's ARM64 C++ tools, then run:

```
rustup target add aarch64-pc-windows-msvc
node scripts/check.mjs ui-build app-build-arm64 installer-arm64
```

The ARM64 steps belong to neither `dev` nor `gate`. The installer is in
`target/aarch64-pc-windows-msvc/release/bundle/nsis`; runtime testing needs an ARM64 PC.

See the [design](docs/DESIGN.md), [roadmap](docs/ROADMAP.md), [UI mockup](design/mockup/index.html)
and [contributor guidelines](AGENTS.md).

## License

YAW uses the [MIT License](LICENSE). Dependencies retain their own licenses.
