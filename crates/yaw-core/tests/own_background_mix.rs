#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! A "Don't change" restore never mixes a color with pictures (DESIGN.md §5.2, §5.4): Windows clears
//! every display's picture to show a color, so a restore shows pictures on every display or on
//! none. A display without a saved picture of its own gets the first saved picture in display-key
//! order, and each intended picture is looked up once. Tested through `take_over`.
//!
//! The API under test is imported inside each test and helper, so that this file stands alone.
//! All data is synthetic: paths use the `C:\Users\you\...` placeholder, display keys are made up
//! (`d1 < d2 < d3`), and the `exists` predicate is an in-memory closure. Every screen shows YAW's
//! own picture, so the saved background stays as it is.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use yaw_core::appearance::{Color, Fit};
use yaw_core::state::{AppliedBackground, DisplayKey, OwnBackground, WindowsRotation};

fn key(name: &str) -> DisplayKey {
    DisplayKey(name.to_owned())
}

fn pic(name: &str) -> PathBuf {
    PathBuf::from(format!(r"C:\Users\you\Pictures\{name}.jpg"))
}

/// Pictures per display, by name: `("d1", Some("o1"))`, or `("d1", None)` for no picture.
type Entries<'a> = [(&'a str, Option<&'a str>)];

const SAVED_COLOR: Color = Color::rgb(0x11, 0x22, 0x33);
const SCREEN_COLOR: Color = Color::rgb(0x99, 0x88, 0x77);

/// YAW's picture A.
fn yaw_picture() -> AppliedBackground {
    AppliedBackground::Picture {
        path: pic("A"),
        fit: Fit::Fill,
        fill: Color::BLACK,
    }
}

fn pictures(entries: &[(&str, Option<&str>)]) -> BTreeMap<DisplayKey, Option<PathBuf>> {
    entries
        .iter()
        .map(|(name, picture)| (key(name), picture.map(pic)))
        .collect()
}

/// The saved background with the given pictures and rotation.
fn saved(entries: &[(&str, Option<&str>)], rotation: Option<WindowsRotation>) -> OwnBackground {
    OwnBackground {
        pictures: pictures(entries),
        fit: Fit::Center,
        color: SAVED_COLOR,
        rotation,
    }
}

/// `entries` with the shared values of `shared`.
fn with_shared(entries: &[(&str, Option<&str>)], shared: &OwnBackground) -> OwnBackground {
    OwnBackground {
        pictures: pictures(entries),
        ..shared.clone()
    }
}

/// Every listed display last showed YAW's picture A, and shows it now.
fn yaw_on(names: &[&str]) -> (BTreeMap<DisplayKey, AppliedBackground>, OwnBackground) {
    let last = names.iter().map(|name| (key(name), yaw_picture())).collect();
    let screen = OwnBackground {
        pictures: names.iter().map(|name| (key(name), Some(pic("A")))).collect(),
        fit: Fit::Stretch,
        color: SCREEN_COLOR,
        rotation: None,
    };
    (last, screen)
}

fn own_on(names: &[&str]) -> BTreeMap<DisplayKey, AppliedBackground> {
    names
        .iter()
        .map(|name| (key(name), AppliedBackground::Own))
        .collect()
}

fn missing(entries: &[(&str, &str)]) -> BTreeMap<DisplayKey, PathBuf> {
    entries
        .iter()
        .map(|(name, picture)| (key(name), pic(picture)))
        .collect()
}

fn slideshow() -> WindowsRotation {
    WindowsRotation::Slideshow {
        folder: PathBuf::from(r"C:\Users\you\Pictures\Rotation"),
        interval_ms: 600_000,
        shuffle: true,
    }
}

/// `take_over` where the pictures in `absent` are missing; returns every `exists` query too.
fn take_over_recording(
    changes: &BTreeMap<DisplayKey, AppliedBackground>,
    screen: &OwnBackground,
    last: &BTreeMap<DisplayKey, AppliedBackground>,
    saved: &OwnBackground,
    absent: &[&str],
) -> (yaw_core::own_background::Takeover, Vec<PathBuf>) {
    use yaw_core::own_background::take_over;

    let absent: BTreeSet<PathBuf> = absent.iter().map(|name| pic(name)).collect();
    let mut queried = Vec::new();
    let takeover = take_over(changes, screen, last, Some(saved), |path: &Path| {
        queried.push(path.to_path_buf());
        !absent.contains(path)
    });
    (takeover, queried)
}

