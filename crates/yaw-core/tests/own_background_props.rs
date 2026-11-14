#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Properties of the user's own background (DESIGN.md §5.4): `changes` is exactly the difference
//! between the desired and the last-applied backgrounds, and the snapshot keeps every saved display,
//! takes every display that does not show YAW's background, and never takes YAW's own background.
//!
//! Generated maps use a few display keys, pictures, colors and folders, so that displays overlap and
//! pictures collide between the screen, the last-applied backgrounds and the saved snapshot. "Shows
//! YAW's background" is computed here from its definition, independently of the module. The API
//! under test is imported inside each test and helper. Failure persistence is off, so nothing is
//! written next to the sources; a failure message carries the minimal failing input.
//!
//! The two capture properties exclude an in-period group join (`Case::is_group_join`), where the
//! group rules decide; a fixed witness in each checks that rule through `take_over`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use proptest::strategy::{BoxedStrategy, Strategy};
use yaw_core::appearance::{Color, Fit};
use yaw_core::state::{AppliedBackground, DisplayKey, OwnBackground, WindowsRotation};

// ---------------------------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------------------------

/// The default number of cases; no failure files.
fn runner() -> proptest::test_runner::TestRunner {
    use proptest::test_runner::{Config, TestRunner};
    TestRunner::new(Config {
        failure_persistence: None,
        ..Config::default()
    })
}

fn run<S: Strategy>(
    strategy: &S,
    test: impl Fn(S::Value) -> Result<(), proptest::test_runner::TestCaseError>,
) {
    if let Err(error) = runner().run(strategy, test) {
        panic!("{error}");
    }
}

type Backgrounds = BTreeMap<DisplayKey, AppliedBackground>;

/// One call of `take_over`: changes, screen, last applied, saved snapshot.
#[derive(Debug, Clone)]
struct Case {
    changes: Backgrounds,
    screen: OwnBackground,
    last: Backgrounds,
    saved: Option<OwnBackground>,
}

impl Case {
    /// Rule T2: YAW puts a background of its own on screen, or restores an existing snapshot.
    fn takes_snapshot(&self) -> bool {
        !self.changes.is_empty()
            && (self.saved.is_some()
                || self
                    .changes
                    .values()
                    .any(|change| *change != AppliedBackground::Own))
    }

    fn take_over(&self) -> yaw_core::own_background::Takeover {
        use yaw_core::own_background::take_over;
        take_over(
            &self.changes,
            &self.screen,
            &self.last,
            self.saved.as_ref(),
            |_: &Path| true,
        )
    }

    /// Whether a screen display with `picture` shows a background YAW last applied (rule Y).
    fn shows_yaws(&self, picture: Option<&PathBuf>) -> bool {
        self.screen.rotation.is_none()
            && self.last.values().any(|applied| match (picture, applied) {
                (Some(shown), AppliedBackground::Picture { path, .. }) => path == shown,
                (None, AppliedBackground::Color { value }) => *value == self.screen.color,
                _ => false,
            })
    }

    fn saved_picture(&self, display: &DisplayKey) -> Option<&Option<PathBuf>> {
        self.saved.as_ref().and_then(|saved| saved.pictures.get(display))
    }

    /// An in-period group join, judged from the inputs only: a saved snapshot, a display entering
    /// "Don't change", and a display on screen that was restored earlier (last applied Own) and is
    /// not changing. There the group rules decide the snapshot (DESIGN.md §5.4: a user change defers
    /// the join; a restored display's fallback keeps the saved values); own_background_group.rs
    /// covers them, and the two capture properties below cover every other case.
    fn is_group_join(&self) -> bool {
        self.saved.is_some()
            && self
                .changes
                .values()
                .any(|change| *change == AppliedBackground::Own)
            && self.screen.pictures.keys().any(|display| {
                self.last.get(display) == Some(&AppliedBackground::Own) && !self.changes.contains_key(display)
            })
    }
}

