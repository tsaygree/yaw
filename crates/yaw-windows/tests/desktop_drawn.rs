#![cfg(windows)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Opt-in desktop tests of drawn pictures (DESIGN.md §4.7, §5.3): each display shows its own drawn
//! look, a drawn color beside a native picture, an HDR picture set as it is beside a drawn display,
//! and a redraw that alternates the display's drawn files. They change the real desktop of two
//! displays and put it back. Every test is ignored; they run only with the maintainer at the PC:
//! `cargo test -p yaw-windows --test desktop_drawn -- --ignored --test-threads=1`.
//!
//! The guard (common/desktop_guard.rs, a copy of desktop_wallpaper.rs's) saves the desktop before a
//! test changes anything and restores and verifies it at the end, also when the test fails. Every
//! picture is generated in an owned temporary folder.

mod common;
#[path = "common/desktop_guard.rs"]
mod desktop_guard;
#[path = "common/wic.rs"]
mod wic;

use std::path::{Path, PathBuf};

use common::TempDir;
use desktop_guard::{Guard, long};
use windows::Win32::Graphics::Imaging::{GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA};
use yaw_core::appearance::{Color, Fit};
use yaw_core::interfaces::{Drawing, Drawn, Wallpaper};
use yaw_core::state::DisplayKey;
use yaw_windows::folder::WindowsPictureFolder;
use yaw_windows::wallpaper::WindowsWallpaper;

const RED: Color = Color::rgb(0xFF, 0, 0);
const BLUE: Color = Color::rgb(0, 0, 0xFF);

/// The first two connected displays; panics when fewer are connected.
fn two_displays(wallpaper: &mut WindowsWallpaper) -> (DisplayKey, DisplayKey) {
    let keys = wallpaper.displays().unwrap();
    match keys.as_slice() {
        [first, second, ..] => (first.clone(), second.clone()),
        _ => panic!("needs two displays"),
    }
}

/// A 64 x 32 PNG, left half red, right half green, at its canonical long path.
fn two_colors(dir: &TempDir, name: &str) -> PathBuf {
    let path = dir.join(name);
    let mut pixels = Vec::new();
    for _ in 0..32 {
        for x in 0..64 {
            pixels.extend_from_slice(if x < 32 {
                &[0, 0, 255, 255]
            } else {
                &[0, 255, 0, 255]
            });
        }
    }
    wic::encode(
        &path,
        GUID_ContainerFormatPng,
        &[wic::Frame {
            width: 64,
            height: 32,
            format: GUID_WICPixelFormat32bppBGRA,
            stride: 64 * 4,
            pixels,
        }],
    );
    long(&path)
}

fn picture(path: &Path, fit: Fit, fill: Color) -> Drawn {
    Drawn::Picture {
        path: path.to_path_buf(),
        fit,
        fill,
    }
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

/// A drawing folder in the owned temporary folder, by its canonical long path.
fn drawing_folder(dir: &TempDir) -> WindowsPictureFolder {
    let rendered = dir.dir("Rendered");
    WindowsPictureFolder::drawing_into(long(&rendered))
}

#[test]
#[ignore = "desktop test: changes the real desktop; run only with the maintainer"]
fn each_display_shows_its_own_drawn_look() {
    let dir = TempDir::new();
    let mut wallpaper = WindowsWallpaper;
    let (first, second) = two_displays(&mut wallpaper);
    let source = two_colors(&dir, "two-colors.png");
    let mut folder = drawing_folder(&dir);
    let mut guard = Guard::arm();

    let one = folder
        .draw(&first, &picture(&source, Fit::Center, RED), None)
        .unwrap();
    let two = folder
        .draw(&second, &picture(&source, Fit::Fit, BLUE), None)
        .unwrap();
    assert_eq!(wallpaper.set_picture(&first, &one), Ok(()));
    assert_eq!(wallpaper.set_picture(&second, &two), Ok(()));
    assert_eq!(shows(&mut wallpaper, &first), Some(one));
    assert_eq!(shows(&mut wallpaper, &second), Some(two));

    assert_eq!(guard.restore(), Ok(()));
}

#[test]
#[ignore = "desktop test: changes the real desktop; run only with the maintainer"]
fn color_beside_a_picture() {
    let dir = TempDir::new();
    let mut wallpaper = WindowsWallpaper;
    let (first, second) = two_displays(&mut wallpaper);
    let native = two_colors(&dir, "native.png");
    let mut folder = drawing_folder(&dir);
    let mut guard = Guard::arm();

    let color = folder.draw(&second, &Drawn::Color(BLUE), None).unwrap();
    assert_eq!(wallpaper.set_picture(&first, &native), Ok(()));
    assert_eq!(wallpaper.set_picture(&second, &color), Ok(()));
    assert_eq!(shows(&mut wallpaper, &first), Some(native));
    assert_eq!(shows(&mut wallpaper, &second), Some(color));

    assert_eq!(guard.restore(), Ok(()));
}

#[test]
#[ignore = "desktop test: changes the real desktop; run only with the maintainer"]
fn hdr_beside_a_drawn_display() {
    let dir = TempDir::new();
    let mut wallpaper = WindowsWallpaper;
    let (first, second) = two_displays(&mut wallpaper);
    let hdr_path = dir.join("bright.jxr");
    wic::jpeg_xr(&hdr_path, 64, 32);
    let hdr = long(&hdr_path);
    let source = two_colors(&dir, "two-colors.png");
    let mut folder = drawing_folder(&dir);
    let mut guard = Guard::arm();

    let drawn = folder
        .draw(&second, &picture(&source, Fit::Fit, RED), None)
        .unwrap();
    assert_eq!(wallpaper.set_picture(&first, &hdr), Ok(()));
    assert_eq!(wallpaper.set_picture(&second, &drawn), Ok(()));
    assert_eq!(shows(&mut wallpaper, &first), Some(hdr), "the .jxr as it is");
    assert_eq!(shows(&mut wallpaper, &second), Some(drawn));

    assert_eq!(guard.restore(), Ok(()));
}

#[test]
#[ignore = "desktop test: changes the real desktop; run only with the maintainer"]
fn redraw_alternates_files() {
    let dir = TempDir::new();
    let mut wallpaper = WindowsWallpaper;
    let (first, _second) = two_displays(&mut wallpaper);
    let source = two_colors(&dir, "two-colors.png");
    let mut folder = drawing_folder(&dir);
    let mut guard = Guard::arm();

    let mut readings = Vec::new();
    for _ in 0..2 {
        let shown = shows(&mut wallpaper, &first);
        let file = folder
            .draw(&first, &picture(&source, Fit::Center, RED), shown.as_deref())
            .unwrap();
        assert_eq!(wallpaper.set_picture(&first, &file), Ok(()));
        readings.push(shows(&mut wallpaper, &first).unwrap());
    }
    let names: Vec<String> = readings
        .iter()
        .map(|reading| reading.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        names,
        vec![format!("{}-a.png", first.0), format!("{}-b.png", first.0)]
    );

    assert_eq!(guard.restore(), Ok(()));
}
