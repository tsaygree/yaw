#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! The start-with-Windows fake (DESIGN.md §4.1 "Model fakes"): a shared entry, its own call record
//! and its own FIFO one-shot failure script, outside the cross-interface call log.

use yaw_core::fakes::FakeAutostart;
use yaw_core::interfaces::{Autostart, Failure, FailureCause};

#[test]
fn starts_absent_without_calls() {
    let fresh = FakeAutostart::new();
    assert!(!fresh.registered());
    assert!(fresh.calls().is_empty());

    let default = FakeAutostart::default();
    assert!(!default.registered());
    assert!(default.calls().is_empty());
}

#[test]
fn set_updates_the_model_shared_by_clones() {
    let a = FakeAutostart::new();
    let mut b = a.clone();

    assert_eq!(b.set(true), Ok(()));
    assert!(a.registered());
    assert_eq!(a.calls(), vec![true]);

    assert_eq!(b.set(false), Ok(()));
    assert!(!a.registered());

    // Removing an absent entry succeeds.
    assert_eq!(b.set(false), Ok(()));
    assert!(!a.registered());
    assert_eq!(a.calls(), vec![true, false, false]);
}

#[test]
fn put_is_an_unlogged_helper() {
    let fake = FakeAutostart::new();

    fake.put(true);
    assert!(fake.registered());
    assert!(fake.calls().is_empty());

    fake.put(false);
    assert!(!fake.registered());
    assert!(fake.calls().is_empty());
}

#[test]
fn scripted_failures_are_fifo_one_shot_and_keep_the_entry() {
    let mut fake = FakeAutostart::new();
    fake.put(true);
    fake.fail_next(Failure::lasting(FailureCause::AccessDenied));
    fake.fail_next(Failure::short_lived(FailureCause::NotReady));

    assert_eq!(fake.set(false), Err(Failure::lasting(FailureCause::AccessDenied)));
    assert!(fake.registered());

    assert_eq!(fake.set(false), Err(Failure::short_lived(FailureCause::NotReady)));
    assert!(fake.registered());

    assert_eq!(fake.set(false), Ok(()));
    assert!(!fake.registered());

    assert_eq!(fake.calls(), vec![false, false, false]);
}
