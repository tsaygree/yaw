#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! The tray's count words (DESIGN.md §9.4): "1 problem", "{n} problems", or none without problems,
//! written once in the core; the problem list's summary uses the same words.
//!
//! The new function is imported inside each test, so that this file stands alone. Expected words
//! are literals written here. No files, no desktop.

use yaw_core::interfaces::FailureKind;
use yaw_core::problems::{Problem, Problems};

#[test]
fn count_text_words() {
    use yaw_core::problems::count_text;

    assert_eq!(count_text(0), None);
    assert_eq!(count_text(1), Some("1 problem".to_string()));
    assert_eq!(count_text(2), Some("2 problems".to_string()));
    assert_eq!(count_text(17), Some("17 problems".to_string()));
}

#[test]
fn summary_uses_the_count_words() {
    use yaw_core::problems::count_text;

    let mut problems = Problems::default();
    assert_eq!(problems.summary(), count_text(0));

    problems.record(Problem::ThemeNotApplied, FailureKind::Lasting);
    assert_eq!(problems.summary(), count_text(1));

    problems.record(Problem::InternalErrorRecovered, FailureKind::Lasting);
    assert_eq!(problems.len(), 2);
    assert_eq!(problems.summary(), count_text(2));
}