/// A fixed takeover case: `changes`, `screen` pictures, `last` backgrounds by display name; the
/// screen and the saved snapshot share Fill and black, with the given rotations.
fn fixed_case(
    changes: &[&str],
    screen: &[(&str, Option<&str>)],
    last: &[&str],
    saved_rotation: Option<WindowsRotation>,
) -> Case {
    let key = |name: &str| DisplayKey(name.to_owned());
    let pic = |name: &str| PathBuf::from(format!(r"C:\Users\you\Pictures\{name}.jpg"));
    Case {
        changes: changes
            .iter()
            .map(|name| (key(name), AppliedBackground::Own))
            .collect(),
        screen: OwnBackground {
            pictures: screen
                .iter()
                .map(|(name, picture)| (key(name), picture.map(pic)))
                .collect(),
            fit: Fit::Fill,
            color: Color::BLACK,
            rotation: None,
        },
        last: last
            .iter()
            .map(|name| (key(name), AppliedBackground::Own))
            .collect(),
        saved: Some(OwnBackground {
            pictures: BTreeMap::new(),
            fit: Fit::Fill,
            color: Color::BLACK,
            rotation: saved_rotation,
        }),
    }
}

/// Takes over; for a case where rule T1 applies, checks that nothing changes and returns None.
fn snapshot_of(case: &Case) -> Result<Option<OwnBackground>, proptest::test_runner::TestCaseError> {
    use proptest::prelude::*;

    let takeover = case.take_over();
    if !case.takes_snapshot() {
        prop_assert_eq!(&takeover.snapshot, &case.saved);
        prop_assert!(takeover.restore.is_none(), "restore for {:?}", case);
        return Ok(None);
    }
    prop_assert!(takeover.snapshot.is_some(), "no snapshot for {:?}", case);
    Ok(takeover.snapshot)
}

// ---------------------------------------------------------------------------------------------
// Strategies
// ---------------------------------------------------------------------------------------------

fn key_strategy() -> BoxedStrategy<DisplayKey> {
    use proptest::sample::select;
    select(vec!["d1", "d2", "d3"])
        .prop_map(|name| DisplayKey(name.to_owned()))
        .boxed()
}

fn path_strategy() -> BoxedStrategy<PathBuf> {
    use proptest::sample::select;
    select(vec!["A", "B", "U"])
        .prop_map(|name| PathBuf::from(format!(r"C:\Users\you\Pictures\{name}.jpg")))
        .boxed()
}

fn color_strategy() -> BoxedStrategy<Color> {
    use proptest::sample::select;
    select(vec![Color::BLACK, Color::WHITE, Color::rgb(0x20, 0x40, 0x60)]).boxed()
}

fn fit_strategy() -> BoxedStrategy<Fit> {
    use proptest::sample::select;
    select(vec![
        Fit::Fill,
        Fit::Fit,
        Fit::Stretch,
        Fit::Tile,
        Fit::Center,
        Fit::Span,
    ])
    .boxed()
}

fn rotation_strategy() -> BoxedStrategy<Option<WindowsRotation>> {
    use proptest::prelude::*;
    use proptest::sample::select;
    let folder = select(vec!["Rotation", "Holidays"])
        .prop_map(|name| PathBuf::from(format!(r"C:\Users\you\Pictures\{name}")));
    let slideshow = (folder, select(vec![60_000_u32, 600_000]), any::<bool>()).prop_map(
        |(folder, interval_ms, shuffle)| WindowsRotation::Slideshow {
            folder,
            interval_ms,
            shuffle,
        },
    );
    proptest::option::of(prop_oneof![Just(WindowsRotation::Spotlight), slideshow]).boxed()
}

/// A background YAW applies: a picture or a color (never "Don't change").
fn yaw_background_strategy() -> BoxedStrategy<AppliedBackground> {
    use proptest::prelude::*;
    prop_oneof![
        (path_strategy(), fit_strategy(), color_strategy())
            .prop_map(|(path, fit, fill)| AppliedBackground::Picture { path, fit, fill }),
        color_strategy().prop_map(|value| AppliedBackground::Color { value }),
    ]
    .boxed()
}

fn applied_strategy() -> BoxedStrategy<AppliedBackground> {
    use proptest::prelude::*;
    prop_oneof![
        2 => yaw_background_strategy(),
        1 => Just(AppliedBackground::Own),
    ]
    .boxed()
}

fn backgrounds_strategy() -> BoxedStrategy<Backgrounds> {
    proptest::collection::btree_map(key_strategy(), applied_strategy(), 0..=3).boxed()
}

