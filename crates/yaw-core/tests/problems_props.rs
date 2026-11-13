#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Properties of problems (DESIGN.md §4.5): over arbitrary sequences of failures, clears and
//! notification takes, what is shown, in which order, and what is notified match a model kept here.
//!
//! The model keeps, per check, the history of failures since its last clear and derives visibility
//! from it (a lasting failure, or at least three failures), independently of the module's counters.
//! The API under test is imported inside each test and helper. Failure persistence is off, so nothing
//! is written next to the sources; a failure message carries the minimal failing input.

use std::num::NonZeroU32;

use proptest::strategy::{Just, Strategy};
use proptest::test_runner::TestCaseError;
use yaw_core::appearance::Theme;
use yaw_core::interfaces::FailureKind;
use yaw_core::state::DisplayKey;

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

fn run<S: Strategy>(strategy: &S, test: impl Fn(S::Value) -> Result<(), TestCaseError>) {
    if let Err(error) = runner().run(strategy, test) {
        panic!("{error}");
    }
}

fn shared(theme: Theme) -> yaw_core::problems::BackgroundSetting {
    use yaw_core::problems::BackgroundSetting;
    BackgroundSetting { theme, display: None }
}

fn on(theme: Theme, key: &str) -> yaw_core::problems::BackgroundSetting {
    use yaw_core::problems::BackgroundSetting;
    BackgroundSetting {
        theme,
        display: Some(DisplayKey(key.to_owned())),
    }
}

fn shown(problems: &yaw_core::problems::Problems) -> Vec<yaw_core::problems::Problem> {
    problems.current().cloned().collect()
}

fn summary(n: usize) -> Option<String> {
    match n {
        0 => None,
        1 => Some("1 problem".to_owned()),
        n => Some(format!("{n} problems")),
    }
}

fn kind(lasting: bool) -> FailureKind {
    if lasting {
        FailureKind::Lasting
    } else {
        FailureKind::ShortLived
    }
}

/// Shown once a check has a lasting failure or at least three failures since its last clear.
fn visible(history: &[FailureKind]) -> bool {
    history.contains(&FailureKind::Lasting) || history.len() >= 3
}

/// One of the folder problems of `at`.
fn folder_problem(at: yaw_core::problems::BackgroundSetting, variant: u8) -> yaw_core::problems::Problem {
    use yaw_core::problems::Problem;
    match variant % 3 {
        0 => Problem::FolderMissing(at),
        1 => Problem::FolderUnreadable(at),
        _ => Problem::FolderEmpty(at),
    }
}

// ---------------------------------------------------------------------------------------------
// One check
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone)]
enum OneOp {
    Clear,
    Fail { variant: u8, lasting: bool },
}

fn one_op() -> impl Strategy<Value = OneOp> {
    proptest::prop_oneof![
        1 => Just(OneOp::Clear),
        6 => (0u8..3, proptest::bool::weighted(0.2))
            .prop_map(|(variant, lasting)| OneOp::Fail { variant, lasting }),
    ]
}

#[test]
fn visibility_matches_failures_since_last_success() {
    use yaw_core::problems::{Check, Problems};

    run(&proptest::collection::vec(one_op(), 0..128), |ops| {
        let at = shared(Theme::Light);
        let mut problems = Problems::default();
        // Failures since the last clear, oldest first.
        let mut history: Vec<(FailureKind, yaw_core::problems::Problem)> = Vec::new();
        for (step, op) in ops.iter().enumerate() {
            match op {
                OneOp::Clear => {
                    problems.clear(&Check::Folder(at.clone()));
                    history.clear();
                }
                OneOp::Fail { variant, lasting } => {
                    let problem = folder_problem(at.clone(), *variant);
                    problems.record(problem.clone(), kind(*lasting));
                    history.push((kind(*lasting), problem));
                }
            }
            let kinds: Vec<FailureKind> = history.iter().map(|(kind, _)| *kind).collect();
            let expected: Vec<_> = if visible(&kinds) {
                history
                    .last()
                    .map(|(_, problem)| problem.clone())
                    .into_iter()
                    .collect()
            } else {
                Vec::new()
            };
            proptest::prop_assert_eq!(&shown(&problems), &expected, "after step {}", step);
            proptest::prop_assert_eq!(problems.len(), expected.len());
            proptest::prop_assert_eq!(problems.is_empty(), expected.is_empty());
        }
        Ok(())
    });
}

// ---------------------------------------------------------------------------------------------
// Several checks
// ---------------------------------------------------------------------------------------------

/// Theme, Folder(Light), Folder(Dark), Folder(Light on A), Folder(Light on B), Picture(Light),
/// OwnBackground(Light), ConfigValue("/schedule").
const POOL: usize = 8;

