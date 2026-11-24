//! YAW's Windows layer: the real implementations of `yaw-core`'s interfaces (theme in the registry,
//! wallpaper through `IDesktopWallpaper`, folder scans, image checks through WIC) and the system
//! events (wake, unlock, sign-in, clock, time zone and display changes).
//!
//! It stays thin: behaviour lives in `yaw-core`, so only a few small functions here need a real
//! desktop to test (DESIGN.md §4.1). The risk-test commands live in `examples/`.
//! `folder` implements filesystem queries and YAW's drawn files, `picture` provides WIC probes and in-memory PNG
//! thumbnails and also draws a display's background in memory (DESIGN.md §5.3), and `failure` maps Windows
//! errors to core labels.
//! `system_events` turns Windows' wake, lock, unlock, clock and display messages into engine messages.
//! `theme` switches the app and system theme through the registry and tells running apps (DESIGN.md §5.1).
//! `wallpaper` implements confirmed desktop wallpaper calls and rotation snapshots.
//! `display` reads monitor model names and the display layout behind opaque display keys.
//! `identify` shows each display's number on its screen for a moment (DESIGN.md §9.1).
//! `capability` provides a read-only report: HDR support from the Windows build, and whether WIC's WebP decoder works.
//! `app_identity` registers YAW's per-user notification identity, so Windows shows its notifications (DESIGN.md §9.4).
//! `backdrop` applies Mica to the settings window (DESIGN.md §9.6).
//! `autostart` keeps YAW's per-user start-with-Windows entry in the `Run` key (DESIGN.md §4.4).

#[cfg(windows)]
pub mod app_identity;
#[cfg(windows)]
pub mod autostart;
#[cfg(windows)]
pub mod backdrop;
#[cfg(windows)]
pub mod capability;
#[cfg(windows)]
mod com;
#[cfg(windows)]
pub mod display;
#[cfg(windows)]
pub mod failure;
#[cfg(windows)]
pub mod folder;
#[cfg(windows)]
pub mod identify;
#[cfg(windows)]
pub mod picture;
#[cfg(windows)]
pub mod system_events;
#[cfg(windows)]
pub mod theme;
#[cfg(windows)]
pub mod wallpaper;

#[cfg(windows)]
pub mod clipboard;
#[cfg(windows)]
pub mod dialog;
#[cfg(windows)]
pub mod settings;

#[cfg(windows)]
pub mod window_icon;
