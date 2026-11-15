#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! The shell's random generator for slideshow shuffles (DESIGN.md §4.1): a smoke check that two
//! generators give varying, different streams. It pins no output and makes no statistical claim.

#[test]
fn generator_produces_varying_keyed_sequences() {
    use std::collections::HashSet;
    use yaw_core::slideshow::Random;
    use yaw_shell::random::ShellRandom;

    let mut first = ShellRandom::new();
    let mut second = ShellRandom::default();
    let a: Vec<u64> = (0..32).map(|_| first.next_u64()).collect();
    let b: Vec<u64> = (0..32).map(|_| second.next_u64()).collect();

    assert!(
        a.iter().collect::<HashSet<_>>().len() > 1,
        "the first stream varies"
    );
    assert!(
        b.iter().collect::<HashSet<_>>().len() > 1,
        "the second stream varies"
    );
    assert_ne!(a, b, "the two generators have different keys");
}
