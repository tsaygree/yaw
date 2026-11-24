#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Pictures YAW's per-display settings can show (DESIGN.md §5.4, §6.7): each display entry's own
//! Light and Dark picture and every file inside its own slideshow folders count as YAW's, whether the
//! display is connected and whatever source and mode it uses now. Such a picture on screen, left on
//! another virtual desktop, is never saved as the user's once a snapshot exists; the first snapshot
//! still takes the screen as it is.
//!
//! All data is synthetic: paths use the `C:/Users/you/...` placeholder with forward slashes, display
//! keys are made up, and `exists` is an in-memory closure.

use std::collections::BTreeMap;
use std::path::PathBuf;

use yaw_core::appearance::{Color, Fit, Theme};
use yaw_core::config::{Background, Config, DisplaySettings, DisplayTheme, Mode, Source};
use yaw_core::own_background::{ConfiguredPictures, GroupInput, take_over_group_with};
use yaw_core::state::{AppliedBackground, DisplayKey, LastApplied, OwnBackground};

/// A's own Light picture (its Light source is "Don't change").
const A_LIGHT: &str = "C:/Users/you/Pictures/Mine/sun.jpg";
/// A's own Dark slideshow folder.
const A_DARK: &str = "C:/Users/you/Pictures/MineDark";
/// A sibling folder whose name starts with A's Dark folder's name.
const A_DARK2: &str = "C:/Users/you/Pictures/MineDarkOther";
/// D's own Light picture and slideshow folder, unused by its Color source.
const D_PICTURE: &str = "C:/Users/you/Pictures/Other/d1.jpg";
const D_FOLDER: &str = "C:/Users/you/Pictures/OtherFolder";
/// The shared settings' pictures.
const SHARED: &str = "C:/Users/you/Pictures/Single/shared.jpg";
const U: &str = "C:/Users/you/Own/mine.jpg";
const U2: &str = "C:/Users/you/Own/other.jpg";

fn key(name: &str) -> DisplayKey {
    DisplayKey(name.to_owned())
}

fn path(text: &str) -> PathBuf {
    PathBuf::from(text)
}

fn entry(light: Option<Background>, dark: Option<Background>) -> DisplaySettings {
    DisplaySettings {
        name: None,
        light: light.map(|background| DisplayTheme { background }),
        dark: dark.map(|background| DisplayTheme { background }),
    }
}

/// Shared: Light single picture SHARED, Dark none. A: Light "Don't change" with a picture path
/// kept, Dark a picture slideshow of A_DARK. D (never connected in these tests): Light a color with
/// a picture and a folder kept. E: empty picture path and folder.
fn config() -> Config {
    let mut config = Config::default();
    config.light.background.source = Source::Picture;
    config.light.background.mode = Mode::Single;
    config.light.background.picture.path = Some(path(SHARED));

    let mut a_light = Background::defaults(Theme::Light);
    a_light.source = Source::None;
    a_light.picture.path = Some(path(A_LIGHT));
    let mut a_dark = Background::defaults(Theme::Dark);
    a_dark.source = Source::Picture;
    a_dark.mode = Mode::Slideshow;
    a_dark.picture_slideshow.folder = Some(path(A_DARK));
    config
        .displays
        .insert(key("A"), entry(Some(a_light), Some(a_dark)));

    let mut d_light = Background::defaults(Theme::Light);
    d_light.source = Source::Color;
    d_light.picture.path = Some(path(D_PICTURE));
    d_light.picture_slideshow.folder = Some(path(D_FOLDER));
    config.displays.insert(key("D"), entry(Some(d_light), None));

    let mut e_dark = Background::defaults(Theme::Dark);
    e_dark.picture.path = Some(path(""));
    e_dark.picture_slideshow.folder = Some(path(""));
    config.displays.insert(key("E"), entry(None, Some(e_dark)));
    config
}

#[test]
fn configured_includes_each_own_theme_even_disconnected() {
    let configured = ConfiguredPictures::from_config(&config());
    assert!(configured.contains(&path(A_LIGHT)), "A's own Light picture");
    assert!(
        configured.contains(&path(&format!("{A_DARK}/x.jpg"))),
        "inside A's own Dark folder"
    );
    assert!(
        configured.contains(&path(&format!("{A_DARK}/sub/y.jpg"))),
        "at any depth"
    );
    assert!(configured.contains(&path(D_PICTURE)), "D's unused own picture");
    assert!(
        configured.contains(&path(&format!("{D_FOLDER}/z.jpg"))),
        "D's unused own folder"
    );
    assert!(configured.contains(&path(SHARED)), "the shared picture as before");

    assert!(!configured.contains(&path(A_DARK)), "the folder itself");
    assert!(
        !configured.contains(&path(&format!("{A_DARK2}/x.jpg"))),
        "a sibling with the same prefix"
    );
    assert!(!configured.contains(&path("")), "empty paths are skipped");
    assert!(!configured.contains(&path(U)), "the user's picture");
}

#[test]
fn takeover_protects_display_selections_on_other_desktops() {
    let configured = ConfiguredPictures::from_config(&config());
    let shown = path(&format!("{A_DARK}/x.jpg"));
    // A shows a picture of its own Dark slideshow (left on another virtual desktop); B changes.
    let screen = OwnBackground {
        pictures: BTreeMap::from([(key("A"), Some(shown.clone())), (key("B"), Some(path(U2)))]),
        fit: Fit::Center,
        color: Color::rgb(0x12, 0x34, 0x56),
        rotation: None,
    };
    let saved = OwnBackground {
        pictures: BTreeMap::from([(key("A"), Some(path(U))), (key("B"), Some(path(U2)))]),
        fit: Fit::Center,
        color: Color::rgb(0x12, 0x34, 0x56),
        rotation: None,
    };
    let changes = BTreeMap::from([(
        key("B"),
        AppliedBackground::Picture {
            path: path(SHARED),
            fit: Fit::Fill,
            fill: Color::WHITE,
        },
    )]);
    let last_applied = LastApplied::default();
    let result = take_over_group_with(
        GroupInput {
            changes: &changes,
            screen: &screen,
            last_applied: &last_applied,
            saved: Some(&saved),
        },
        &configured,
        |_| true,
    );
    assert_eq!(
        result
            .snapshot
            .as_ref()
            .map(|s| s.pictures.get(&key("A")).cloned()),
        Some(Some(Some(path(U)))),
        "the user's picture stays saved"
    );
    assert_eq!(result.snapshot, Some(saved));

    // The first snapshot takes the screen as it is.
    let result = take_over_group_with(
        GroupInput {
            changes: &changes,
            screen: &screen,
            last_applied: &last_applied,
            saved: None,
        },
        &configured,
        |_| true,
    );
    assert_eq!(result.snapshot, Some(screen));
}
