#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! The pictures YAW's settings can show (DESIGN.md §5.4): each theme's picture and every file inside
//! each theme's picture slideshow folder, at any depth, whatever source and mode the theme uses now.
//! Once a snapshot of the user's own background exists, such a picture on screen counts as YAW's: it
//! is never saved as the user's, and it doesn't make YAW take the shared fit, color and rotation from
//! the screen, also while Windows' slideshow or Spotlight is on. The first snapshot takes the screen
//! as it is.
//!
//! The API under test is imported inside each test and helper, so that this file stands alone.
//! All data is synthetic: paths use the `C:/Users/you/...` placeholder with forward slashes (the
//! same answer on every platform), display keys are made up, and `exists` is an in-memory closure.

use std::collections::BTreeMap;
use std::path::PathBuf;

use yaw_core::appearance::{Color, Fit};
use yaw_core::config::{Config, Source};
use yaw_core::own_background::{GroupAction, GroupInput, GroupStep, GroupTakeover};
use yaw_core::state::{AppliedBackground, DisplayKey, LastApplied, OwnBackground, WindowsRotation};

// ---------------------------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------------------------

/// The Light theme's picture.
const L: &str = "C:/Users/you/Pictures/Light/sun.jpg";
/// The Dark theme's picture.
const D: &str = "C:/Users/you/Pictures/Dark/moon.jpg";
/// The Light theme's slideshow folder.
const LF: &str = "C:/Users/you/Pictures/Day";
/// A sibling folder whose name starts with the Light folder's name.
const LF2: &str = "C:/Users/you/Pictures/Day2";
/// The Dark theme's slideshow folder.
const DF: &str = "C:/Users/you/Pictures/Night";
/// The user's saved pictures.
const U: &str = "C:/Users/you/Own/mine.jpg";
const U2: &str = "C:/Users/you/Own/other.jpg";
/// A new picture the user set.
const V: &str = "C:/Users/you/Own/new.jpg";

const SAVED_FIT: Fit = Fit::Center;
const SAVED_COLOR: Color = Color::rgb(0x11, 0x22, 0x33);
const USER_FIT: Fit = Fit::Tile;
const USER_COLOR: Color = Color::rgb(0x61, 0x41, 0x21);
const SLIDE_FIT: Fit = Fit::Stretch;
const SLIDE_FILL: Color = Color::rgb(0x30, 0x31, 0x32);
/// YAW's colors.
const C1: Color = Color::rgb(0xAA, 0xBB, 0xCC);
const C2: Color = Color::rgb(0x44, 0x55, 0x66);

fn key(name: &str) -> DisplayKey {
    DisplayKey(name.to_owned())
}

fn path(text: &str) -> PathBuf {
    PathBuf::from(text)
}

/// `name` inside `folder`.
fn inside(folder: &str, name: &str) -> PathBuf {
    path(&format!("{folder}/{name}"))
}

/// Light on Color with a picture and a slideshow folder (subfolders off); Dark on "Don't change"
/// with a picture and a slideshow folder.
fn config() -> Config {
    let mut config = Config::default();
    config.light.background.source = Source::Color;
    config.light.background.picture.path = Some(path(L));
    config.light.background.picture_slideshow.folder = Some(path(LF));
    config.light.background.picture_slideshow.include_subfolders = false;
    config.dark.background.source = Source::None;
    config.dark.background.picture.path = Some(path(D));
    config.dark.background.picture_slideshow.folder = Some(path(DF));
    config
}

/// The saved snapshot: U on A, the saved fit and color, no rotation.
fn saved_one() -> OwnBackground {
    OwnBackground {
        pictures: BTreeMap::from([(key("A"), Some(path(U)))]),
        fit: SAVED_FIT,
        color: SAVED_COLOR,
        rotation: None,
    }
}

fn screen(
    pictures: &[(&str, PathBuf)],
    fit: Fit,
    color: Color,
    rotation: Option<WindowsRotation>,
) -> OwnBackground {
    OwnBackground {
        pictures: pictures
            .iter()
            .map(|(name, picture)| (key(name), Some(picture.clone())))
            .collect(),
        fit,
        color,
        rotation,
    }
}

fn applied(entries: &[(&str, AppliedBackground)]) -> BTreeMap<DisplayKey, AppliedBackground> {
    entries
        .iter()
        .map(|(name, background)| (key(name), background.clone()))
        .collect()
}

