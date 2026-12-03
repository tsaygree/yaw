#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! The schedule rules (DESIGN.md §6.1): which theme is on at a given moment and when it next changes,
//! across midnight, month and year ends, daylight-saving gaps and folds, time-zone changes, equal start
//! times and the limits of the supported time range.
//!
//! Zones are synthetic POSIX TZ strings (the current rules of the regions they are named after), so no
//! time-zone database is needed. Expected instants are written in UTC and parsed independently of the
//! schedule code.

use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};
use yaw_core::appearance::Theme::{self, Dark, Light};
use yaw_core::config::{Schedule, TimeOfDay};

// ---------------------------------------------------------------------------------------------
// Zones
// ---------------------------------------------------------------------------------------------

const US: &str = "EST5EDT,M3.2.0,M11.1.0";
const EU: &str = "CET-1CEST,M3.5.0,M10.5.0/3";
const AU: &str = "AEST-10AEDT,M10.1.0,M4.1.0/3";
const LH: &str = "<+1030>-10:30<+11>-11,M10.1.0,M4.1.0";
const CL: &str = "<-04>4<-03>,M9.1.6/24,M4.1.6/24";
const UTC: &str = "UTC0";

// ---------------------------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------------------------

fn zone(posix: &str) -> TimeZone {
    TimeZone::posix(posix).unwrap()
}

/// A schedule with Light starting at `light` and Dark at `dark`, as (hour, minute).
fn sched(light: (u8, u8), dark: (u8, u8)) -> Schedule {
    Schedule {
        light_start: TimeOfDay::new(light.0, light.1).unwrap(),
        dark_start: TimeOfDay::new(dark.0, dark.1).unwrap(),
    }
}

fn ts(instant: &str) -> Timestamp {
    instant.parse().unwrap()
}

fn at(posix: &str, instant: &str) -> ZonedDateTime {
    ts(instant).to_zoned_datetime(zone(posix))
}

fn theme_at(schedule: &Schedule, now: &ZonedDateTime) -> Theme {
    yaw_core::schedule::theme_at(schedule, now)
}

/// `next_switch` as (instant, theme), for comparison with expected values.
fn next_switch(schedule: &Schedule, now: &ZonedDateTime) -> Option<(Timestamp, Theme)> {
    yaw_core::schedule::next_switch(schedule, now).map(|switch| (switch.at, switch.theme))
}

/// The complete expected switch.
fn switch(instant: &str, theme: Theme) -> Option<yaw_core::schedule::Switch> {
    Some(yaw_core::schedule::Switch {
        at: ts(instant),
        theme,
    })
}

/// Asserts the theme at `now` and the complete next switch.
fn check(schedule: &Schedule, now: &ZonedDateTime, theme: Theme, next: (&str, Theme)) {
    assert_eq!(theme_at(schedule, now), theme, "theme at {now}");
    assert_eq!(
        yaw_core::schedule::next_switch(schedule, now),
        switch(next.0, next.1),
        "next switch from {now}"
    );
}

/// Asserts the theme at `now` and that there is no next switch.
fn check_last(schedule: &Schedule, now: &ZonedDateTime, theme: Theme) {
    assert_eq!(theme_at(schedule, now), theme, "theme at {now}");
    assert_eq!(next_switch(schedule, now), None, "next switch from {now}");
}

/// Asserts the theme at `now` only.
fn check_theme(schedule: &Schedule, now: &ZonedDateTime, theme: Theme) {
    assert_eq!(theme_at(schedule, now), theme, "theme at {now}");
}

// ---------------------------------------------------------------------------------------------
// Periods across midnight, month and year ends
// ---------------------------------------------------------------------------------------------

