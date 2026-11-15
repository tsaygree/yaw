#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(windows)]

//! The system clock of the engine thread (DESIGN.md §4.2): the local time in the zone Windows
//! reports, read through jiff's system zone with its bundled zone data. The test compares with
//! whatever zone this machine has; it pins no zone, offset or Windows version.

#[test]
fn system_clock_uses_available_system_zone() {
    use jiff::Timestamp;
    use jiff::tz::{self, TimeZone};
    use yaw_shell::engine_thread::{Clock, SystemClock};

    tz::reset_system_time_zone_cache();
    let system = TimeZone::try_system().expect("Windows reports a time zone jiff can use");

    let mut clock: SystemClock = Default::default();
    let before = Timestamp::now();
    let now = clock.now();
    let after = Timestamp::now();
    assert_eq!(now.time_zone(), &system, "the clock uses the system zone");
    assert!(
        before <= now.timestamp() && now.timestamp() <= after,
        "the clock reads the current time"
    );

    clock.zone_changed();
    let again = clock.now();
    assert_eq!(
        again.time_zone(),
        &TimeZone::try_system().expect("the system zone is still available"),
        "after a reset the zone is looked up again"
    );
}
