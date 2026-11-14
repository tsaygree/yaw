#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! The "Don't change" group (DESIGN.md §5.4): Windows clears every display's picture to show a
//! color, so YAW restores pictures on every display of the group or on none. A takeover first
//! classifies the screen against the prior snapshot and the last-applied markers, then corrects
//! the snapshot (displays showing YAW's fallback color keep their saved pictures), then plans the
//! group step on that corrected snapshot. A genuine user change is never overwritten: a step that
//! would wipe it is deferred. Recovery brings every fallback picture back together, once every
//! file exists, without touching the shared fit, color or rotation.
//!
//! The API under test is imported inside each test and helper, so that this file stands alone.
//! All data is synthetic: paths use the `C:\Users\you\...` placeholder, display keys are made up
//! (`A < B < C`), and the `exists` predicate is an in-memory closure.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use yaw_core::appearance::{Color, Fit};
use yaw_core::state::{
    AppliedBackground, DisplayKey, LastApplied, OwnBackground, OwnFallback, WindowsRotation,
};

// ---------------------------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------------------------

fn key(name: &str) -> DisplayKey {
    DisplayKey(name.to_owned())
}

fn pic(name: &str) -> PathBuf {
    PathBuf::from(format!(r"C:\Users\you\Own\{name}.jpg"))
}

/// The shared color and fit of every saved snapshot here.
const SAVED_COLOR: Color = Color::rgb(0x11, 0x22, 0x33);
const SAVED_FIT: Fit = Fit::Center;
/// A color and a fit only the user sets.
const USER_COLOR: Color = Color::rgb(0x61, 0x41, 0x21);
const USER_FIT: Fit = Fit::Tile;

fn pictures(entries: &[(&str, Option<&str>)]) -> BTreeMap<DisplayKey, Option<PathBuf>> {
    entries
        .iter()
        .map(|(name, picture)| (key(name), picture.map(pic)))
        .collect()
}

/// A saved snapshot with the shared fit and color above.
fn saved(entries: &[(&str, Option<&str>)], rotation: Option<WindowsRotation>) -> OwnBackground {
    OwnBackground {
        pictures: pictures(entries),
        fit: SAVED_FIT,
        color: SAVED_COLOR,
        rotation,
    }
}