fn last(entries: &[(&str, AppliedBackground)]) -> LastApplied {
    LastApplied {
        backgrounds: applied(entries),
        ..LastApplied::default()
    }
}

/// `take_over_group_with` with the configured pictures of `config()`; every file exists.
fn take_over(
    changes: &BTreeMap<DisplayKey, AppliedBackground>,
    screen: &OwnBackground,
    last_applied: &LastApplied,
    saved: Option<&OwnBackground>,
) -> GroupTakeover {
    use yaw_core::own_background::{ConfiguredPictures, take_over_group_with};

    let input = GroupInput {
        changes,
        screen,
        last_applied,
        saved,
    };
    take_over_group_with(input, &ConfiguredPictures::from_config(&config()), |_| true)
}

// ---------------------------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------------------------

#[test]
fn configured_pictures_come_from_both_themes() {
    use yaw_core::own_background::ConfiguredPictures;

    let set = ConfiguredPictures::from_config(&config());
    for picture in [
        path(L),
        path(D),
        inside(LF, "a.jpg"),
        inside(DF, "c.jpg"),
        inside(LF, "sub/deeper/x.jpg"),
    ] {
        assert!(set.contains(&picture), "{} is configured", picture.display());
    }
    for picture in [path(LF), inside(LF2, "x.jpg"), path(U)] {
        assert!(!set.contains(&picture), "{} is not configured", picture.display());
    }

    let empty = ConfiguredPictures::from_config(&Config::default());
    for picture in [path(U), path(L), inside(LF, "a.jpg")] {
        assert!(
            !empty.contains(&picture),
            "{} is not in the default config",
            picture.display()
        );
    }

    let mut blank = config();
    blank.light.background.picture_slideshow.folder = Some(PathBuf::new());
    blank.dark.background.picture_slideshow.folder = None;
    let blank = ConfiguredPictures::from_config(&blank);
    for picture in [path(U), inside(LF2, "x.jpg")] {
        assert!(
            !blank.contains(&picture),
            "{} is not inside an empty folder",
            picture.display()
        );
    }
}

#[test]
fn a_configured_picture_on_screen_is_not_saved() {
    let changes = applied(&[("A", AppliedBackground::Color { value: C2 })]);
    let last_applied = last(&[("A", AppliedBackground::Color { value: C1 })]);
    let saved = saved_one();

    for reading in [
        path(L),
        path(D),
        inside(LF, "a.jpg"),
        inside(DF, "c.jpg"),
        inside(LF, "sub/deeper/x.jpg"),
    ] {
        let shown = screen(&[("A", reading.clone())], USER_FIT, USER_COLOR, None);
        assert_eq!(
            take_over(&changes, &shown, &last_applied, Some(&saved)),
            GroupTakeover {
                snapshot: Some(saved_one()),
                step: GroupAction::None,
            },
            "{} is YAW's",
            reading.display()
        );
    }

    for reading in [path(V), inside(LF2, "x.jpg")] {
        let shown = screen(&[("A", reading.clone())], USER_FIT, USER_COLOR, None);
        assert_eq!(
            take_over(&changes, &shown, &last_applied, Some(&saved)),
            GroupTakeover {
                snapshot: Some(OwnBackground {
                    pictures: BTreeMap::from([(key("A"), Some(reading.clone()))]),
                    fit: USER_FIT,
                    color: USER_COLOR,
                    rotation: None,
                }),
                step: GroupAction::None,
            },
            "{} is the user's",
            reading.display()
        );
    }
}

#[test]
fn entering_own_restores_the_saved_picture_not_a_leftover() {
    let changes = applied(&[("A", AppliedBackground::Own)]);
    let last_applied = last(&[(
        "A",
        AppliedBackground::Picture {
            path: inside(LF, "b.jpg"),
            fit: SLIDE_FIT,
            fill: SLIDE_FILL,
        },
    )]);
    let shown = screen(&[("A", inside(LF, "a.jpg"))], SLIDE_FIT, SLIDE_FILL, None);
    let saved = saved_one();

    assert_eq!(
        take_over(&changes, &shown, &last_applied, Some(&saved)),
        GroupTakeover {
            snapshot: Some(saved_one()),
            step: GroupAction::Apply(GroupStep {
                affected: BTreeMap::from([(key("A"), Some(path(U)))]),
                fit: Some(SAVED_FIT),
                color: Some(SAVED_COLOR),
                rotation: None,
                fallbacks: BTreeMap::new(),
            }),
        }
    );
}

