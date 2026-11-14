#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! The user's own background (DESIGN.md §5.4): which displays YAW changes, when the snapshot of the
//! background on screen is taken, kept or extended, and what a "Don't change" period restores.
//!
//! The API under test is imported inside each test and helper, so that this file stands alone.
//! All data is synthetic: paths use the `C:\Users\you\...` placeholder, display keys are made up,
//! and the `exists` predicate is an in-memory closure. Nothing reads files or the desktop.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use yaw_core::appearance::{Color, Fit};
use yaw_core::state::{AppliedBackground, DisplayKey, OwnBackground, WindowsRotation};

// ---------------------------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------------------------

fn key(name: &str) -> DisplayKey {
    DisplayKey(name.to_owned())
}

/// A synthetic picture path; user pictures and YAW's pictures use distinct names.
fn pic(name: &str) -> PathBuf {
    PathBuf::from(format!(r"C:\Users\you\Pictures\{name}.jpg"))
}

/// The color of YAW's color backgrounds in these tests.
const YAW_COLOR: Color = Color::rgb(0x20, 0x40, 0x60);
/// Another color YAW never applied.
const OTHER_COLOR: Color = Color::rgb(0x61, 0x41, 0x21);
/// The shared color of the saved snapshot `S`.
const SAVED_COLOR: Color = Color::rgb(0x11, 0x22, 0x33);
/// The shared color on screen when the user (or Windows) set it.
const SCREEN_COLOR: Color = Color::rgb(0x99, 0x88, 0x77);

/// YAW's picture background with an explicit fit and empty-space color.
fn yaw_picture(name: &str) -> AppliedBackground {
    AppliedBackground::Picture {
        path: pic(name),
        fit: Fit::Fill,
        fill: Color::BLACK,
    }
}

fn yaw_color(value: Color) -> AppliedBackground {
    AppliedBackground::Color { value }
}

fn applied(entries: &[(&str, AppliedBackground)]) -> BTreeMap<DisplayKey, AppliedBackground> {
    entries
        .iter()
        .map(|(name, background)| (key(name), background.clone()))
        .collect()
}

/// The same background on every listed display.
fn applied_on(names: &[&str], background: &AppliedBackground) -> BTreeMap<DisplayKey, AppliedBackground> {
    names.iter().map(|name| (key(name), background.clone())).collect()
}

/// Pictures per display, by name: `("d1", Some("o1"))`, or `("d1", None)` for no picture.
type Entries<'a> = [(&'a str, Option<&'a str>)];

fn pictures(entries: &[(&str, Option<&str>)]) -> BTreeMap<DisplayKey, Option<PathBuf>> {
    entries
        .iter()
        .map(|(name, picture)| (key(name), picture.map(pic)))
        .collect()
}

fn background(
    entries: &[(&str, Option<&str>)],
    fit: Fit,
    color: Color,
    rotation: Option<WindowsRotation>,
) -> OwnBackground {
    OwnBackground {
        pictures: pictures(entries),
        fit,
        color,
        rotation,
    }
}

/// `background` with the pictures of `entries` and the shared values of `shared`.
fn with_shared(entries: &[(&str, Option<&str>)], shared: &OwnBackground) -> OwnBackground {
    background(entries, shared.fit, shared.color, shared.rotation.clone())
}

fn slideshow() -> WindowsRotation {
    WindowsRotation::Slideshow {
        folder: PathBuf::from(r"C:\Users\you\Pictures\Rotation"),
        interval_ms: 600_000,
        shuffle: true,
    }
}

fn rotations() -> [Option<WindowsRotation>; 3] {
    [None, Some(WindowsRotation::Spotlight), Some(slideshow())]
}

/// A screen showing the given pictures, with values YAW never applied.
fn screen(entries: &[(&str, Option<&str>)]) -> OwnBackground {
    background(entries, Fit::Stretch, SCREEN_COLOR, None)
}

/// The saved snapshot `S`: shared values that differ from every screen in these tests.
fn saved(entries: &[(&str, Option<&str>)], rotation: Option<WindowsRotation>) -> OwnBackground {
    background(entries, Fit::Center, SAVED_COLOR, rotation)
}

fn missing(entries: &[(&str, &str)]) -> BTreeMap<DisplayKey, PathBuf> {
    entries
        .iter()
        .map(|(name, picture)| (key(name), pic(picture)))
        .collect()
}

fn paths(names: &[&str]) -> BTreeSet<PathBuf> {
    names.iter().map(|name| pic(name)).collect()
}

/// `take_over` with an `exists` predicate that answers from `absent` and records every query.
fn take_over_recording(
    changes: &BTreeMap<DisplayKey, AppliedBackground>,
    screen: &OwnBackground,
    last_applied: &BTreeMap<DisplayKey, AppliedBackground>,
    saved: Option<&OwnBackground>,
    absent: &BTreeSet<PathBuf>,
) -> (yaw_core::own_background::Takeover, Vec<PathBuf>) {
    use yaw_core::own_background::take_over;

    let mut queried = Vec::new();
    let takeover = take_over(changes, screen, last_applied, saved, |path: &Path| {
        queried.push(path.to_path_buf());
        !absent.contains(path)
    });
    (takeover, queried)
}