/// A screen with the given pictures and shared values.
fn shown(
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

/// The saved snapshot U on A and U2 on B.
fn saved_two() -> OwnBackground {
    saved(&[("A", Some("U")), ("B", Some("U2"))], None)
}

/// A screen with the given pictures and the saved shared fit and color (what YAW leaves there).
fn screen(entries: &[(&str, Option<&str>)]) -> OwnBackground {
    saved(entries, None)
}

fn slideshow() -> WindowsRotation {
    WindowsRotation::Slideshow {
        folder: PathBuf::from(r"C:\Users\you\Pictures\Rotation"),
        interval_ms: 600_000,
        shuffle: true,
    }
}

fn own_on(names: &[&str]) -> BTreeMap<DisplayKey, AppliedBackground> {
    names
        .iter()
        .map(|name| (key(name), AppliedBackground::Own))
        .collect()
}

/// Last-applied markers: `own` restored, `entries` showing their fallback color for the missing
/// picture, `unfinished` marked by an interrupted group step.
fn last(own: &[&str], entries: &[(&str, &str)], unfinished: &[&str]) -> LastApplied {
    LastApplied {
        theme: None,
        backgrounds: own_on(own),
        unfinished: unfinished.iter().map(|name| key(name)).collect(),
        own_missing: entries
            .iter()
            .map(|(name, picture)| {
                (
                    key(name),
                    OwnFallback {
                        picture: pic(picture),
                        color: SAVED_COLOR,
                    },
                )
            })
            .collect(),
    }
}

fn targets(entries: &[(&str, Option<&str>)]) -> BTreeMap<DisplayKey, Option<PathBuf>> {
    pictures(entries)
}

fn fallbacks(entries: &[(&str, &str)]) -> BTreeMap<DisplayKey, PathBuf> {
    entries
        .iter()
        .map(|(name, picture)| (key(name), pic(picture)))
        .collect()
}

/// A restore step: the targets with the saved fit and color, no rotation.
fn restore_step(
    affected: &[(&str, Option<&str>)],
    missing: &[(&str, &str)],
) -> yaw_core::own_background::GroupStep {
    yaw_core::own_background::GroupStep {
        affected: targets(affected),
        fit: Some(SAVED_FIT),
        color: Some(SAVED_COLOR),
        rotation: None,
        fallbacks: fallbacks(missing),
    }
}

/// A recovery step: only the pictures, no shared call and no fallback.
fn recovery_step(affected: &[(&str, Option<&str>)]) -> yaw_core::own_background::GroupStep {
    yaw_core::own_background::GroupStep {
        affected: targets(affected),
        fit: None,
        color: None,
        rotation: None,
        fallbacks: BTreeMap::new(),
    }
}

/// One evaluation's input: the pictures in `absent` are missing.
struct Case {
    changes: BTreeMap<DisplayKey, AppliedBackground>,
    screen: OwnBackground,
    last: LastApplied,
    saved: OwnBackground,
    absent: BTreeSet<PathBuf>,
}

impl Case {
    fn new(
        changes: &[&str],
        screen: OwnBackground,
        last: LastApplied,
        saved: OwnBackground,
        absent: &[&str],
    ) -> Self {
        Self {
            changes: own_on(changes),
            screen,
            last,
            saved,
            absent: absent.iter().map(|name| pic(name)).collect(),
        }
    }

    fn take_over(&self) -> yaw_core::own_background::GroupTakeover {
        use yaw_core::own_background::{GroupInput, take_over_group};

        let input = GroupInput {
            changes: &self.changes,
            screen: &self.screen,
            last_applied: &self.last,
            saved: Some(&self.saved),
        };
        take_over_group(input, |path: &Path| !self.absent.contains(path))
    }

    fn recover(&self) -> yaw_core::own_background::Recovery {
        use yaw_core::own_background::{GroupInput, recover_group};

        let input = GroupInput {
            changes: &self.changes,
            screen: &self.screen,
            last_applied: &self.last,
            saved: Some(&self.saved),
        };
        recover_group(input, |path: &Path| !self.absent.contains(path))
    }
}

// ---------------------------------------------------------------------------------------------
// Takeover: classification, the corrected snapshot and the plan
// ---------------------------------------------------------------------------------------------

#[test]
fn fallback_readings_keep_the_snapshot_and_plan_the_group() {
    use yaw_core::own_background::{GroupAction, GroupTakeover};

    // A and B show the fallback color for U and U2; U2 is still missing; C, unknown to the
    // snapshot, joins showing no picture.
    let case = Case::new(
        &["C"],
        screen(&[("A", None), ("B", None), ("C", None)]),
        last(&["A", "B"], &[("A", "U"), ("B", "U2")], &[]),
        saved_two(),
        &["U2"],
    );

    assert_eq!(
        case.take_over(),
        GroupTakeover {
            // The fallback readings keep the saved pictures; C's reading is new.
            snapshot: Some(saved(&[("A", Some("U")), ("B", Some("U2")), ("C", None)], None)),
            // U2 is missing: every connected display shows the saved color, and each waits for its
            // intended picture (C's is the first saved picture, U).
            step: GroupAction::Apply(restore_step(
                &[("A", None), ("B", None), ("C", None)],
                &[("A", "U"), ("B", "U2"), ("C", "U")],
            )),
        }
    );
}

#[test]
fn classification_uses_the_prior_snapshot() {
    use yaw_core::own_background::{GroupAction, GroupTakeover};

    // A was restored with U; the user put X there. B joins and its U2 is missing.
    let case = Case::new(
        &["B"],
        screen(&[("A", Some("X")), ("B", Some("U2"))]),
        last(&["A"], &[], &[]),
        saved_two(),
        &["U2"],
    );

    // Judged against the prior snapshot X is the user's, and a clear would wipe it: deferred, and
    // X is not saved during the period.
    assert_eq!(
        case.take_over(),
        GroupTakeover {
            snapshot: Some(saved_two()),
            step: GroupAction::Defer,
        }
    );
}

#[test]
fn color_plan_defers_on_any_user_change() {
    use yaw_core::own_background::{GroupAction, GroupTakeover};

    let spotlight = saved(
        &[("A", Some("U")), ("B", Some("U2"))],
        Some(WindowsRotation::Spotlight),
    );
    let empty = saved(&[("A", None), ("B", None)], None);
    let cases = [
        // U2 missing: the color plan.
        (
            "display",
            saved_two(),
            screen(&[("A", Some("X")), ("B", Some("U2"))]),
        ),
        (
            "fit",
            saved_two(),
            shown(
                &[("A", Some("U")), ("B", Some("U2"))],
                USER_FIT,
                SAVED_COLOR,
                None,
            ),
        ),
        (
            "color",
            saved_two(),
            shown(
                &[("A", Some("U")), ("B", Some("U2"))],
                SAVED_FIT,
                USER_COLOR,
                None,
            ),
        ),
        (
            "slideshow",
            saved_two(),
            shown(
                &[("A", Some("U")), ("B", Some("U2"))],
                SAVED_FIT,
                SAVED_COLOR,
                Some(slideshow()),
            ),
        ),
        (
            "spotlight",
            saved_two(),
            shown(
                &[("A", Some("U")), ("B", Some("U2"))],
                SAVED_FIT,
                SAVED_COLOR,
                Some(WindowsRotation::Spotlight),
            ),
        ),
        // A saved Spotlight: YAW left A without a picture and without a rotation.
        (
            "display over Spotlight",
            spotlight.clone(),
            screen(&[("A", Some("X")), ("B", None)]),
        ),
        (
            "slideshow over Spotlight",
            spotlight.clone(),
            shown(
                &[("A", None), ("B", None)],
                SAVED_FIT,
                SAVED_COLOR,
                Some(slideshow()),
            ),
        ),
        (
            "Spotlight again over Spotlight",
            spotlight,
            shown(
                &[("A", None), ("B", None)],
                SAVED_FIT,
                SAVED_COLOR,
                Some(WindowsRotation::Spotlight),
            ),
        ),
        // No saved picture anywhere: YAW left A without a picture.
        (
            "display over no pictures",
            empty.clone(),
            screen(&[("A", Some("X")), ("B", None)]),
        ),
        (
            "color over no pictures",
            empty.clone(),
            shown(&[("A", None), ("B", None)], SAVED_FIT, USER_COLOR, None),
        ),
        (
            "slideshow over no pictures",
            empty,
            shown(
                &[("A", None), ("B", None)],
                SAVED_FIT,
                SAVED_COLOR,
                Some(slideshow()),
            ),
        ),
    ];
    for (label, prior, on_screen) in cases {
        let case = Case::new(&["B"], on_screen, last(&["A"], &[], &[]), prior.clone(), &["U2"]);

        assert_eq!(
            case.take_over(),
            GroupTakeover {
                snapshot: Some(prior),
                step: GroupAction::Defer,
            },
            "{label}"
        );
    }
}

#[test]
fn pictures_plan_skips_a_user_display() {
    use yaw_core::own_background::{GroupAction, GroupTakeover};

    // The user put X on A; B joins and U2 exists: B gets its picture, A keeps X.
    let case = Case::new(
        &["B"],
        screen(&[("A", Some("X")), ("B", Some("U2"))]),
        last(&["A"], &[], &[]),
        saved_two(),
        &[],
    );
    assert_eq!(
        case.take_over(),
        GroupTakeover {
            snapshot: Some(saved(&[("A", Some("X")), ("B", Some("U2"))], None)),
            step: GroupAction::Apply(restore_step(&[("B", Some("U2"))], &[])),
        }
    );

    // The user changed the shared color instead: setting it again would replace it.
    let case = Case::new(
        &["B"],
        OwnBackground {
            color: USER_COLOR,
            ..screen(&[("A", Some("U")), ("B", Some("U2"))])
        },
        last(&["A"], &[], &[]),
        saved_two(),
        &[],
    );
    assert_eq!(
        case.take_over(),
        GroupTakeover {
            snapshot: Some(saved_two()),
            step: GroupAction::Defer,
        }
    );
}

#[test]
fn pictures_plan_brings_fallback_displays_back() {
    use yaw_core::own_background::{GroupAction, GroupTakeover};

    // A and B show the fallback color; U2 exists again; C joins.
    let case = Case::new(
        &["C"],
        screen(&[("A", None), ("B", None), ("C", None)]),
        last(&["A", "B"], &[("A", "U"), ("B", "U2")], &[]),
        saved_two(),
        &[],
    );

    assert_eq!(
        case.take_over(),
        GroupTakeover {
            snapshot: Some(saved(&[("A", Some("U")), ("B", Some("U2")), ("C", None)], None)),
            step: GroupAction::Apply(restore_step(
                &[("A", Some("U")), ("B", Some("U2")), ("C", Some("U"))],
                &[],
            )),
        }
    );
}

#[test]
fn color_plan_affects_every_connected_display() {
    use yaw_core::own_background::{GroupAction, GroupTakeover};

    let prior = saved(&[("A", Some("U")), ("B", Some("U2")), ("C", Some("U3"))], None);
    let expected = GroupTakeover {
        snapshot: Some(prior.clone()),
        step: GroupAction::Apply(restore_step(
            &[("A", None), ("B", None), ("C", None)],
            &[("A", "U"), ("B", "U2"), ("C", "U3")],
        )),
    };

    // A and B were restored with their pictures; C joins and its U3 is missing.
    let case = Case::new(
        &["C"],
        screen(&[("A", Some("U")), ("B", Some("U2")), ("C", Some("U3"))]),
        last(&["A", "B"], &[], &[]),
        prior.clone(),
        &["U3"],
    );
    assert_eq!(case.take_over(), expected, "restored displays");

    // B is unfinished: the engine removed its reading, but it still enters Own and is affected.
    let case = Case::new(
        &["B", "C"],
        screen(&[("A", Some("U")), ("C", Some("U3"))]),
        last(&["A"], &[], &["B"]),
        prior,
        &["U3"],
    );
    assert_eq!(case.take_over(), expected, "unfinished display");
}

#[test]
fn unfinished_readings_are_not_the_users() {
    use yaw_core::own_background::{GroupAction, GroupTakeover};

    // B is unfinished (its reading removed, shared values frozen); A shows U; U2 exists.
    let case = Case::new(
        &["B"],
        screen(&[("A", Some("U"))]),
        last(&["A"], &[], &["B"]),
        saved_two(),
        &[],
    );
    assert_eq!(
        case.take_over(),
        GroupTakeover {
            snapshot: Some(saved_two()),
            step: GroupAction::Apply(restore_step(&[("B", Some("U2"))], &[])),
        }
    );

    // A saved Spotlight: A shows its fallback (no picture, no rotation). C joins in the same period:
    // the saved Spotlight stays, and C gets no picture, no restart and no fallback.
    let spotlight = saved(
        &[("A", Some("U")), ("B", Some("U2"))],
        Some(WindowsRotation::Spotlight),
    );
    let case = Case::new(
        &["C"],
        screen(&[("A", None), ("C", None)]),
        last(&["A"], &[], &[]),
        spotlight,
        &[],
    );
    assert_eq!(
        case.take_over(),
        GroupTakeover {
            snapshot: Some(saved(
                &[("A", Some("U")), ("B", Some("U2")), ("C", None)],
                Some(WindowsRotation::Spotlight),
            )),
            step: GroupAction::Apply(restore_step(&[("C", None)], &[])),
        }
    );
}

// ---------------------------------------------------------------------------------------------
// Recovery: the pictures come back together
// ---------------------------------------------------------------------------------------------

/// A and B show the fallback color for U and U2; nothing enters Own.
fn fallback_case(on_screen: OwnBackground, absent: &[&str]) -> Case {
    Case::new(
        &[],
        on_screen,
        last(&["A", "B"], &[("A", "U"), ("B", "U2")], &[]),
        saved_two(),
        absent,
    )
}

#[test]
fn recovery_waits_for_every_file() {
    use yaw_core::own_background::Recovery;

    let case = fallback_case(screen(&[("A", None), ("B", None)]), &["U2"]);

    assert_eq!(case.recover(), Recovery::Nothing);
}

#[test]
fn recovery_brings_every_fallback_back_without_shared_calls() {
    use yaw_core::own_background::Recovery;

    let case = fallback_case(screen(&[("A", None), ("B", None)]), &[]);

    assert_eq!(
        case.recover(),
        Recovery::Apply(recovery_step(&[("A", Some("U")), ("B", Some("U2"))]))
    );
}

#[test]
fn recovery_keeps_a_user_display_and_drops_on_a_shared_change() {
    use yaw_core::own_background::Recovery;

    // The user put X on A: only B gets its picture back.
    let case = fallback_case(screen(&[("A", Some("X")), ("B", None)]), &[]);
    assert_eq!(
        case.recover(),
        Recovery::Apply(recovery_step(&[("B", Some("U2"))]))
    );

    // The user changed the shared color or started a rotation: the entries are dropped, no call.
    let changed = [
        OwnBackground {
            color: USER_COLOR,
            ..screen(&[("A", None), ("B", None)])
        },
        OwnBackground {
            rotation: Some(slideshow()),
            ..screen(&[("A", None), ("B", None)])
        },
    ];
    for on_screen in changed {
        let case = fallback_case(on_screen.clone(), &[]);
        assert_eq!(case.recover(), Recovery::DropFallbacks, "{on_screen:?}");
    }
}

// ---------------------------------------------------------------------------------------------
// Property: a finished step never mixes pictures with the color
// ---------------------------------------------------------------------------------------------

/// The default number of cases; no failure files.
fn run<S: proptest::strategy::Strategy>(
    strategy: &S,
    test: impl Fn(S::Value) -> Result<(), proptest::test_runner::TestCaseError>,
) {
    use proptest::test_runner::{Config, TestRunner};

    let mut runner = TestRunner::new(Config {
        failure_persistence: None,
        ..Config::default()
    });
    if let Err(error) = runner.run(strategy, test) {
        panic!("{error}");
    }
}

/// What a connected display is to the group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    /// Restored earlier in the period (last applied Own).
    Restored,
    /// Connected or changed to Own now; its reading is on screen.
    Entering,
    /// Left unfinished by an interrupted group step: entering, its reading removed by the engine.
    Unfinished,
}