#[test]
fn dark_period_wraps_midnight_and_year_end() {
    let s = sched((8, 0), (17, 0));
    check(
        &s,
        &at(UTC, "2026-12-31T23:59:59Z"),
        Dark,
        ("2027-01-01T08:00:00Z", Light),
    );
    check_theme(&s, &at(UTC, "2027-01-01T00:00:00Z"), Dark);
    check_theme(&s, &at(UTC, "2027-01-01T07:59:59.999999999Z"), Dark);
    check(
        &s,
        &at(UTC, "2027-01-01T08:00:00Z"),
        Light,
        ("2027-01-01T17:00:00Z", Dark),
    );
    check_theme(&s, &at(UTC, "2027-01-01T16:59:00Z"), Light);
    check(
        &s,
        &at(UTC, "2027-01-01T17:00:00Z"),
        Dark,
        ("2027-01-02T08:00:00Z", Light),
    );
}

#[test]
fn light_period_wraps_midnight_and_month_end() {
    let s = sched((22, 0), (6, 0));
    check(
        &s,
        &at(UTC, "2026-02-28T21:59:00Z"),
        Dark,
        ("2026-02-28T22:00:00Z", Light),
    );
    check(
        &s,
        &at(UTC, "2026-02-28T22:00:00Z"),
        Light,
        ("2026-03-01T06:00:00Z", Dark),
    );
    check_theme(&s, &at(UTC, "2026-03-01T05:59:00Z"), Light);
    check(
        &s,
        &at(UTC, "2026-03-01T06:00:00Z"),
        Dark,
        ("2026-03-01T22:00:00Z", Light),
    );
}

#[test]
fn midnight_start_handles_leap_day() {
    let s = sched((0, 0), (12, 0));
    check(
        &s,
        &at(UTC, "2028-02-28T23:59:59Z"),
        Dark,
        ("2028-02-29T00:00:00Z", Light),
    );
    check(
        &s,
        &at(UTC, "2028-02-29T00:00:00Z"),
        Light,
        ("2028-02-29T12:00:00Z", Dark),
    );
}

#[test]
fn switch_is_inclusive_and_next_is_strict() {
    let s = sched((8, 0), (17, 0));
    // One nanosecond before the start: the old theme, and the switch is that start.
    check(
        &s,
        &at(UTC, "2027-01-01T07:59:59.999999999Z"),
        Dark,
        ("2027-01-01T08:00:00Z", Light),
    );
    // At the start: the new theme is on, and the next switch is strictly later.
    check(
        &s,
        &at(UTC, "2027-01-01T08:00:00Z"),
        Light,
        ("2027-01-01T17:00:00Z", Dark),
    );
}

// ---------------------------------------------------------------------------------------------
// Daylight saving: the clock jumps forward (gaps)
// ---------------------------------------------------------------------------------------------

#[test]
fn us_gap_switches_at_jump() {
    // 2026-03-08: 02:00 EST -> 03:00 EDT at 07:00Z; Light 02:30 is skipped.
    let s = sched((2, 30), (19, 0));
    check(
        &s,
        &at(US, "2026-03-08T06:59:59Z"),
        Dark,
        ("2026-03-08T07:00:00Z", Light),
    );
    check(
        &s,
        &at(US, "2026-03-08T07:00:00Z"),
        Light,
        ("2026-03-08T23:00:00Z", Dark),
    );
    // From the evening before (20:00 EST).
    check(
        &s,
        &at(US, "2026-03-08T01:00:00Z"),
        Dark,
        ("2026-03-08T07:00:00Z", Light),
    );
}

#[test]
fn us_gap_edges_resolve_to_jump() {
    // Light at the gap's start (02:00, skipped) and at the first time after it (03:00): both at 07:00Z.
    for light in [(2, 0), (3, 0)] {
        let s = sched(light, (19, 0));
        check(
            &s,
            &at(US, "2026-03-08T06:00:00Z"),
            Dark,
            ("2026-03-08T07:00:00Z", Light),
        );
    }
}