/// `take_over` where every picture exists; returns the takeover and the number of `exists` calls.
fn take_over_counting(
    changes: &BTreeMap<DisplayKey, AppliedBackground>,
    screen: &OwnBackground,
    last_applied: &BTreeMap<DisplayKey, AppliedBackground>,
    saved: Option<&OwnBackground>,
) -> (yaw_core::own_background::Takeover, usize) {
    let (takeover, queried) = take_over_recording(changes, screen, last_applied, saved, &BTreeSet::new());
    (takeover, queried.len())
}

// ---------------------------------------------------------------------------------------------
// Changes: YAW changes a display only when the desired background differs from the last applied
// ---------------------------------------------------------------------------------------------

#[test]
fn changes_ignores_unchanged_picture_color_and_own() {
    use yaw_core::own_background::changes;

    let last = applied(&[
        ("d1", yaw_picture("A")),
        ("d2", yaw_color(YAW_COLOR)),
        ("d3", AppliedBackground::Own),
    ]);
    let desired = last.clone();

    assert_eq!(changes(&desired, &last), BTreeMap::new());
}

#[test]
fn changes_returns_only_different_or_new_desired_entries() {
    use yaw_core::own_background::changes;

    let picture = |name: &str, fit: Fit, fill: Color| AppliedBackground::Picture {
        path: pic(name),
        fit,
        fill,
    };
    // (display, last applied, desired, returned?)
    let cases: Vec<(&str, Option<AppliedBackground>, Option<AppliedBackground>, bool)> = vec![
        (
            "same-picture",
            Some(yaw_picture("A")),
            Some(yaw_picture("A")),
            false,
        ),
        (
            "same-color",
            Some(yaw_color(YAW_COLOR)),
            Some(yaw_color(YAW_COLOR)),
            false,
        ),
        (
            "same-own",
            Some(AppliedBackground::Own),
            Some(AppliedBackground::Own),
            false,
        ),
        (
            "fit-changed",
            Some(picture("A", Fit::Fill, Color::BLACK)),
            Some(picture("A", Fit::Fit, Color::BLACK)),
            true,
        ),
        (
            "fill-changed",
            Some(picture("A", Fit::Fill, Color::BLACK)),
            Some(picture("A", Fit::Fill, Color::WHITE)),
            true,
        ),
        (
            "path-changed",
            Some(yaw_picture("A")),
            Some(yaw_picture("B")),
            true,
        ),
        (
            "color-changed",
            Some(yaw_color(YAW_COLOR)),
            Some(yaw_color(OTHER_COLOR)),
            true,
        ),
        (
            "picture-to-own",
            Some(yaw_picture("A")),
            Some(AppliedBackground::Own),
            true,
        ),
        (
            "own-to-color",
            Some(AppliedBackground::Own),
            Some(yaw_color(YAW_COLOR)),
            true,
        ),
        (
            "color-to-picture",
            Some(yaw_color(YAW_COLOR)),
            Some(yaw_picture("A")),
            true,
        ),
        ("new-display", None, Some(yaw_picture("B")), true),
        ("removed-display", Some(yaw_picture("A")), None, false),
    ];

    let mut last = BTreeMap::new();
    let mut desired = BTreeMap::new();
    let mut expected = BTreeMap::new();
    for (name, before, after, returned) in cases {
        if let Some(before) = before {
            last.insert(key(name), before);
        }
        if let Some(after) = after {
            desired.insert(key(name), after.clone());
            if returned {
                expected.insert(key(name), after);
            }
        }
    }

    assert_eq!(changes(&desired, &last), expected);
}

// ---------------------------------------------------------------------------------------------
// Takeover without changes, and "Don't change" with no snapshot
// ---------------------------------------------------------------------------------------------

#[test]
fn empty_changes_preserve_snapshot_without_restore_or_checks() {
    use yaw_core::own_background::Takeover;

    let last = applied_on(&["d1", "d2"], &yaw_picture("A"));
    let user_screen = background(
        &[("d1", Some("U")), ("d2", None)],
        Fit::Tile,
        OTHER_COLOR,
        Some(slideshow()),
    );
    let saved_snapshot = saved(&[("d1", Some("o1")), ("d2", Some("o2"))], None);

    for saved in [None, Some(&saved_snapshot)] {
        let (takeover, calls) = take_over_counting(&BTreeMap::new(), &user_screen, &last, saved);
        assert_eq!(
            takeover,
            Takeover {
                snapshot: saved.cloned(),
                restore: None,
            }
        );
        assert_eq!(calls, 0);
    }
}