#[test]
fn missing_picture_makes_every_entering_display_color() {
    use yaw_core::own_background::{Restore, Takeover};

    let s = saved(&[("d1", Some("o1")), ("d2", Some("o2"))], None);
    let (last, screen) = yaw_on(&["d1", "d2"]);

    let (takeover, _) = take_over_recording(&own_on(&["d1", "d2"]), &screen, &last, &s, &["o1"]);

    assert_eq!(
        takeover,
        Takeover {
            snapshot: Some(s.clone()),
            restore: Some(Restore {
                // o2 exists, but showing it would need a color next to it on d1.
                background: with_shared(&[("d1", None), ("d2", None)], &s),
                missing: missing(&[("d1", "o1"), ("d2", "o2")]),
            }),
        }
    );
}

#[test]
fn unknown_display_gets_the_first_saved_picture() {
    use yaw_core::own_background::{Restore, Takeover};

    // d3 shows YAW's A, so the saved background does not take it: it is unknown to the snapshot.
    let last = BTreeMap::from([(key("d1"), yaw_picture())]);
    let (_, screen) = yaw_on(&["d3"]);
    let changes = own_on(&["d3"]);

    let cases: [(&Entries, &str); 2] = [
        (&[("d1", Some("o1")), ("d2", Some("o2"))], "o1"),
        (&[("d1", None), ("d2", Some("o2"))], "o2"),
    ];
    for (saved_pictures, first) in cases {
        let s = saved(saved_pictures, None);

        let (takeover, queried) = take_over_recording(&changes, &screen, &last, &s, &[]);

        assert_eq!(
            takeover,
            Takeover {
                snapshot: Some(s.clone()),
                restore: Some(Restore {
                    background: with_shared(&[("d3", Some(first))], &s),
                    missing: BTreeMap::new(),
                }),
            },
            "saved pictures {saved_pictures:?}"
        );
        assert_eq!(queried, vec![pic(first)], "saved pictures {saved_pictures:?}");
    }
}

#[test]
fn display_saved_without_picture_gets_the_first_saved_picture() {
    use yaw_core::own_background::{Restore, Takeover};

    let s = saved(&[("d1", None), ("d2", Some("o2"))], None);
    let (last, screen) = yaw_on(&["d1", "d2"]);

    let (takeover, queried) = take_over_recording(&own_on(&["d1", "d2"]), &screen, &last, &s, &[]);

    assert_eq!(
        takeover,
        Takeover {
            snapshot: Some(s.clone()),
            restore: Some(Restore {
                background: with_shared(&[("d1", Some("o2")), ("d2", Some("o2"))], &s),
                missing: BTreeMap::new(),
            }),
        }
    );
    assert_eq!(queried, vec![pic("o2")]);
}

#[test]
fn rotation_color_plan_has_no_entries() {
    use yaw_core::own_background::{Restore, Takeover};

    let s = saved(&[("d1", Some("o1")), ("d2", Some("o2"))], Some(slideshow()));
    let (last, screen) = yaw_on(&["d1", "d2"]);

    let (takeover, _) = take_over_recording(&own_on(&["d1", "d2"]), &screen, &last, &s, &["o1"]);

    assert_eq!(
        takeover,
        Takeover {
            snapshot: Some(s.clone()),
            restore: Some(Restore {
                // Windows' slideshow restarts and shows its own pictures: no missing-picture entry.
                background: with_shared(&[("d1", None), ("d2", None)], &s),
                missing: BTreeMap::new(),
            }),
        }
    );
}

#[test]
fn each_intended_path_is_checked_once() {
    use yaw_core::own_background::{Restore, Takeover};

    let s = saved(
        &[("d1", Some("o1")), ("d2", Some("o1")), ("d3", Some("o1"))],
        None,
    );
    let (last, screen) = yaw_on(&["d1", "d2", "d3"]);

    let (takeover, queried) = take_over_recording(&own_on(&["d1", "d2", "d3"]), &screen, &last, &s, &[]);

    assert_eq!(queried.len(), 1, "queries: {queried:?}");
    assert_eq!(queried, vec![pic("o1")]);
    assert_eq!(
        takeover,
        Takeover {
            snapshot: Some(s.clone()),
            restore: Some(Restore {
                background: s.clone(),
                missing: BTreeMap::new(),
            }),
        }
    );
}