/// A valid group without user changes. Display `D<i>` is connected with `roles[i]`; `saved[i]` is
/// its snapshot entry (None: unknown to the snapshot; Some(None): saved without a picture;
/// Some(Some(p)): picture `P<p>`); `D9` is a disconnected saved display. `fallback`: the restored
/// displays show the color left by a color step (otherwise their intended pictures).
#[derive(Debug, Clone)]
struct Group {
    roles: Vec<Role>,
    saved: Vec<Option<Option<usize>>>,
    disconnected: Option<Option<usize>>,
    exists: Vec<bool>,
    fallback: bool,
}

fn group_strategy() -> impl proptest::strategy::Strategy<Value = Group> {
    use proptest::collection::vec;
    use proptest::prelude::*;
    use proptest::sample::select;

    let role = select(vec![Role::Restored, Role::Entering, Role::Unfinished]);
    let entry = proptest::option::of(proptest::option::of(0usize..3));
    (1usize..=4)
        .prop_flat_map(move |n| {
            (
                vec(role.clone(), n),
                vec(entry.clone(), n),
                entry.clone(),
                vec(any::<bool>(), 3),
                any::<bool>(),
            )
        })
        .prop_map(|(roles, saved, disconnected, exists, fallback)| Group {
            roles,
            saved,
            disconnected,
            exists,
            fallback,
        })
}