#[test]
fn own_without_snapshot_leaves_desktop_alone() {
    use yaw_core::own_background::Takeover;

    let changes = applied_on(&["d1", "d2"], &AppliedBackground::Own);
    let user_screen = background(
        &[("d1", Some("o1")), ("d2", Some("o2"))],
        Fit::Tile,
        OTHER_COLOR,
        None,
    );

    let (takeover, calls) = take_over_counting(&changes, &user_screen, &BTreeMap::new(), None);

    assert_eq!(
        takeover,
        Takeover {
            snapshot: None,
            restore: None,
        }
    );
    assert_eq!(calls, 0);
}

// ---------------------------------------------------------------------------------------------
// Snapshot: taken once, kept while YAW's backgrounds show, extended by new displays
// ---------------------------------------------------------------------------------------------

#[test]
fn first_takeover_saves_full_screen_before_picture_change() {
    use yaw_core::own_background::Takeover;

    let changes = applied(&[("d1", yaw_picture("A")), ("d2", yaw_picture("B"))]);
    let original = background(
        &[("d1", Some("o1")), ("d2", Some("o2"))],
        Fit::Tile,
        OTHER_COLOR,
        Some(slideshow()),
    );

    let (takeover, calls) = take_over_counting(&changes, &original, &BTreeMap::new(), None);

    assert_eq!(
        takeover,
        Takeover {
            snapshot: Some(original),
            restore: None,
        }
    );
    assert_eq!(calls, 0);
}

#[test]
fn yaw_picture_keeps_snapshot_despite_fit_and_fill_changes() {
    use yaw_core::own_background::Takeover;

    let s = saved(
        &[("d1", Some("o1")), ("d2", Some("o2"))],
        Some(WindowsRotation::Spotlight),
    );
    // YAW applied A with Fill and black; the screen reports A with another fit and color.
    let last = applied_on(&["d1", "d2"], &yaw_picture("A"));
    let on_screen = background(
        &[("d1", Some("A")), ("d2", Some("A"))],
        Fit::Stretch,
        SCREEN_COLOR,
        None,
    );
    let changes = applied_on(&["d1", "d2"], &yaw_picture("B"));

    let (takeover, calls) = take_over_counting(&changes, &on_screen, &last, Some(&s));

    assert_eq!(
        takeover,
        Takeover {
            snapshot: Some(s),
            restore: None,
        }
    );
    assert_eq!(calls, 0);
}

#[test]
fn yaw_color_keeps_snapshot() {
    use yaw_core::own_background::Takeover;

    let s = saved(&[("d1", Some("o1")), ("d2", Some("o2"))], Some(slideshow()));
    let last = applied_on(&["d1", "d2"], &yaw_color(YAW_COLOR));
    let on_screen = background(&[("d1", None), ("d2", None)], Fit::Tile, YAW_COLOR, None);
    let changes = applied_on(&["d1", "d2"], &yaw_picture("B"));

    let (takeover, calls) = take_over_counting(&changes, &on_screen, &last, Some(&s));

    assert_eq!(
        takeover,
        Takeover {
            snapshot: Some(s),
            restore: None,
        }
    );
    assert_eq!(calls, 0);
}

#[test]
fn new_display_is_saved_before_first_overwrite() {
    use yaw_core::own_background::{Takeover, changes};

    let s = saved(&[("d1", Some("o1"))], Some(slideshow()));
    let last = applied(&[("d1", yaw_picture("A"))]);
    // d2 was connected since YAW last applied: it shows its own picture.
    let on_screen = screen(&[("d1", Some("A")), ("d2", Some("o2"))]);
    let desired = applied_on(&["d1", "d2"], &yaw_picture("A"));
    let changed = changes(&desired, &last);
    assert_eq!(changed, applied(&[("d2", yaw_picture("A"))]));

    let (takeover, calls) = take_over_counting(&changed, &on_screen, &last, Some(&s));

    assert_eq!(
        takeover,
        Takeover {
            snapshot: Some(with_shared(&[("d1", Some("o1")), ("d2", Some("o2"))], &s)),
            restore: None,
        }
    );
    assert_eq!(calls, 0);
}

#[test]
fn new_display_with_yaw_picture_stays_absent_from_snapshot() {
    use yaw_core::own_background::Takeover;

    // A new display already shows the picture YAW applied elsewhere: it is not the user's.
    let s = saved(&[("d1", Some("o1"))], Some(slideshow()));
    let last = applied(&[("d1", yaw_picture("A"))]);
    let on_screen = screen(&[("d1", Some("A")), ("d2", Some("A"))]);
    let changes = applied_on(&["d1", "d2"], &yaw_picture("B"));

    let (takeover, _) = take_over_counting(&changes, &on_screen, &last, Some(&s));
    assert_eq!(
        takeover,
        Takeover {
            snapshot: Some(s.clone()),
            restore: None,
        }
    );

    // Later the user changes d1; d2 still shows YAW's B and stays absent.
    let last = applied_on(&["d1", "d2"], &yaw_picture("B"));
    let on_screen = screen(&[("d1", Some("U")), ("d2", Some("B"))]);
    let changes = applied_on(&["d1", "d2"], &yaw_picture("C"));

    let (takeover, _) = take_over_counting(&changes, &on_screen, &last, Some(&s));
    assert_eq!(
        takeover,
        Takeover {
            snapshot: Some(with_shared(&[("d1", Some("U"))], &on_screen)),
            restore: None,
        }
    );
}