fn own_background_strategy() -> BoxedStrategy<OwnBackground> {
    let pictures =
        proptest::collection::btree_map(key_strategy(), proptest::option::of(path_strategy()), 0..=3);
    (pictures, fit_strategy(), color_strategy(), rotation_strategy())
        .prop_map(|(pictures, fit, color, rotation)| OwnBackground {
            pictures,
            fit,
            color,
            rotation,
        })
        .boxed()
}

fn case_strategy() -> BoxedStrategy<Case> {
    (
        backgrounds_strategy(),
        own_background_strategy(),
        backgrounds_strategy(),
        proptest::option::of(own_background_strategy()),
    )
        .prop_map(|(changes, screen, last, saved)| Case {
            changes,
            screen,
            last,
            saved,
        })
        .boxed()
}

// ---------------------------------------------------------------------------------------------
// Changes
// ---------------------------------------------------------------------------------------------

#[test]
fn changes_is_empty_for_identical_maps() {
    use proptest::prelude::*;
    use yaw_core::own_background::changes;

    run(&backgrounds_strategy(), |backgrounds| {
        prop_assert_eq!(changes(&backgrounds, &backgrounds), BTreeMap::new());
        Ok(())
    });
}

#[test]
fn changes_is_exact_desired_difference() {
    use proptest::prelude::*;
    use yaw_core::own_background::changes;

    run(
        &(backgrounds_strategy(), backgrounds_strategy()),
        |(desired, last)| {
            let result = changes(&desired, &last);
            for (display, wanted) in &desired {
                if last.get(display) == Some(wanted) {
                    prop_assert_eq!(result.get(display), None, "{:?}", display);
                } else {
                    prop_assert_eq!(result.get(display), Some(wanted), "{:?}", display);
                }
            }
            for display in result.keys() {
                prop_assert!(desired.contains_key(display), "{:?} not desired", display);
            }
            Ok(())
        },
    );
}

// ---------------------------------------------------------------------------------------------
// Snapshot
// ---------------------------------------------------------------------------------------------

#[test]
fn yaw_changes_always_have_a_snapshot() {
    use proptest::prelude::*;

    let strategy = (case_strategy(), key_strategy(), yaw_background_strategy());
    run(&strategy, |(mut case, display, background)| {
        case.changes.insert(display, background);
        let takeover = case.take_over();
        prop_assert!(takeover.snapshot.is_some(), "no snapshot for {:?}", case);
        Ok(())
    });
}

#[test]
fn snapshot_retains_all_previously_saved_display_keys() {
    use proptest::prelude::*;

    run(&case_strategy(), |case| {
        let Some(snapshot) = snapshot_of(&case)? else {
            return Ok(());
        };
        if let Some(saved) = &case.saved {
            for display in saved.pictures.keys() {
                prop_assert!(snapshot.pictures.contains_key(display), "{:?} lost", display);
            }
        }
        Ok(())
    });
}

#[test]
fn snapshot_captures_every_non_yaw_screen_picture() {
    use proptest::prelude::*;

    // Fixed witness of a group join: d2 was restored with no picture (nothing saved) and the user
    // put A there; d3 joins. Clearing would wipe the user's picture, so the join is deferred and
    // the snapshot stays as it was during the period.
    let join = fixed_case(&["d3"], &[("d2", Some("A"))], &["d2"], None);
    assert!(join.is_group_join());
    let takeover = join.take_over();
    assert_eq!(takeover.snapshot, join.saved);
    assert_eq!(takeover.restore, None);

    // Outside a group join, every screen picture that isn't YAW's is captured.
    run(&case_strategy(), |case| {
        if case.is_group_join() {
            return Ok(());
        }
        let Some(snapshot) = snapshot_of(&case)? else {
            return Ok(());
        };
        for (display, picture) in &case.screen.pictures {
            if !case.shows_yaws(picture.as_ref()) {
                prop_assert_eq!(snapshot.pictures.get(display), Some(picture), "{:?}", display);
            }
        }
        Ok(())
    });
}