fn numbered(index: usize) -> PathBuf {
    pic(&format!("P{index}"))
}

fn display(index: usize) -> DisplayKey {
    key(&format!("D{index}"))
}

impl Group {
    fn snapshot(&self) -> OwnBackground {
        let mut pictures: BTreeMap<DisplayKey, Option<PathBuf>> = self
            .saved
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| entry.map(|picture| (display(index), picture.map(numbered))))
            .collect();
        if let Some(picture) = self.disconnected {
            pictures.insert(key("D9"), picture.map(numbered));
        }
        OwnBackground {
            pictures,
            fit: SAVED_FIT,
            color: SAVED_COLOR,
            rotation: None,
        }
    }

    /// Its own saved picture, otherwise the first saved picture in display-key order.
    fn intended(&self, index: usize) -> Option<PathBuf> {
        let snapshot = self.snapshot();
        snapshot
            .pictures
            .get(&display(index))
            .cloned()
            .flatten()
            .or_else(|| snapshot.pictures.values().flatten().next().cloned())
    }

    /// The case, and every connected display's picture before the step (an unfinished display
    /// shows whatever the interrupted step left: here a picture YAW never saved).
    fn case(&self) -> (Case, BTreeMap<DisplayKey, Option<PathBuf>>) {
        let mut on_screen = BTreeMap::new();
        let mut desktop = BTreeMap::new();
        let mut changes = Vec::new();
        let mut own = Vec::new();
        let mut entries = Vec::new();
        let mut unfinished = Vec::new();
        for (index, role) in self.roles.iter().enumerate() {
            let shown = match role {
                Role::Restored => {
                    own.push(index);
                    if self.fallback {
                        if let Some(picture) = self.intended(index) {
                            entries.push((index, picture));
                        }
                        None
                    } else {
                        self.intended(index)
                    }
                }
                Role::Entering => {
                    changes.push(index);
                    self.saved[index].flatten().map(numbered)
                }
                Role::Unfinished => {
                    changes.push(index);
                    unfinished.push(index);
                    Some(pic("half-applied"))
                }
            };
            if *role != Role::Unfinished {
                on_screen.insert(display(index), shown.clone());
            }
            desktop.insert(display(index), shown);
        }
        let last = LastApplied {
            theme: None,
            backgrounds: own
                .iter()
                .map(|&index| (display(index), AppliedBackground::Own))
                .collect(),
            unfinished: unfinished.iter().map(|&index| display(index)).collect(),
            own_missing: entries
                .into_iter()
                .map(|(index, picture)| {
                    (
                        display(index),
                        OwnFallback {
                            picture,
                            color: SAVED_COLOR,
                        },
                    )
                })
                .collect(),
        };
        let absent = (0..3).filter(|&p| !self.exists[p]).map(numbered).collect();
        let case = Case {
            changes: changes
                .iter()
                .map(|&index| (display(index), AppliedBackground::Own))
                .collect(),
            screen: OwnBackground {
                pictures: on_screen,
                ..self.snapshot()
            },
            last,
            saved: self.snapshot(),
            absent,
        };
        (case, desktop)
    }
}

