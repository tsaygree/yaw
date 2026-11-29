#![cfg(windows)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Opt-in desktop tests of one picture on every display under Span (DESIGN.md §4.7, §5.3): Windows'
//! `set_picture_everywhere` sets one picture on two displays that showed different ones, with one call,
//! between the Span fit and Span again, and an unknown display among the listed ones changes nothing.
//! Windows' reported fit is Span by construction after a confirmed Span; the test shows that Windows
//! accepts Span again and keeps the one picture on both displays, and only a person can see that the
//! screens span. They change the real desktop of two displays and put it back. Every test is ignored; they run only with the maintainer at the PC:
//! `cargo test -p yaw-windows --test desktop_span -- --ignored --test-threads=1`.
//!
//! The guard (common/desktop_guard.rs, a copy of desktop_wallpaper.rs's) saves the desktop before a
//! test changes anything and restores and verifies it at the end, also when the test fails. Every
//! picture is generated in an owned temporary folder.

mod common;
#[path = "common/desktop_guard.rs"]
mod desktop_guard;
#[path = "common/wic.rs"]
mod wic;

use std::path::PathBuf;

use common::TempDir;
use desktop_guard::{Guard, long};
use yaw_core::appearance::Fit;
use yaw_core::interfaces::{Failure, FailureCause, Wallpaper};
use yaw_core::state::DisplayKey;
use yaw_windows::wallpaper::WindowsWallpaper;

/// The first two connected displays; panics when fewer are connected.
fn two_displays(wallpaper: &mut WindowsWallpaper) -> (DisplayKey, DisplayKey) {
    let keys = wallpaper.displays().unwrap();
    match keys.as_slice() {
        [first, second, ..] => (first.clone(), second.clone()),
        _ => panic!("needs two displays"),
    }
}

/// A key no connected display has.
fn unknown_display() -> DisplayKey {
    DisplayKey("0000000000000000".to_owned())
}

/// A 64 x 32 PNG of one color, at its canonical long path.
fn solid(dir: &TempDir, name: &str, color: [u8; 4]) -> PathBuf {
    let path = dir.join(name);
    wic::png(&path, 64, 32, color);
    long(&path)
}

/// What `display` shows now.
fn shows(wallpaper: &mut WindowsWallpaper, display: &DisplayKey) -> Option<PathBuf> {
    wallpaper
        .current()
        .unwrap()
        .pictures
        .get(display)
        .cloned()
        .flatten()
}

#[test]
#[ignore = "desktop test: changes the real desktop; run only with the maintainer"]
fn span_sets_one_picture_on_every_display() {
    let dir = TempDir::new();
    let mut wallpaper = WindowsWallpaper;
    let (first, second) = two_displays(&mut wallpaper);
    let p1 = solid(&dir, "one.png", [0xff, 0, 0, 0xff]);
    let p2 = solid(&dir, "two.png", [0, 0xff, 0, 0xff]);
    let p3 = solid(&dir, "span.png", [0, 0, 0xff, 0xff]);
    let mut guard = Guard::arm();

    assert_eq!(wallpaper.set_fit(Fit::Span), Ok(()));
    // Different pictures, so each is set one display at a time.
    assert_eq!(wallpaper.set_picture(&first, &p1), Ok(()));
    assert_eq!(wallpaper.set_picture(&second, &p2), Ok(()));

    // The engine's order: Span, the one call, Span again. Pictures set one display at a time under
    // Span leave Windows on Fill, even after the one call.
    assert_eq!(wallpaper.set_fit(Fit::Span), Ok(()));
    assert_eq!(
        wallpaper.set_picture_everywhere(&[first.clone(), second.clone()], &p3),
        Ok(())
    );
    assert_eq!(wallpaper.set_fit(Fit::Span), Ok(()), "Span again");
    let now = wallpaper.current().unwrap();
    assert_eq!(now.pictures.get(&first), Some(&Some(p3.clone())), "first");
    assert_eq!(now.pictures.get(&second), Some(&Some(p3)), "second");
    assert_eq!(now.fit, Fit::Span);
    assert_eq!(now.rotation, None);

    assert_eq!(guard.restore(), Ok(()));
}

#[test]
#[ignore = "desktop test: changes the real desktop; run only with the maintainer"]
fn an_unknown_display_changes_nothing() {
    let dir = TempDir::new();
    let mut wallpaper = WindowsWallpaper;
    let (first, second) = two_displays(&mut wallpaper);
    let p1 = solid(&dir, "one.png", [0xff, 0, 0, 0xff]);
    let p2 = solid(&dir, "two.png", [0, 0xff, 0, 0xff]);
    let p3 = solid(&dir, "span.png", [0, 0, 0xff, 0xff]);
    let mut guard = Guard::arm();

    assert_eq!(wallpaper.set_fit(Fit::Span), Ok(()));
    assert_eq!(wallpaper.set_picture(&first, &p1), Ok(()));
    assert_eq!(wallpaper.set_picture(&second, &p2), Ok(()));

    // The provided default would set `first` before failing; the Windows call looks up every
    // display first and sets nothing.
    assert_eq!(
        wallpaper.set_picture_everywhere(&[first.clone(), unknown_display()], &p3),
        Err(Failure::lasting(FailureCause::NotFound))
    );
    assert_eq!(shows(&mut wallpaper, &first), Some(p1), "first");
    assert_eq!(shows(&mut wallpaper, &second), Some(p2), "second");

    assert_eq!(guard.restore(), Ok(()));
}
