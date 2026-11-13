//! YAW's Windows layer: the real implementations of `yaw-core`'s interfaces (theme in the registry,
//! wallpaper through `IDesktopWallpaper`, folder scans, image checks through WIC) and the system
//! events (wake, unlock, sign-in, clock, time zone and display changes).
//!
//! It stays thin: behaviour lives in `yaw-core`, so only a few small functions here need a real
//! desktop to test (DESIGN.md §4.1). The risk-test commands live in `examples/`.
//! `folder` implements filesystem queries, `picture` provides WIC probes and in-memory PNG
//! thumbnails, and `failure` maps Windows errors to core labels.

#[cfg(windows)]
mod com;
#[cfg(windows)]
pub mod failure;
#[cfg(windows)]
pub mod folder;
#[cfg(windows)]
pub mod picture;
