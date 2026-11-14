#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! The panic-count policy the shell uses around the engine (DESIGN.md §4.5): a panic counts while it is
//! less than ten minutes old, and the third one that counts stops YAW's changes.
//!
//! The new module is imported inside each test. Instants are synthetic UTC timestamps.

use jiff::{SignedDuration, Timestamp};

fn ts(instant: &str) -> Timestamp {
    instant.parse().unwrap()
}

fn t0() -> Timestamp {
    ts("2026-11-14T12:00:00Z")
}

fn plus(at: Timestamp, duration: SignedDuration) -> Timestamp {
    at.checked_add(duration).unwrap()
}

fn secs(seconds: i64) -> SignedDuration {
    SignedDuration::from_secs(seconds)
}

fn mins(minutes: i64) -> SignedDuration {
    SignedDuration::from_mins(minutes)
}

#[test]
fn first_two_recover_third_stops() {
    use yaw_core::recovery::{Panics, Verdict};

    let mut panics = Panics::default();
    assert_eq!(panics.record(t0()), Verdict::Recover);
    assert_eq!(panics.record(plus(t0(), secs(1))), Verdict::Recover);
    assert_eq!(panics.record(plus(t0(), secs(2))), Verdict::Stop);
    // A fourth within the window still has at least the limit.
    assert_eq!(panics.record(plus(t0(), secs(3))), Verdict::Stop);
}

#[test]
fn ten_minute_boundary_is_exclusive() {
    use yaw_core::recovery::{Panics, Verdict};

    // The first panic is exactly ten minutes old at the third: it no longer counts.
    let mut panics = Panics::default();
    assert_eq!(panics.record(t0()), Verdict::Recover);
    assert_eq!(panics.record(plus(t0(), secs(1))), Verdict::Recover);
    assert_eq!(panics.record(plus(t0(), mins(10))), Verdict::Recover);

    // One nanosecond younger, it still counts.
    let mut panics = Panics::default();
    assert_eq!(panics.record(t0()), Verdict::Recover);
    assert_eq!(panics.record(plus(t0(), secs(1))), Verdict::Recover);
    let almost = plus(t0(), mins(10).checked_sub(SignedDuration::from_nanos(1)).unwrap());
    assert_eq!(panics.record(almost), Verdict::Stop);
}

#[test]
fn old_events_leave_window() {
    use yaw_core::recovery::{Panics, Verdict};

    let mut panics = Panics::default();
    assert_eq!(panics.record(t0()), Verdict::Recover);
    assert_eq!(panics.record(plus(t0(), secs(1))), Verdict::Recover);
    assert_eq!(panics.record(plus(t0(), secs(2))), Verdict::Stop);

    // More than ten minutes after every earlier panic, the count starts again.
    let later = plus(t0(), plus_mins_secs(10, 3));
    assert_eq!(panics.record(later), Verdict::Recover);
    assert_eq!(panics.record(plus(later, secs(1))), Verdict::Recover);
    assert_eq!(panics.record(plus(later, secs(2))), Verdict::Stop);
}

fn plus_mins_secs(minutes: i64, seconds: i64) -> SignedDuration {
    mins(minutes).checked_add(secs(seconds)).unwrap()
}

#[test]
fn clock_rollback_keeps_future_events() {
    use yaw_core::recovery::{Panics, Verdict};

    // Two panics recorded before the clock was set back still count.
    let mut panics = Panics::default();
    assert_eq!(panics.record(plus(t0(), mins(5))), Verdict::Recover);
    assert_eq!(panics.record(plus(t0(), mins(6))), Verdict::Recover);
    assert_eq!(panics.record(t0()), Verdict::Stop);
}

#[test]
fn constants_and_stopped_text_are_exact() {
    use yaw_core::recovery::{PANIC_LIMIT, PANIC_WINDOW, STOPPED_TEXT};

    assert_eq!(PANIC_LIMIT, 3);
    assert_eq!(PANIC_WINDOW, SignedDuration::from_mins(10));
    assert_eq!(STOPPED_TEXT, "YAW stopped because of an internal error");
}