#[test]
fn new_display_with_yaw_color_stays_absent_from_snapshot() {
    use yaw_core::own_background::Takeover;

    let s = saved(&[("d1", Some("o1"))], Some(slideshow()));
    let last = applied(&[("d1", yaw_color(YAW_COLOR))]);
    let on_screen = background(&[("d1", None), ("d2", None)], Fit::Stretch, YAW_COLOR, None);
    let changes = applied_on(&["d1", "d2"], &yaw_picture("B"));

    let (takeover, calls) = take_over_counting(&changes, &on_screen, &last, Some(&s));

    assert_eq!(
        takeover,
        Takeover {
            snapshot: Some(s),
            restore: None,
        }
    );
    assert_eq!(calls, 0);
}

#[test]
fn matching_another_displays_yaw_picture_keeps_saved_entry() {
    use yaw_core::own_background::Takeover;

    // Deliberately conservative: a picture YAW last applied on any display is YAW's, so the
    // swapped pictures on d1/d2, and A on d3 (left in "Don't change"), are not taken as the user's.
    let s = saved(
        &[("d1", Some("o1")), ("d2", Some("o2")), ("d3", Some("o3"))],
        Some(WindowsRotation::Spotlight),
    );
    let last = applied(&[
        ("d1", yaw_picture("A")),
        ("d2", yaw_picture("B")),
        ("d3", AppliedBackground::Own),
    ]);
    let on_screen = screen(&[("d1", Some("B")), ("d2", Some("A")), ("d3", Some("A"))]);
    let changes = applied_on(&["d1", "d2", "d3"], &yaw_picture("C"));

    let (takeover, calls) = take_over_counting(&changes, &on_screen, &last, Some(&s));

    assert_eq!(
        takeover,
        Takeover {
            snapshot: Some(s),
            restore: None,
        }
    );
    assert_eq!(calls, 0);
}

// ---------------------------------------------------------------------------------------------
// Snapshot: the user's changes become the next snapshot
// ---------------------------------------------------------------------------------------------

#[test]
fn restored_own_values_survive_until_next_change() {
    use yaw_core::own_background::Takeover;

    let s = saved(
        &[("d1", Some("o1")), ("d2", Some("o2")), ("d9", Some("z"))],
        Some(slideshow()),
    );
    let last = applied_on(&["d1", "d2"], &AppliedBackground::Own);
    let on_screen = background(
        &[("d1", Some("U")), ("d2", Some("M"))],
        Fit::Tile,
        SCREEN_COLOR,
        None,
    );
    let changes = applied_on(&["d1", "d2"], &yaw_picture("A"));

    let (takeover, calls) = take_over_counting(&changes, &on_screen, &last, Some(&s));

    assert_eq!(
        takeover,
        Takeover {
            snapshot: Some(with_shared(
                &[("d1", Some("U")), ("d2", Some("M")), ("d9", Some("z"))],
                &on_screen,
            )),
            restore: None,
        }
    );
    assert_eq!(calls, 0);
}

#[test]
fn partial_manual_change_keeps_other_saved_and_disconnected_pictures() {
    use yaw_core::own_background::Takeover;

    let s = saved(
        &[("d1", Some("o1")), ("d2", Some("o2")), ("d9", Some("z"))],
        Some(WindowsRotation::Spotlight),
    );
    let last = applied_on(&["d1", "d2"], &yaw_picture("A"));
    let on_screen = background(
        &[("d1", Some("U")), ("d2", Some("A"))],
        Fit::Tile,
        SCREEN_COLOR,
        None,
    );
    let changes = applied_on(&["d1", "d2"], &yaw_picture("B"));

    let (takeover, calls) = take_over_counting(&changes, &on_screen, &last, Some(&s));

    assert_eq!(
        takeover,
        Takeover {
            snapshot: Some(with_shared(
                &[("d1", Some("U")), ("d2", Some("o2")), ("d9", Some("z"))],
                &on_screen,
            )),
            restore: None,
        }
    );
    assert_eq!(calls, 0);
}

#[test]
fn user_rotation_is_captured_even_when_picture_matches_yaw() {
    use yaw_core::own_background::Takeover;

    let s = saved(&[("d1", Some("o1")), ("d2", Some("o2"))], None);
    let last = applied_on(&["d1", "d2"], &yaw_picture("A"));
    let changes = applied_on(&["d1", "d2"], &yaw_picture("B"));

    for rotation in [Some(slideshow()), Some(WindowsRotation::Spotlight)] {
        // The user turned on Windows' rotation, which happens to show YAW's picture A right now.
        let on_screen = background(
            &[("d1", Some("A")), ("d2", Some("A"))],
            Fit::Tile,
            SCREEN_COLOR,
            rotation,
        );

        let (takeover, calls) = take_over_counting(&changes, &on_screen, &last, Some(&s));

        assert_eq!(
            takeover,
            Takeover {
                snapshot: Some(on_screen),
                restore: None,
            }
        );
        assert_eq!(calls, 0);
    }
}