#[test]
fn finished_steps_never_mix() {
    use proptest::prelude::*;
    use yaw_core::own_background::GroupAction;

    run(&group_strategy(), |group| {
        prop_assume!(group.roles.iter().any(|role| *role != Role::Restored));
        let (case, mut desktop) = group.case();

        let takeover = case.take_over();
        let GroupAction::Apply(step) = &takeover.step else {
            return Err(TestCaseError::fail(format!(
                "no user change, yet {:?} for {group:?}",
                takeover.step
            )));
        };
        for entering in case.changes.keys() {
            prop_assert!(
                step.affected.contains_key(entering),
                "{entering:?} enters but is not affected: {step:?} for {group:?}"
            );
        }

        // Windows: clearing any display's picture clears every display's; a picture is per display.
        for (target, picture) in &step.affected {
            match picture {
                None => desktop.values_mut().for_each(|shown| *shown = None),
                Some(path) => {
                    desktop.insert(target.clone(), Some(path.clone()));
                }
            }
        }
        let with_picture = desktop.values().filter(|shown| shown.is_some()).count();
        prop_assert!(
            with_picture == 0 || with_picture == desktop.len(),
            "mixed desktop {desktop:?} after {step:?} for {group:?}"
        );
        if step.affected.values().all(Option::is_some) {
            prop_assert!(
                step.fallbacks.is_empty(),
                "a pictures step with fallbacks {step:?} for {group:?}"
            );
        }
        Ok(())
    });
}