fn pool_check(index: usize) -> yaw_core::problems::Check {
    use yaw_core::problems::Check;
    match index {
        0 => Check::Theme,
        1 => Check::Folder(shared(Theme::Light)),
        2 => Check::Folder(shared(Theme::Dark)),
        3 => Check::Folder(on(Theme::Light, "A")),
        4 => Check::Folder(on(Theme::Light, "B")),
        5 => Check::Picture(shared(Theme::Light)),
        6 => Check::OwnBackground(shared(Theme::Light)),
        _ => Check::ConfigValue("/schedule".to_owned()),
    }
}

/// A problem of the pool check `index`, choosing among its alternatives.
fn pool_problem(index: usize, variant: u8, count: NonZeroU32) -> yaw_core::problems::Problem {
    use yaw_core::problems::Problem;
    match index {
        0 => Problem::ThemeNotApplied,
        1 => folder_problem(shared(Theme::Light), variant),
        2 => folder_problem(shared(Theme::Dark), variant),
        3 => folder_problem(on(Theme::Light, "A"), variant),
        4 => folder_problem(on(Theme::Light, "B"), variant),
        5 => match variant % 3 {
            0 => Problem::PictureMissing(shared(Theme::Light)),
            1 => Problem::PictureNotApplied(shared(Theme::Light)),
            _ => Problem::PicturesSkipped(shared(Theme::Light), count),
        },
        6 => match variant % 2 {
            0 => Problem::SpotlightWasOn(shared(Theme::Light)),
            _ => Problem::OwnPictureMissing(shared(Theme::Light)),
        },
        _ => match variant % 2 {
            0 => Problem::InvalidValue("/schedule".to_owned()),
            _ => Problem::SameStartTimes,
        },
    }
}

#[derive(Debug, Clone)]
enum Op {
    Clear(usize),
    Fail {
        check: usize,
        variant: u8,
        count: NonZeroU32,
        lasting: bool,
    },
    Take(bool),
}

fn op() -> impl Strategy<Value = Op> {
    proptest::prop_oneof![
        1 => (0..POOL).prop_map(Op::Clear),
        6 => (
            0..POOL,
            0u8..6,
            (1u32..=5).prop_map(|n| NonZeroU32::new(n).unwrap()),
            proptest::bool::weighted(0.2),
        )
            .prop_map(|(check, variant, count, lasting)| Op::Fail {
                check,
                variant,
                count,
                lasting,
            }),
        2 => proptest::bool::ANY.prop_map(Op::Take),
    ]
}

/// The model of one check's entry: failures since the check's last clear, the latest problem, and
/// whether its appearance is still to be notified.
struct Entry {
    check: usize,
    history: Vec<FailureKind>,
    latest: yaw_core::problems::Problem,
    pending: bool,
}

#[test]
fn multiple_checks_match_independent_model() {
    use yaw_core::problems::Problems;

    run(&proptest::collection::vec(op(), 0..160), |ops| {
        let mut problems = Problems::default();
        // Entries in the order of their first failure since their last clear.
        let mut model: Vec<Entry> = Vec::new();
        for (step, op) in ops.iter().enumerate() {
            match op {
                Op::Clear(check) => {
                    problems.clear(&pool_check(*check));
                    model.retain(|entry| entry.check != *check);
                }
                Op::Fail {
                    check,
                    variant,
                    count,
                    lasting,
                } => {
                    let problem = pool_problem(*check, *variant, *count);
                    proptest::prop_assert_eq!(problem.check(), pool_check(*check));
                    problems.record(problem.clone(), kind(*lasting));
                    let position = model.iter().position(|entry| entry.check == *check);
                    let entry = match position {
                        Some(index) => &mut model[index],
                        None => {
                            model.push(Entry {
                                check: *check,
                                history: Vec::new(),
                                latest: problem.clone(),
                                pending: false,
                            });
                            model.last_mut().unwrap()
                        }
                    };
                    let was_visible = visible(&entry.history);
                    entry.history.push(kind(*lasting));
                    entry.latest = problem;
                    if !was_visible && visible(&entry.history) {
                        entry.pending = true;
                    }
                }
                Op::Take(window_open) => {
                    let mut expected = Vec::new();
                    for entry in &mut model {
                        if entry.pending {
                            if !*window_open {
                                expected.push(entry.latest.clone());
                            }
                            entry.pending = false;
                        }
                    }
                    proptest::prop_assert_eq!(
                        &problems.take_notifications(*window_open),
                        &expected,
                        "notifications at step {}",
                        step
                    );
                }
            }
            let expected: Vec<_> = model
                .iter()
                .filter(|entry| visible(&entry.history))
                .map(|entry| entry.latest.clone())
                .collect();
            proptest::prop_assert_eq!(&shown(&problems), &expected, "shown after step {}", step);
            proptest::prop_assert_eq!(problems.len(), expected.len());
            proptest::prop_assert_eq!(problems.is_empty(), expected.is_empty());
            proptest::prop_assert_eq!(problems.summary(), summary(expected.len()));
        }
        Ok(())
    });
}