#[test]
fn snapshot_preserves_or_omits_every_yaw_screen_picture() {
    use proptest::prelude::*;

    run(&case_strategy(), |case| {
        let Some(snapshot) = snapshot_of(&case)? else {
            return Ok(());
        };
        for (display, picture) in &case.screen.pictures {
            if case.shows_yaws(picture.as_ref()) {
                prop_assert_eq!(
                    snapshot.pictures.get(display),
                    case.saved_picture(display),
                    "{:?}",
                    display
                );
            }
        }
        Ok(())
    });
}

#[test]
fn snapshot_adds_no_display_outside_saved_or_screen() {
    use proptest::prelude::*;

    run(&case_strategy(), |case| {
        let Some(snapshot) = snapshot_of(&case)? else {
            return Ok(());
        };
        for display in snapshot.pictures.keys() {
            prop_assert!(
                case.saved_picture(display).is_some() || case.screen.pictures.contains_key(display),
                "{:?} came from nowhere",
                display
            );
        }
        Ok(())
    });
}

#[test]
fn snapshot_shared_values_change_only_for_known_user_change() {
    use proptest::prelude::*;
    use yaw_core::own_background::Restore;

    // Fixed witness of a group join: Spotlight was saved; d2 shows its fallback (no picture, no
    // rotation), which is not a user change; d1 joins in the same period. The saved Spotlight and
    // shared values stay, and d1 gets no picture, no restarted rotation and no missing entry.
    let join = fixed_case(
        &["d1"],
        &[("d2", None)],
        &["d2"],
        Some(WindowsRotation::Spotlight),
    );
    assert!(join.is_group_join());
    let takeover = join.take_over();
    let snapshot = takeover.snapshot.clone().expect("a snapshot");
    assert_eq!(snapshot.rotation, Some(WindowsRotation::Spotlight));
    assert_eq!((snapshot.fit, snapshot.color), (Fit::Fill, Color::BLACK));
    assert_eq!(
        takeover.restore,
        Some(Restore {
            background: OwnBackground {
                pictures: BTreeMap::from([(DisplayKey("d1".to_owned()), None)]),
                fit: Fit::Fill,
                color: Color::BLACK,
                rotation: None,
            },
            missing: BTreeMap::new(),
        })
    );

    // Outside a group join, the shared values come from the saved snapshot unless the user changed
    // a display YAW knows.
    run(&case_strategy(), |case| {
        if case.is_group_join() {
            return Ok(());
        }
        let Some(snapshot) = snapshot_of(&case)? else {
            return Ok(());
        };
        let user_changed =
            case.screen.pictures.iter().any(|(display, picture)| {
                case.last.contains_key(display) && !case.shows_yaws(picture.as_ref())
            });
        let source = match &case.saved {
            Some(saved) if !user_changed => saved,
            _ => &case.screen,
        };
        prop_assert_eq!(snapshot.fit, source.fit);
        prop_assert_eq!(snapshot.color, source.color);
        prop_assert_eq!(&snapshot.rotation, &source.rotation);
        Ok(())
    });
}

#[test]
fn snapshot_never_introduces_a_last_applied_yaw_picture() {
    use proptest::prelude::*;

    run(&case_strategy(), |case| {
        let Some(snapshot) = snapshot_of(&case)? else {
            return Ok(());
        };
        if case.screen.rotation.is_some() {
            return Ok(());
        }
        for (display, picture) in &snapshot.pictures {
            let Some(shown) = picture else {
                continue;
            };
            if case.saved_picture(display) == Some(picture) {
                continue;
            }
            let applied_by_yaw = case
                .last
                .values()
                .any(|applied| matches!(applied, AppliedBackground::Picture { path, .. } if path == shown));
            prop_assert!(!applied_by_yaw, "{:?} took YAW's {:?}", display, shown);
        }
        Ok(())
    });
}

// ---------------------------------------------------------------------------------------------
// Restore
// ---------------------------------------------------------------------------------------------

