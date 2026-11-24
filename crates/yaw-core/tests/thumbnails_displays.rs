#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! Folder previews and current-picture previews of the listed displays (DESIGN.md §4.3, §9.5): each
//! theme's lists hold the column's entry first, then each listed display's own picture slideshow
//! folder (with its count) or current picture, in list order, without repeats. The single-demand
//! functions keep returning the column's entries only.
//!
//! The new functions are imported inside each test. All data is synthetic.

#[macro_use]
mod engine_support;

use std::path::PathBuf;

use engine_support::*;
use yaw_core::appearance::Theme;
use yaw_core::config::Background;
use yaw_core::contract::{Current, PictureCount, Snapshot};
use yaw_core::engine::Capabilities;
use yaw_core::state::DisplayKey;

const HDR: &str = "C:/Users/you/Pictures/HDR";

fn hdr(name: &str) -> PathBuf {
    path(&format!("{HDR}/{name}"))
}

fn caps(hdr: bool) -> Capabilities {
    Capabilities {
        hdr,
        ..Capabilities::default()
    }
}

/// An engine snapshot of colors_config() with HDR supported.
fn base() -> Snapshot {
    let world = World::with(&colors_config());
    let engine = start!(world, at("12:00"));
    let mut snapshot = engine.snapshot(&at("12:00"));
    snapshot.capabilities = caps(true);
    snapshot
}

fn picture(path: PathBuf) -> Current {
    Current::Picture {
        path,
        fit: SLIDE_FIT,
        fill: SLIDE_FILL,
    }
}

fn with_subfolders(folder: &str) -> Background {
    let mut background = slides_bg(folder);
    background.picture_slideshow.include_subfolders = true;
    background
}

fn count(pictures: u32, hdr: u32) -> Option<PictureCount> {
    Some(PictureCount { pictures, hdr })
}

/// A listed display's view: its Light current and count, its Dark current.
fn listed(
    display: DisplayKey,
    number: u32,
    connected: bool,
    light: Current,
    light_pictures: Option<PictureCount>,
    dark: Current,
) -> yaw_core::contract::DisplayView {
    use yaw_core::contract::{DisplaySize, DisplayThemeView, DisplayView};

    DisplayView {
        key: display,
        number,
        name: None,
        connected,
        size: connected.then_some(DisplaySize {
            width: 1920,
            height: 1080,
        }),
        light: DisplayThemeView {
            current: light,
            pictures: light_pictures,
        },
        dark: DisplayThemeView {
            current: dark,
            pictures: None,
        },
    }
}

fn d() -> DisplayKey {
    key("D")
}

fn e() -> DisplayKey {
    key("E")
}

/// Light: a slideshow of Day (count 3, 1 HDR) followed by A, with own folders on B (HDR), C (Day,
/// not connected) and D (Day with subfolders).
fn folders_snapshot() -> Snapshot {
    let mut snapshot = base();
    snapshot.config.light.background = slides_bg(DAY);
    snapshot.light.current = picture(day("a.jpg"));
    snapshot.light.pictures = count(3, 1);
    snapshot.config = set_own(snapshot.config, &b(), Theme::Light, Some(slides_bg(HDR)));
    snapshot.config = set_own(snapshot.config, &c(), Theme::Light, Some(slides_bg(DAY)));
    snapshot.config = set_own(snapshot.config, &d(), Theme::Light, Some(with_subfolders(DAY)));
    let dark = snapshot.dark.current.clone();
    snapshot.displays = vec![
        listed(a(), 1, true, picture(day("a.jpg")), None, dark.clone()),
        listed(
            b(),
            2,
            true,
            picture(hdr("aurora.jxr")),
            count(3, 2),
            dark.clone(),
        ),
        listed(c(), 3, false, picture(day("b.jpg")), None, dark.clone()),
        listed(d(), 4, true, picture(day("a.jpg")), count(5, 0), dark),
    ];
    snapshot
}