#[test]
fn coinciding_starts_keep_last_civil_start() {
    // Both starts of 2026-03-08 resolve to the jump at 07:00Z; the later start in civil order applies,
    // the other theme does not show that day, and the next switch is on 2026-03-09.
    let rows = [
        // Both skipped; Dark is later.
        ((2, 15), (2, 45), Dark, "2026-03-09T06:15:00Z", Light),
        // Both skipped; Light is later.
        ((2, 45), (2, 15), Light, "2026-03-09T06:15:00Z", Dark),
        // Skipped Light and Dark at the gap's end.
        ((2, 30), (3, 0), Dark, "2026-03-09T06:30:00Z", Light),
        // Skipped Dark and Light at the gap's end.
        ((3, 0), (2, 30), Light, "2026-03-09T06:30:00Z", Dark),
    ];
    for (light, dark, theme, next_at, next_theme) in rows {
        let s = sched(light, dark);
        for instant in [
            "2026-03-07T08:00:00Z",
            "2026-03-08T06:59:59.999999999Z",
            "2026-03-08T07:00:00Z",
        ] {
            check(&s, &at(US, instant), theme, (next_at, next_theme));
        }
    }
}

#[test]
fn ordinary_schedule_crosses_shortened_night() {
    // From 18:00 EST on 2026-03-07, the night is an hour shorter: Light at 08:00 EDT.
    let s = sched((8, 0), (17, 0));
    check(
        &s,
        &at(US, "2026-03-07T23:00:00Z"),
        Dark,
        ("2026-03-08T12:00:00Z", Light),
    );
}

#[test]
fn eu_gap_switches_at_jump() {
    // 2026-03-29: 02:00 CET -> 03:00 CEST at 01:00Z.
    let s = sched((2, 30), (20, 0));
    check(
        &s,
        &at(EU, "2026-03-29T00:00:00Z"),
        Dark,
        ("2026-03-29T01:00:00Z", Light),
    );
    check(
        &s,
        &at(EU, "2026-03-29T01:00:00Z"),
        Light,
        ("2026-03-29T18:00:00Z", Dark),
    );
}

#[test]
fn southern_gap_switches_at_jump() {
    // 2026-10-04: 02:00 AEST -> 03:00 AEDT at 2026-10-03T16:00Z.
    let s = sched((2, 30), (18, 0));
    check(
        &s,
        &at(AU, "2026-10-03T15:00:00Z"),
        Dark,
        ("2026-10-03T16:00:00Z", Light),
    );
}

#[test]
fn half_hour_gap_switches_at_jump() {
    // 2026-10-04: 02:00 +10:30 -> 02:30 +11 at 2026-10-03T15:30Z.
    let s = sched((2, 15), (18, 0));
    check(
        &s,
        &at(LH, "2026-10-03T14:30:00Z"),
        Dark,
        ("2026-10-03T15:30:00Z", Light),
    );
}

#[test]
fn midnight_gap_switches_at_jump() {
    // Saturday 2026-09-05 24:00 -04 -> Sunday 01:00 -03 at 2026-09-06T04:00Z: midnight does not exist.
    let s = sched((0, 0), (12, 0));
    check(
        &s,
        &at(CL, "2026-09-06T03:00:00Z"),
        Dark,
        ("2026-09-06T04:00:00Z", Light),
    );
}

// ---------------------------------------------------------------------------------------------
// Daylight saving: the clock goes back (folds)
// ---------------------------------------------------------------------------------------------

#[test]
fn us_fold_does_not_undo_or_repeat_dark_start() {
    // 2026-11-01: 02:00 EDT -> 01:00 EST at 06:00Z; Dark 01:30 shows twice.
    let s = sched((8, 0), (1, 30));
    check(
        &s,
        &at(US, "2026-11-01T05:29:59Z"),
        Light,
        ("2026-11-01T05:30:00Z", Dark),
    );
    check(
        &s,
        &at(US, "2026-11-01T05:30:00Z"),
        Dark,
        ("2026-11-01T13:00:00Z", Light),
    );
    // 01:15 EST: the clock shows an earlier time, but Light does not come back.
    check_theme(&s, &at(US, "2026-11-01T06:15:00Z"), Dark);
    // 01:30 EST: the start time again, no second switch.
    check(
        &s,
        &at(US, "2026-11-01T06:30:00Z"),
        Dark,
        ("2026-11-01T13:00:00Z", Light),
    );
}