/// Restore rotation rule: a slideshow or no rotation is restored as saved; Spotlight can't be
/// restarted, so its restore has no rotation, no picture and nothing missing.
fn check_restore_rotation(
    takeover: &yaw_core::own_background::Takeover,
) -> Result<(), proptest::test_runner::TestCaseError> {
    use proptest::prelude::*;

    let (Some(restore), Some(snapshot)) = (&takeover.restore, &takeover.snapshot) else {
        return Ok(());
    };
    if snapshot.rotation == Some(WindowsRotation::Spotlight) {
        prop_assert_eq!(&restore.background.rotation, &None, "{:?}", takeover);
        for (display, picture) in &restore.background.pictures {
            prop_assert_eq!(picture, &None, "{:?} in {:?}", display, takeover);
        }
        prop_assert!(restore.missing.is_empty(), "missing in {:?}", takeover);
    } else {
        prop_assert_eq!(&restore.background.rotation, &snapshot.rotation, "{:?}", takeover);
    }
    Ok(())
}

#[test]
fn restore_never_starts_spotlight() {
    let key = |name: &str| DisplayKey(name.to_owned());
    let pic = |name: &str| PathBuf::from(format!(r"C:\Users\you\Pictures\{name}.jpg"));
    let slideshow = WindowsRotation::Slideshow {
        folder: PathBuf::from(r"C:\Users\you\Pictures\Rotation"),
        interval_ms: 600_000,
        shuffle: true,
    };
    // Fixed cases first: an empty screen keeps the saved shared values, so the restore follows the
    // saved rotation. The Spotlight case is the deterministic witness.
    let fixed: Vec<Case> = [None, Some(slideshow), Some(WindowsRotation::Spotlight)]
        .into_iter()
        .map(|rotation| Case {
            changes: BTreeMap::from([(key("d1"), AppliedBackground::Own)]),
            screen: OwnBackground {
                pictures: BTreeMap::new(),
                fit: Fit::Fill,
                color: Color::BLACK,
                rotation: None,
            },
            last: BTreeMap::from([(
                key("d1"),
                AppliedBackground::Picture {
                    path: pic("A"),
                    fit: Fit::Fill,
                    fill: Color::BLACK,
                },
            )]),
            saved: Some(OwnBackground {
                pictures: BTreeMap::from([(key("d1"), Some(pic("U")))]),
                fit: Fit::Center,
                color: Color::WHITE,
                rotation,
            }),
        })
        .collect();
    for case in &fixed {
        let takeover = case.take_over();
        assert!(takeover.restore.is_some(), "no restore for {case:?}");
        if let Err(error) = check_restore_rotation(&takeover) {
            panic!("{error}");
        }
    }

    run(&case_strategy(), |case| check_restore_rotation(&case.take_over()));
}

#[test]
fn spotlight_snapshot_restore_is_saved_color() {
    use proptest::prelude::*;
    use yaw_core::own_background::take_over;

    let strategy = (
        backgrounds_strategy(),
        key_strategy(),
        backgrounds_strategy(),
        own_background_strategy(),
        own_background_strategy(),
    );
    run(
        &strategy,
        |(mut changes, display, last, mut saved, mut screen)| {
            changes.insert(display, AppliedBackground::Own);
            saved.rotation = Some(WindowsRotation::Spotlight);
            // An empty screen shows no user change, so the saved snapshot is kept as it is.
            screen.pictures.clear();

            let mut calls = 0_usize;
            let takeover = take_over(&changes, &screen, &last, Some(&saved), |_: &Path| {
                calls += 1;
                true
            });

            let Some(restore) = &takeover.restore else {
                return Err(TestCaseError::fail(format!("no restore for {changes:?}")));
            };
            prop_assert_eq!(&restore.background.rotation, &None);
            let own: Vec<&DisplayKey> = changes
                .iter()
                .filter(|(_, value)| **value == AppliedBackground::Own)
                .map(|(display, _)| display)
                .collect();
            prop_assert_eq!(restore.background.pictures.keys().collect::<Vec<_>>(), own);
            for (display, picture) in &restore.background.pictures {
                prop_assert_eq!(picture, &None, "{:?}", display);
            }
            prop_assert_eq!(restore.background.fit, saved.fit);
            prop_assert_eq!(restore.background.color, saved.color);
            prop_assert!(restore.missing.is_empty(), "missing {:?}", restore.missing);
            prop_assert_eq!(calls, 0);
            prop_assert_eq!(&takeover.snapshot, &Some(saved));
            Ok(())
        },
    );
}