/// Current pictures: the column a.jpg; A a.jpg, B aurora.jxr (own), C b.jpg, D a color, E a file
/// that isn't a picture; Dark c.jpg on the column and on B.
fn currents_snapshot(hdr_supported: bool) -> Snapshot {
    use yaw_core::appearance::Color;

    let mut snapshot = base();
    snapshot.capabilities = caps(hdr_supported);
    snapshot.config.light.background = slides_bg(DAY);
    snapshot.config.dark.background = slides_bg(NIGHT);
    snapshot.light.current = picture(day("a.jpg"));
    snapshot.dark.current = picture(night("c.jpg"));
    snapshot.config = set_own(snapshot.config, &b(), Theme::Light, Some(slides_bg(HDR)));
    let dark = snapshot.dark.current.clone();
    let color = Current::Color {
        value: Color::rgb(0x44, 0x55, 0x66),
    };
    snapshot.displays = vec![
        listed(a(), 1, true, picture(day("a.jpg")), None, dark.clone()),
        listed(
            b(),
            2,
            true,
            picture(hdr("aurora.jxr")),
            None,
            picture(night("c.jpg")),
        ),
        listed(c(), 3, true, picture(day("b.jpg")), None, dark.clone()),
        listed(d(), 4, true, color, None, dark.clone()),
        listed(
            e(),
            5,
            true,
            picture(path("C:/Users/you/Pictures/Day/notes.txt")),
            None,
            dark,
        ),
    ];
    snapshot
}

fn current(theme: Theme, path: PathBuf) -> yaw_core::thumbnails::CurrentPicture {
    yaw_core::thumbnails::CurrentPicture { theme, path }
}

#[test]
fn without_displays_the_lists_hold_the_column_only() {
    use yaw_core::thumbnails::{current_picture_lists, wanted, wanted_lists};

    let mut snapshot = base();
    snapshot.config.light.background = slides_bg(DAY);
    snapshot.light.current = picture(day("a.jpg"));
    assert!(snapshot.displays.is_empty());

    let column = wanted(&snapshot)[0].clone().unwrap();
    assert_eq!(wanted_lists(&snapshot), [vec![column], vec![]]);
    assert_eq!(
        current_picture_lists(&snapshot),
        [vec![current(Theme::Light, day("a.jpg"))], vec![]]
    );
}

#[test]
fn display_folders_follow_the_column_without_repeats() {
    use yaw_core::thumbnails::{Preview, wanted_lists};

    let snapshot = folders_snapshot();
    let preview = |folder: &str, include_subfolders: bool, count: Option<PictureCount>| Preview {
        theme: Theme::Light,
        folder: path(folder),
        include_subfolders,
        capabilities: caps(true),
        count,
    };
    assert_eq!(
        wanted_lists(&snapshot),
        [
            vec![
                preview(DAY, false, count(3, 1)),
                preview(HDR, false, count(3, 2)),
                preview(DAY, true, count(5, 0)),
            ],
            vec![],
        ]
    );
}

#[test]
fn display_current_pictures_follow_the_column_without_repeats() {
    use yaw_core::thumbnails::current_picture_lists;

    assert_eq!(
        current_picture_lists(&currents_snapshot(true)),
        [
            vec![
                current(Theme::Light, day("a.jpg")),
                current(Theme::Light, hdr("aurora.jxr")),
                current(Theme::Light, day("b.jpg")),
            ],
            vec![current(Theme::Dark, night("c.jpg"))],
        ]
    );
    assert_eq!(
        current_picture_lists(&currents_snapshot(false)),
        [
            vec![
                current(Theme::Light, day("a.jpg")),
                current(Theme::Light, day("b.jpg")),
            ],
            vec![current(Theme::Dark, night("c.jpg"))],
        ]
    );
}

#[test]
fn the_single_demand_functions_are_unchanged() {
    use yaw_core::thumbnails::{Preview, current_pictures, wanted};

    assert_eq!(
        wanted(&folders_snapshot()),
        [
            Some(Preview {
                theme: Theme::Light,
                folder: path(DAY),
                include_subfolders: false,
                capabilities: caps(true),
                count: count(3, 1),
            }),
            None,
        ]
    );
    assert_eq!(
        current_pictures(&currents_snapshot(true)),
        [
            Some(current(Theme::Light, day("a.jpg"))),
            Some(current(Theme::Dark, night("c.jpg"))),
        ]
    );
}