#[test]
fn changed_solid_color_or_picture_after_yaw_color_is_captured() {
    use yaw_core::own_background::Takeover;

    let s = saved(
        &[("d1", Some("o1")), ("d2", Some("o2"))],
        Some(WindowsRotation::Spotlight),
    );
    let last = applied_on(&["d1", "d2"], &yaw_color(YAW_COLOR));
    let changes = applied_on(&["d1", "d2"], &yaw_picture("B"));

    let screens = [
        // Another solid color.
        background(&[("d1", None), ("d2", None)], Fit::Tile, OTHER_COLOR, None),
        // A picture, while the shared color is still YAW's.
        background(
            &[("d1", Some("U")), ("d2", Some("U"))],
            Fit::Tile,
            YAW_COLOR,
            None,
        ),
    ];
    for on_screen in screens {
        let (takeover, calls) = take_over_counting(&changes, &on_screen, &last, Some(&s));

        assert_eq!(
            takeover,
            Takeover {
                snapshot: Some(on_screen),
                restore: None,
            }
        );
        assert_eq!(calls, 0);
    }
}

// ---------------------------------------------------------------------------------------------
// Restore on "Don't change"
// ---------------------------------------------------------------------------------------------

#[test]
fn restore_applies_saved_pictures_fit_color_and_rotation() {
    use yaw_core::own_background::{Restore, Takeover};

    let last = applied_on(&["d1", "d2"], &yaw_picture("A"));
    let on_screen = screen(&[("d1", Some("A")), ("d2", Some("A"))]);
    let changes = applied_on(&["d1", "d2"], &AppliedBackground::Own);

    for rotation in rotations() {
        let s = saved(&[("d1", Some("o1")), ("d2", Some("o2"))], rotation);

        let (takeover, calls) = take_over_counting(&changes, &on_screen, &last, Some(&s));

        if s.rotation == Some(WindowsRotation::Spotlight) {
            // Spotlight can't be restarted: the saved color shows on every restored display, with
            // no picture and no rotation. The snapshot still records Spotlight.
            assert_eq!(
                takeover,
                Takeover {
                    snapshot: Some(s.clone()),
                    restore: Some(Restore {
                        background: background(&[("d1", None), ("d2", None)], Fit::Center, SAVED_COLOR, None),
                        missing: BTreeMap::new(),
                    }),
                }
            );
            assert_eq!(calls, 0);
        } else {
            assert_eq!(
                takeover,
                Takeover {
                    snapshot: Some(s.clone()),
                    restore: Some(Restore {
                        background: s,
                        missing: BTreeMap::new(),
                    }),
                }
            );
            assert_eq!(calls, 2);
        }
    }
}

#[test]
fn restore_contains_only_own_change_displays() {
    use yaw_core::own_background::{Restore, Takeover};

    let s = saved(&[("d1", Some("o1")), ("d2", Some("o2"))], None);
    let last = applied_on(&["d1", "d2"], &yaw_picture("A"));
    let on_screen = screen(&[("d1", Some("A")), ("d2", Some("A"))]);
    let changes = applied(&[("d1", AppliedBackground::Own), ("d2", yaw_picture("B"))]);

    let (takeover, queried) = take_over_recording(&changes, &on_screen, &last, Some(&s), &BTreeSet::new());

    assert_eq!(
        takeover,
        Takeover {
            snapshot: Some(s.clone()),
            restore: Some(Restore {
                background: with_shared(&[("d1", Some("o1"))], &s),
                missing: BTreeMap::new(),
            }),
        }
    );
    assert_eq!(queried, vec![pic("o1")]);
}

#[test]
fn missing_saved_picture_uses_color_and_reports_display() {
    use yaw_core::own_background::{Restore, Takeover};

    let s = saved(&[("d1", Some("o1")), ("d2", Some("o2"))], None);
    let last = applied_on(&["d1", "d2"], &yaw_picture("A"));
    let on_screen = screen(&[("d1", Some("A")), ("d2", Some("A"))]);
    let changes = applied_on(&["d1", "d2"], &AppliedBackground::Own);

    let (takeover, queried) = take_over_recording(&changes, &on_screen, &last, Some(&s), &paths(&["o1"]));

    assert_eq!(
        takeover,
        Takeover {
            // The snapshot keeps the saved path: the file may come back.
            snapshot: Some(s.clone()),
            // A color can't show next to a picture: no display shows one, and each display's
            // saved picture waits for the missing file (DESIGN.md §5.4).
            restore: Some(Restore {
                background: with_shared(&[("d1", None), ("d2", None)], &s),
                missing: missing(&[("d1", "o1"), ("d2", "o2")]),
            }),
        }
    );
    assert_eq!(queried.into_iter().collect::<BTreeSet<_>>(), paths(&["o1", "o2"]));
}