#[test]
fn windows_slideshow_or_spotlight_on_still_counts_as_yaws() {
    let changes = applied(&[("A", AppliedBackground::Color { value: C2 })]);
    let last_applied = last(&[("A", AppliedBackground::Color { value: C1 })]);
    let saved = saved_one();

    for rotation in [
        WindowsRotation::Slideshow {
            folder: path(LF),
            interval_ms: 600_000,
            shuffle: false,
        },
        WindowsRotation::Spotlight,
    ] {
        let shown = screen(
            &[("A", inside(LF, "a.jpg"))],
            USER_FIT,
            USER_COLOR,
            Some(rotation.clone()),
        );
        assert_eq!(
            take_over(&changes, &shown, &last_applied, Some(&saved)),
            GroupTakeover {
                snapshot: Some(saved_one()),
                step: GroupAction::None,
            },
            "rotation {rotation:?}"
        );
    }
}

#[test]
fn the_first_snapshot_takes_the_screen_as_it_is() {
    let changes = applied(&[
        ("A", AppliedBackground::Color { value: C2 }),
        ("B", AppliedBackground::Color { value: C2 }),
    ]);
    let last_applied = LastApplied::default();
    let shown = screen(
        &[("A", inside(LF, "a.jpg")), ("B", path(L))],
        USER_FIT,
        USER_COLOR,
        None,
    );

    assert_eq!(
        take_over(&changes, &shown, &last_applied, None),
        GroupTakeover {
            snapshot: Some(shown.clone()),
            step: GroupAction::None,
        }
    );
}

#[test]
fn a_user_change_in_the_period_is_left_alone_but_not_saved() {
    let saved = OwnBackground {
        pictures: BTreeMap::from([(key("A"), Some(path(U))), (key("B"), Some(path(U2)))]),
        fit: SAVED_FIT,
        color: SAVED_COLOR,
        rotation: None,
    };
    let changes = applied(&[("B", AppliedBackground::Own)]);
    let last_applied = last(&[
        ("A", AppliedBackground::Own),
        (
            "B",
            AppliedBackground::Picture {
                path: path(L),
                fit: SAVED_FIT,
                fill: SAVED_COLOR,
            },
        ),
    ]);
    let shown = screen(
        &[("A", inside(LF, "a.jpg")), ("B", path(L))],
        SAVED_FIT,
        SAVED_COLOR,
        None,
    );

    let result = take_over(&changes, &shown, &last_applied, Some(&saved));
    assert_eq!(
        result.step,
        GroupAction::Apply(GroupStep {
            affected: BTreeMap::from([(key("B"), Some(path(U2)))]),
            fit: Some(SAVED_FIT),
            color: Some(SAVED_COLOR),
            rotation: None,
            fallbacks: BTreeMap::new(),
        }),
        "A is left alone as a user change"
    );
    assert_eq!(result.snapshot, Some(saved), "A keeps the saved picture");
}

#[test]
fn no_configured_pictures_is_the_old_rule() {
    use yaw_core::own_background::{ConfiguredPictures, take_over_group, take_over_group_with};

    let changes = applied(&[("A", AppliedBackground::Own)]);
    let last_applied = last(&[(
        "A",
        AppliedBackground::Picture {
            path: inside(LF, "b.jpg"),
            fit: SLIDE_FIT,
            fill: SLIDE_FILL,
        },
    )]);
    let shown = screen(&[("A", inside(LF, "a.jpg"))], SLIDE_FIT, SLIDE_FILL, None);
    let saved = saved_one();
    let input = GroupInput {
        changes: &changes,
        screen: &shown,
        last_applied: &last_applied,
        saved: Some(&saved),
    };

    let old = take_over_group(input.clone(), |_| true);
    let with_none = take_over_group_with(input, &ConfiguredPictures::default(), |_| true);
    assert_eq!(old, with_none);
    assert_eq!(
        old,
        GroupTakeover {
            snapshot: Some(OwnBackground {
                pictures: BTreeMap::from([(key("A"), Some(inside(LF, "a.jpg")))]),
                fit: SLIDE_FIT,
                color: SLIDE_FILL,
                rotation: None,
            }),
            step: GroupAction::Apply(GroupStep {
                affected: BTreeMap::from([(key("A"), Some(inside(LF, "a.jpg")))]),
                fit: Some(SLIDE_FIT),
                color: Some(SLIDE_FILL),
                rotation: None,
                fallbacks: BTreeMap::new(),
            }),
        }
    );
}