#[test]
fn us_fold_light_start_uses_first_pass() {
    let s = sched((1, 15), (23, 0));
    check(
        &s,
        &at(US, "2026-11-01T05:00:00Z"),
        Dark,
        ("2026-11-01T05:15:00Z", Light),
    );
    check(
        &s,
        &at(US, "2026-11-01T06:20:00Z"),
        Light,
        ("2026-11-02T04:00:00Z", Dark),
    );
}

#[test]
fn us_fold_both_starts_use_first_pass() {
    let s = sched((1, 0), (1, 30));
    check(
        &s,
        &at(US, "2026-11-01T05:00:00Z"),
        Light,
        ("2026-11-01T05:30:00Z", Dark),
    );
    check(
        &s,
        &at(US, "2026-11-01T05:30:00Z"),
        Dark,
        ("2026-11-02T06:00:00Z", Light),
    );
    // The second pass through 01:00 and 01:30 changes nothing.
    for instant in ["2026-11-01T06:00:00Z", "2026-11-01T06:40:00Z"] {
        check(&s, &at(US, instant), Dark, ("2026-11-02T06:00:00Z", Light));
    }
}

#[test]
fn eu_fold_uses_first_pass() {
    // 2026-10-25: 03:00 CEST -> 02:00 CET at 01:00Z.
    let s = sched((7, 0), (2, 30));
    check(
        &s,
        &at(EU, "2026-10-25T00:00:00Z"),
        Light,
        ("2026-10-25T00:30:00Z", Dark),
    );
    check_theme(&s, &at(EU, "2026-10-25T01:15:00Z"), Dark);
    check(
        &s,
        &at(EU, "2026-10-25T01:30:00Z"),
        Dark,
        ("2026-10-25T06:00:00Z", Light),
    );
}

#[test]
fn southern_fold_uses_first_pass() {
    // 2026-04-05: 03:00 AEDT -> 02:00 AEST at 2026-04-04T16:00Z.
    let s = sched((6, 0), (2, 30));
    check_theme(&s, &at(AU, "2026-04-04T15:45:00Z"), Dark);
    for instant in ["2026-04-04T16:30:00Z", "2026-04-04T16:40:00Z"] {
        check(&s, &at(AU, instant), Dark, ("2026-04-04T20:00:00Z", Light));
    }
}

#[test]
fn half_hour_fold_uses_first_pass() {
    // 2026-04-05: 02:00 +11 -> 01:30 +10:30 at 2026-04-04T15:00Z.
    let s = sched((6, 0), (1, 45));
    check(
        &s,
        &at(LH, "2026-04-04T14:00:00Z"),
        Light,
        ("2026-04-04T14:45:00Z", Dark),
    );
    for instant in ["2026-04-04T15:10:00Z", "2026-04-04T15:15:00Z"] {
        check(&s, &at(LH, instant), Dark, ("2026-04-04T19:30:00Z", Light));
    }
}

// ---------------------------------------------------------------------------------------------
// Time-zone changes and equal start times
// ---------------------------------------------------------------------------------------------

#[test]
fn zone_change_recomputes_same_instant() {
    let s = sched((8, 0), (17, 0));
    let instant = "2026-06-15T20:00:00Z";
    // 22:00 CEST.
    check(&s, &at(EU, instant), Dark, ("2026-06-16T06:00:00Z", Light));
    // 16:00 EDT.
    check(&s, &at(US, instant), Light, ("2026-06-15T21:00:00Z", Dark));
}

#[test]
fn equal_times_use_default_schedule() {
    let s = sched((9, 0), (9, 0));
    check(
        &s,
        &at(UTC, "2026-06-15T12:00:00Z"),
        Light,
        ("2026-06-15T19:00:00Z", Dark),
    );
    check(
        &s,
        &at(UTC, "2026-06-15T20:00:00Z"),
        Dark,
        ("2026-06-16T07:00:00Z", Light),
    );
    let default = Schedule::default();
    for instant in [
        "2026-06-15T00:00:00Z",
        "2026-06-15T06:59:59.999999999Z",
        "2026-06-15T07:00:00Z",
        "2026-06-15T12:00:00Z",
        "2026-06-15T18:59:59.999999999Z",
        "2026-06-15T19:00:00Z",
        "2026-06-15T23:59:00Z",
    ] {
        let now = at(UTC, instant);
        assert_eq!(theme_at(&s, &now), theme_at(&default, &now), "theme at {now}");
        assert_eq!(
            yaw_core::schedule::next_switch(&s, &now),
            yaw_core::schedule::next_switch(&default, &now),
            "next switch from {now}"
        );
    }
}