#[test]
fn missing_rotation_picture_is_dropped_without_problem() {
    use yaw_core::own_background::{Restore, Takeover};

    let last = applied_on(&["d1", "d2"], &yaw_picture("A"));
    let on_screen = screen(&[("d1", Some("A")), ("d2", Some("A"))]);
    let changes = applied_on(&["d1", "d2"], &AppliedBackground::Own);

    for rotation in [Some(WindowsRotation::Spotlight), Some(slideshow())] {
        let s = saved(&[("d1", Some("o1")), ("d2", Some("o2"))], rotation);

        let (takeover, queried) = take_over_recording(&changes, &on_screen, &last, Some(&s), &paths(&["o1"]));

        if s.rotation == Some(WindowsRotation::Spotlight) {
            // Under Spotlight no picture is restored, so no file is looked up and none is missing.
            assert_eq!(
                takeover,
                Takeover {
                    snapshot: Some(s.clone()),
                    restore: Some(Restore {
                        background: background(&[("d1", None), ("d2", None)], Fit::Center, SAVED_COLOR, None),
                        missing: BTreeMap::new(),
                    }),
                }
            );
            assert_eq!(queried, Vec::<PathBuf>::new());
        } else {
            assert_eq!(
                takeover,
                Takeover {
                    snapshot: Some(s.clone()),
                    restore: Some(Restore {
                        background: with_shared(&[("d1", None), ("d2", None)], &s),
                        missing: BTreeMap::new(),
                    }),
                }
            );
            assert_eq!(queried.into_iter().collect::<BTreeSet<_>>(), paths(&["o1", "o2"]));
        }
    }
}

#[test]
fn unknown_display_uses_common_saved_picture_or_color() {
    use yaw_core::own_background::{Restore, Takeover};

    // d3 shows YAW's A, so the snapshot does not take it; it is unknown to the snapshot.
    let last = applied(&[("d1", yaw_picture("A"))]);
    let on_screen = screen(&[("d3", Some("A"))]);
    let changes = applied(&[("d3", AppliedBackground::Own)]);

    let cases: [(&Entries, Option<&str>); 4] = [
        (&[("d1", Some("o1")), ("d2", Some("o1"))], Some("o1")),
        // They differ: the first saved picture in display-key order.
        (&[("d1", Some("o1")), ("d2", Some("o2"))], Some("o1")),
        (&[("d1", None), ("d2", None)], None),
        (&[], None),
    ];
    for (saved_pictures, restored) in cases {
        let s = saved(saved_pictures, None);

        let (takeover, queried) =
            take_over_recording(&changes, &on_screen, &last, Some(&s), &BTreeSet::new());

        assert_eq!(
            takeover,
            Takeover {
                snapshot: Some(s.clone()),
                restore: Some(Restore {
                    background: with_shared(&[("d3", restored)], &s),
                    missing: BTreeMap::new(),
                }),
            },
            "saved pictures {saved_pictures:?}"
        );
        let expected_queries: Vec<PathBuf> = restored.into_iter().map(pic).collect();
        assert_eq!(queried, expected_queries, "saved pictures {saved_pictures:?}");
    }
}

#[test]
fn spotlight_restore_gives_unknown_display_no_picture() {
    use yaw_core::own_background::{Restore, Takeover};

    // d3 shows YAW's A, so the snapshot does not take it; the saved pictures share o1.
    let last = applied(&[("d1", yaw_picture("A"))]);
    let on_screen = screen(&[("d3", Some("A"))]);
    let changes = applied(&[("d3", AppliedBackground::Own)]);
    let s = saved(
        &[("d1", Some("o1")), ("d2", Some("o1"))],
        Some(WindowsRotation::Spotlight),
    );

    let (takeover, queried) = take_over_recording(&changes, &on_screen, &last, Some(&s), &BTreeSet::new());

    assert_eq!(
        takeover,
        Takeover {
            snapshot: Some(s.clone()),
            restore: Some(Restore {
                background: background(&[("d3", None)], Fit::Center, SAVED_COLOR, None),
                missing: BTreeMap::new(),
            }),
        }
    );
    assert_eq!(queried, Vec::<PathBuf>::new());
}

#[test]
fn missing_common_picture_is_reported_for_unknown_display() {
    use yaw_core::own_background::{Restore, Takeover};

    let last = applied(&[("d1", yaw_picture("A"))]);
    let on_screen = screen(&[("d3", Some("A"))]);
    let changes = applied(&[("d3", AppliedBackground::Own)]);
    let s = saved(&[("d1", Some("o1")), ("d2", Some("o1"))], None);

    let (takeover, _) = take_over_recording(&changes, &on_screen, &last, Some(&s), &paths(&["o1"]));

    assert_eq!(
        takeover,
        Takeover {
            snapshot: Some(s.clone()),
            restore: Some(Restore {
                background: with_shared(&[("d3", None)], &s),
                missing: missing(&[("d3", "o1")]),
            }),
        }
    );
}

