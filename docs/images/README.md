# YAW images

Use the settings pair in the README and release notes. Both show the same schedule,
with Light starting at 08:00 and Dark at 17:00.

| Image | What it shows | Browser fixture |
| --- | --- | --- |
| [Light settings](settings-light.png) | A daytime picture slideshow and a nighttime color slideshow | `normal` |
| [Dark settings](settings-dark.png) | A manual switch to Dark with the option to return to the schedule | `manual-switch` |
| [Two displays](displays.png) | Display 2 uses its own HDR folder in Light. Both displays share a color in Dark. | `displays-two` |
| [GitHub social preview](social-preview.png) | The same mountain lake by day and night | [Banner artwork](../../design/social-preview.html) |

## Refreshing the images

Render the banner in Edge at 1280 × 640 with a device scale factor of 1. The same
HTML file at 480 × 270 with `#day`, `#night` or `#dusk` gives the three sample
wallpapers without the title.

For the settings images, work in a temporary copy of the UI outside the repository.
In the [browser fixtures](../../ui/src/contract/fixtures/), copy `normal.json` to
`manual-switch.json` in both `previews/` and `thumbnails/`. Keep the original snapshots.
Replace the picture payloads' solid swatches with PNG data URLs for the day, night and
split landscapes, in that order. Use the night landscape for display 2. Keep the
fictional paths consistent across snapshots, previews and thumbnails. Name the
first picture `Sunrise.jpg` and place it in the `Wallpapers\Day` folder.

Build with `vite build --mode browser` and serve the output on loopback. Open
`browser.html?fixture=<name>` in headless Edge at 2× with the matching color scheme. Use
1080 × 762 CSS pixels for the pair and 1080 × 986 for the two-display view so both
monitor rows and the footer fit. Check the active theme and visible paths before
publishing. Compress the PNGs losslessly and keep only `IHDR`, `IDAT` and `IEND`.
Keep raw captures and [visual check](../DESIGN.md#47-tests-and-guardrails) output outside the repository.