// ---------------------------------------------------------------------------------------------
// The limits of the supported time range
// ---------------------------------------------------------------------------------------------

#[test]
fn timestamp_limits_are_safe() {
    let s = sched((8, 0), (17, 0));
    // The -9999-01-01 starts read below MIN and count as reached at MIN.
    check(
        &s,
        &Timestamp::MIN.to_zoned_datetime(zone(UTC)),
        Dark,
        ("-009999-01-02T08:00:00Z", Light),
    );
    check_last(&s, &Timestamp::MAX.to_zoned_datetime(zone(UTC)), Dark);
    check_last(&s, &Timestamp::MAX.to_zoned_datetime(zone(US)), Dark);
    check_last(&s, &Timestamp::MAX.to_zoned_datetime(zone(LH)), Light);
}

#[test]
fn gap_after_min_keeps_representable_jump() {
    // The clock jumps 02:00 -> 03:00 on January 2 at MIN + 1 s; Light 02:30 switches at that jump.
    let tz = "STD0DST,J2/2,J200/2";
    let s = sched((2, 30), (19, 0));
    check(
        &s,
        &Timestamp::MIN.to_zoned_datetime(zone(tz)),
        Dark,
        ("-009999-01-02T02:00:00Z", Light),
    );
    check(
        &s,
        &at(tz, "-009999-01-02T02:00:00Z"),
        Light,
        ("-009999-01-02T18:00:00Z", Dark),
    );
}

#[test]
fn gap_at_min_is_already_applied() {
    // The jump is exactly at MIN, so Light 02:30 was skipped by it and is on at MIN.
    let tz = "STD0DST,J2/1:59:59,J200/2";
    let s = sched((2, 30), (19, 0));
    check(
        &s,
        &Timestamp::MIN.to_zoned_datetime(zone(tz)),
        Light,
        ("-009999-01-02T18:00:00Z", Dark),
    );
}

#[test]
fn gap_before_min_is_already_applied() {
    // The jump is an hour before MIN.
    let tz = "STD0DST,J2/1,J200/2";
    let s = sched((2, 30), (19, 0));
    check(
        &s,
        &Timestamp::MIN.to_zoned_datetime(zone(tz)),
        Light,
        ("-009999-01-02T18:00:00Z", Dark),
    );
}

#[test]
fn fold_before_min_does_not_repeat_in_range() {
    // On January 2 the clock goes back 02:30 +01 -> 01:30 +00 before MIN. The first 02:00 is before MIN
    // and counts as MIN; the second 02:00 (inside the range) does not switch again.
    let tz = "STD0DST,J200/2,J2/2:30";
    let s = sched((8, 0), (2, 0));
    check(
        &s,
        &Timestamp::MIN.to_zoned_datetime(zone(tz)),
        Dark,
        ("-009999-01-02T08:00:00Z", Light),
    );
    check(
        &s,
        &at(tz, "-009999-01-02T02:00:00Z"),
        Dark,
        ("-009999-01-02T08:00:00Z", Light),
    );
}

#[test]
fn gap_near_max_keeps_last_representable_switch() {
    // The clock jumps 21:30 -> 22:30 on 9999-12-30; Light 22:00 switches at the jump. The 9999-12-31
    // 07:00 start is after MAX.
    let tz = "STD0DST,J364/21:30,J365/23";
    let s = sched((22, 0), (7, 0));
    check(
        &s,
        &at(tz, "9999-12-30T21:00:00Z"),
        Dark,
        ("9999-12-30T21:30:00Z", Light),
    );
    check_last(&s, &at(tz, "9999-12-30T21:30:00Z"), Light);
    check_last(&s, &Timestamp::MAX.to_zoned_datetime(zone(tz)), Light);
}