#[test]
fn saved_empty_display_uses_first_saved_picture() {
    use yaw_core::own_background::{Restore, Takeover};

    let s = saved(&[("d1", None), ("d2", Some("o2"))], None);
    let last = applied_on(&["d1", "d2"], &yaw_picture("A"));
    let on_screen = screen(&[("d1", Some("A")), ("d2", Some("A"))]);
    let changes = applied(&[("d1", AppliedBackground::Own)]);

    let (takeover, calls) = take_over_counting(&changes, &on_screen, &last, Some(&s));

    assert_eq!(
        takeover,
        Takeover {
            snapshot: Some(s.clone()),
            // d1 was saved without a picture next to d2's: it gets the first saved picture.
            restore: Some(Restore {
                background: with_shared(&[("d1", Some("o2"))], &s),
                missing: BTreeMap::new(),
            }),
        }
    );
    assert_eq!(calls, 1);
}

#[test]
fn manual_change_before_own_becomes_restored_snapshot() {
    use yaw_core::own_background::{Restore, Takeover};

    let s = saved(&[("d1", Some("o1"))], Some(WindowsRotation::Spotlight));
    let last = applied(&[("d1", yaw_picture("A"))]);
    let on_screen = background(&[("d1", Some("U"))], Fit::Tile, SCREEN_COLOR, None);
    let changes = applied(&[("d1", AppliedBackground::Own)]);

    let (takeover, _) = take_over_counting(&changes, &on_screen, &last, Some(&s));

    assert_eq!(
        takeover,
        Takeover {
            snapshot: Some(on_screen.clone()),
            restore: Some(Restore {
                background: on_screen,
                missing: BTreeMap::new(),
            }),
        }
    );
}

#[test]
fn new_display_original_returns_during_own_period() {
    use yaw_core::own_background::{Restore, Takeover, changes};

    // First takeover: d2 is new and shows its own picture o2.
    let s = saved(&[("d1", Some("o1"))], Some(slideshow()));
    let last = applied(&[("d1", yaw_picture("A"))]);
    let on_screen = screen(&[("d1", Some("A")), ("d2", Some("o2"))]);
    let desired = applied_on(&["d1", "d2"], &yaw_picture("A"));
    let first = changes(&desired, &last);
    let (takeover, _) = take_over_counting(&first, &on_screen, &last, Some(&s));
    let extended = with_shared(&[("d1", Some("o1")), ("d2", Some("o2"))], &s);
    assert_eq!(takeover.snapshot, Some(extended.clone()));

    // A is applied to both displays and recorded; then "Don't change" starts on both.
    let last = applied_on(&["d1", "d2"], &yaw_picture("A"));
    let on_screen = background(
        &[("d1", Some("A")), ("d2", Some("A"))],
        Fit::Fill,
        Color::BLACK,
        None,
    );
    let desired = applied_on(&["d1", "d2"], &AppliedBackground::Own);
    let second = changes(&desired, &last);
    assert_eq!(second, desired);

    let (takeover, _) = take_over_counting(&second, &on_screen, &last, Some(&extended));

    assert_eq!(
        takeover,
        Takeover {
            snapshot: Some(extended.clone()),
            restore: Some(Restore {
                background: extended,
                missing: BTreeMap::new(),
            }),
        }
    );
}

// ---------------------------------------------------------------------------------------------
// A whole day
// ---------------------------------------------------------------------------------------------

/// A pure model of the desktop and the state YAW keeps: what is on screen, what YAW last applied
/// and the saved snapshot. It models the rules, not the engine's order of calls.
struct Desk {
    screen: OwnBackground,
    last: BTreeMap<DisplayKey, AppliedBackground>,
    saved: Option<OwnBackground>,
}

impl Desk {
    /// YAW wants `desired`: when anything changes, take over, apply the restore and the
    /// Picture/Color entries, and record every change. Returns the takeover, if there was one.
    fn want(
        &mut self,
        desired: &BTreeMap<DisplayKey, AppliedBackground>,
    ) -> Option<yaw_core::own_background::Takeover> {
        use yaw_core::own_background::{changes, take_over};

        let changed: BTreeMap<DisplayKey, AppliedBackground> = changes(desired, &self.last);
        if changed.is_empty() {
            return None;
        }
        let takeover = take_over(
            &changed,
            &self.screen,
            &self.last,
            self.saved.as_ref(),
            |_: &Path| true,
        );
        self.saved.clone_from(&takeover.snapshot);
        if let Some(restore) = &takeover.restore {
            for (display, picture) in &restore.background.pictures {
                self.screen.pictures.insert(display.clone(), picture.clone());
            }
            self.screen.fit = restore.background.fit;
            self.screen.color = restore.background.color;
            self.screen.rotation.clone_from(&restore.background.rotation);
        }
        for (display, background) in changed {
            match background.clone() {
                AppliedBackground::Picture { path, fit, fill } => {
                    self.screen.pictures.insert(display.clone(), Some(path));
                    self.screen.fit = fit;
                    self.screen.color = fill;
                    self.screen.rotation = None;
                }
                AppliedBackground::Color { value } => {
                    self.screen.pictures.insert(display.clone(), None);
                    self.screen.color = value;
                    self.screen.rotation = None;
                }
                AppliedBackground::Own => {}
            }
            self.last.insert(display, background);
        }
        Some(takeover)
    }
}

#[test]
fn manual_changes_stand_and_become_next_snapshot_through_day() {
    use yaw_core::own_background::{Restore, Takeover};

    let displays = ["d1", "d2"];
    let picture = |name: &str, fit: Fit, fill: Color| AppliedBackground::Picture {
        path: pic(name),
        fit,
        fill,
    };
    let a = picture("A", Fit::Fill, Color::BLACK);
    let b = picture("B", Fit::Fit, Color::WHITE);
    let c = picture("C", Fit::Span, YAW_COLOR);

    let original = background(
        &[("d1", Some("o1")), ("d2", Some("o2"))],
        Fit::Tile,
        OTHER_COLOR,
        Some(slideshow()),
    );
    let mut desk = Desk {
        screen: original.clone(),
        last: BTreeMap::new(),
        saved: None,
    };

    // 07:00 YAW shows A: the original background is saved first.
    let takeover = desk.want(&applied_on(&displays, &a));
    assert_eq!(
        takeover,
        Some(Takeover {
            snapshot: Some(original.clone()),
            restore: None,
        })
    );
    assert_eq!(desk.saved, Some(original.clone()));
    assert_eq!(desk.last, applied_on(&displays, &a));
    assert_eq!(
        desk.screen,
        background(
            &[("d1", Some("A")), ("d2", Some("A"))],
            Fit::Fill,
            Color::BLACK,
            None
        )
    );

    // 07:05 YAW shows B: A is YAW's, so the snapshot stays.
    let takeover = desk.want(&applied_on(&displays, &b));
    assert_eq!(
        takeover,
        Some(Takeover {
            snapshot: Some(original.clone()),
            restore: None,
        })
    );
    assert_eq!(desk.saved, Some(original.clone()));
    assert_eq!(desk.last, applied_on(&displays, &b));
    assert_eq!(
        desk.screen,
        background(
            &[("d1", Some("B")), ("d2", Some("B"))],
            Fit::Fit,
            Color::WHITE,
            None
        )
    );

    // 10:00 the user sets M. YAW still wants B: nothing changes, M stands.
    let user_m = background(
        &[("d1", Some("M")), ("d2", Some("M"))],
        Fit::Center,
        SCREEN_COLOR,
        None,
    );
    desk.screen = user_m.clone();
    assert_eq!(desk.want(&applied_on(&displays, &b)), None);
    assert_eq!(desk.screen, user_m);
    assert_eq!(desk.saved, Some(original.clone()));
    assert_eq!(desk.last, applied_on(&displays, &b));

    // 10:05 YAW shows C: M becomes the snapshot.
    let takeover = desk.want(&applied_on(&displays, &c));
    assert_eq!(
        takeover,
        Some(Takeover {
            snapshot: Some(user_m.clone()),
            restore: None,
        })
    );
    assert_eq!(desk.saved, Some(user_m.clone()));
    assert_eq!(desk.last, applied_on(&displays, &c));
    assert_eq!(
        desk.screen,
        background(
            &[("d1", Some("C")), ("d2", Some("C"))],
            Fit::Span,
            YAW_COLOR,
            None
        )
    );

    // 19:00 "Don't change": M comes back, with its fit and color.
    let own = applied_on(&displays, &AppliedBackground::Own);
    let takeover = desk.want(&own);
    assert_eq!(
        takeover,
        Some(Takeover {
            snapshot: Some(user_m.clone()),
            restore: Some(Restore {
                background: user_m.clone(),
                missing: BTreeMap::new(),
            }),
        })
    );
    assert_eq!(desk.saved, Some(user_m.clone()));
    assert_eq!(desk.last, own);
    assert_eq!(desk.screen, user_m);

    // 21:00 the user sets N. "Don't change" goes on: nothing changes, N stands.
    let user_n = background(
        &[("d1", Some("N")), ("d2", Some("N"))],
        Fit::Stretch,
        OTHER_COLOR,
        None,
    );
    desk.screen = user_n.clone();
    assert_eq!(desk.want(&own), None);
    assert_eq!(desk.screen, user_n);
    assert_eq!(desk.saved, Some(user_m));
    assert_eq!(desk.last, own);

    // Next day 07:00 YAW shows A: N becomes the snapshot.
    let takeover = desk.want(&applied_on(&displays, &a));
    assert_eq!(
        takeover,
        Some(Takeover {
            snapshot: Some(user_n.clone()),
            restore: None,
        })
    );
    assert_eq!(desk.saved, Some(user_n));
    assert_eq!(desk.last, applied_on(&displays, &a));
    assert_eq!(
        desk.screen,
        background(
            &[("d1", Some("A")), ("d2", Some("A"))],
            Fit::Fill,
            Color::BLACK,
            None
        )
    );
}
