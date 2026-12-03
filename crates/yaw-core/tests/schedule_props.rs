#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! Properties of the schedule rules (DESIGN.md §6.1): the next switch is the first future moment the
//! theme changes, fixed zones follow the plain wall-clock periods, and both hold at the limits of the
//! supported time range.
//!
//! Zones are synthetic POSIX TZ strings, so no time-zone database is needed. The wall-clock oracle is
//! independent of the schedule code. Failure persistence is off, so nothing is written next to the
//! sources; a failure message carries the minimal failing input.

use jiff::tz::{Offset, TimeZone};
use jiff::{SignedDuration, Timestamp};
use proptest::test_runner::TestCaseError;
use yaw_core::appearance::Theme;
use yaw_core::config::{Schedule, TimeOfDay};

// ---------------------------------------------------------------------------------------------
// Zones
// ---------------------------------------------------------------------------------------------

/// The nine fixture zones of the deterministic tests, with whether each has a fixed offset.
const ZONES: [(&str, bool); 9] = [
    ("EST5EDT,M3.2.0,M11.1.0", false),
    ("CET-1CEST,M3.5.0,M10.5.0/3", false),
    ("AEST-10AEDT,M10.1.0,M4.1.0/3", false),
    ("<+1030>-10:30<+11>-11,M10.1.0,M4.1.0", false),
    ("<-04>4<-03>,M9.1.6/24,M4.1.6/24", false),
    ("CST5CDT,M3.2.0/0,M11.1.0/1", false),
    ("UTC0", true),
    ("NST3:30NDT,M3.2.0,M11.1.0", false),
    ("<+0545>-5:45", true),
];

/// Indexes of UTC and the fixed +05:45 zone in `ZONES`.
const FIXED_ZONES: [usize; 2] = [6, 8];

/// The range-edge zones of the deterministic tests (daylight saving next to MIN and MAX).
const EDGE_ZONES: [&str; 5] = [
    "STD0DST,J2/2,J200/2",
    "STD0DST,J2/1:59:59,J200/2",
    "STD0DST,J2/1,J200/2",
    "STD0DST,J200/2,J2/2:30",
    "STD0DST,J364/21:30,J365/23",
];

/// All zones of the range-edge property: the fixture zones, the edge zones and the extreme fixed
/// offsets. Returns the zone, its name for messages and whether it has a fixed offset.
fn edge_property_zone(index: usize) -> (TimeZone, String, bool) {
    let fixtures = ZONES.len();
    let edges = fixtures + EDGE_ZONES.len();
    if index < fixtures {
        let (posix, fixed) = ZONES[index];
        (TimeZone::posix(posix).unwrap(), posix.to_string(), fixed)
    } else if index < edges {
        let posix = EDGE_ZONES[index - fixtures];
        (TimeZone::posix(posix).unwrap(), posix.to_string(), false)
    } else if index == edges {
        (TimeZone::fixed(Offset::MIN), "Offset::MIN".to_string(), true)
    } else {
        (TimeZone::fixed(Offset::MAX), "Offset::MAX".to_string(), true)
    }
}

const EDGE_PROPERTY_ZONES: usize = ZONES.len() + EDGE_ZONES.len() + 2;

// ---------------------------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------------------------

const NANOS_PER_SECOND: i64 = 1_000_000_000;
const DAY_SECONDS: i64 = 86_400;
const TWO_DAYS_NANOS: i64 = 2 * DAY_SECONDS * NANOS_PER_SECOND;
const THREE_DAYS_NANOS: i64 = 3 * DAY_SECONDS * NANOS_PER_SECOND;
const MAX_TIME_TO_NEXT: SignedDuration = SignedDuration::from_hours(48);

/// At least 256 cases (more if PROPTEST_CASES asks for it); no failure files.
fn runner() -> proptest::test_runner::TestRunner {
    use proptest::test_runner::{Config, TestRunner};
    let defaults = Config::default();
    let cases = defaults.cases.max(256);
    TestRunner::new(Config {
        cases,
        failure_persistence: None,
        ..defaults
    })
}

/// The time `minutes` after midnight (below 1440).
fn time_of_day(minutes: u16) -> TimeOfDay {
    TimeOfDay::new(
        u8::try_from(minutes / 60).unwrap(),
        u8::try_from(minutes % 60).unwrap(),
    )
    .unwrap()
}

fn schedule(light: u16, dark: u16) -> Schedule {
    Schedule {
        light_start: time_of_day(light),
        dark_start: time_of_day(dark),
    }
}

/// Light and dark start minutes; about one pair in ten is equal.
fn starts_strategy() -> proptest::strategy::BoxedStrategy<(u16, u16)> {
    use proptest::prelude::*;
    prop_oneof![
        9 => (0..1440u16, 0..1440u16),
        1 => (0..1440u16).prop_map(|m| (m, m)),
    ]
    .boxed()
}

fn ts(instant: &str) -> Timestamp {
    instant.parse().unwrap()
}

/// Seconds and nanoseconds of an instant drawn uniformly from 1990-01-01 to 2060-01-01.
fn ordinary_strategy() -> proptest::strategy::BoxedStrategy<(i64, i32)> {
    use proptest::prelude::*;
    let lo = ts("1990-01-01T00:00:00Z").as_second();
    let hi = ts("2060-01-01T00:00:00Z").as_second();
    (lo..hi, 0..1_000_000_000i32).boxed()
}

/// An ordinary instant, or (when `near` is set) one within two days of the zone's first transition
/// after the base instant. A zone without transitions uses the base instant.
fn instant(tz: &TimeZone, near: bool, (second, nanos): (i64, i32), delta: i64) -> Timestamp {
    let base = Timestamp::new(second, nanos).unwrap();
    if !near {
        return base;
    }
    match tz.following(Timestamp::new(second, 0).unwrap()).next() {
        Some(transition) => transition
            .timestamp()
            .checked_add(SignedDuration::from_nanos(delta))
            .unwrap(),
        None => base,
    }
}

/// The independent wall-clock rule for a fixed zone: each theme lasts from its start until the
/// other's, wrapping past midnight; equal starts use the default 07:00 / 19:00.
fn wall_clock_theme(light: u16, dark: u16, time: jiff::civil::Time) -> Theme {
    let (light, dark) = if light == dark {
        (7 * 60, 19 * 60)
    } else {
        (light, dark)
    };
    let civil = |minutes: u16| {
        jiff::civil::Time::new(
            i8::try_from(minutes / 60).unwrap(),
            i8::try_from(minutes % 60).unwrap(),
            0,
            0,
        )
        .unwrap()
    };
    let (light, dark) = (civil(light), civil(dark));
    let is_light = if light < dark {
        light <= time && time < dark
    } else {
        !(dark <= time && time < light)
    };
    if is_light { Theme::Light } else { Theme::Dark }
}

/// P1-P6 at `now` in `tz`, or (when `none_near_max` is set) no next switch within 48 h of MAX.
/// `fraction` picks the instant strictly between now and the next switch for P5.
fn check_switch_invariants(
    s: &Schedule,
    tz: &TimeZone,
    now: Timestamp,
    fraction: u64,
    none_near_max: bool,
) -> Result<(), TestCaseError> {
    use proptest::{prop_assert, prop_assert_eq, prop_assert_ne};
    use yaw_core::schedule::{next_switch, theme_at};

    let zoned = now.to_zoned_datetime(tz.clone());
    let theme = theme_at(s, &zoned);
    let next = next_switch(s, &zoned);
    let Some(switch) = next else {
        prop_assert!(none_near_max, "no next switch from {zoned}");
        prop_assert!(
            now >= Timestamp::MAX.checked_sub(MAX_TIME_TO_NEXT).unwrap(),
            "no next switch from {zoned}, more than 48 h before MAX"
        );
        return Ok(());
    };
    // P1: strictly in the future.
    prop_assert!(switch.at > now, "next {switch:?} not after {zoned}");
    // P2: the theme changes.
    prop_assert_ne!(switch.theme, theme, "next {:?} from {}", switch, zoned);
    // P3: the new theme is on at the switch.
    prop_assert_eq!(
        theme_at(s, &switch.at.to_zoned_datetime(tz.clone())),
        switch.theme,
        "theme at the switch {:?} from {}",
        switch,
        zoned
    );
    // P4: the old theme is still on one nanosecond before.
    let before = switch.at.checked_sub(SignedDuration::from_nanos(1)).unwrap();
    prop_assert_eq!(
        theme_at(s, &before.to_zoned_datetime(tz.clone())),
        theme,
        "theme just before the switch {:?} from {}",
        switch,
        zoned
    );
    let span = switch.at.as_nanosecond() - now.as_nanosecond();
    // P6: at most 48 h ahead in these zones.
    prop_assert!(
        span <= MAX_TIME_TO_NEXT.as_nanos(),
        "next {switch:?} more than 48 h after {zoned}"
    );
    // P5: from any instant strictly in between, the same theme and the same next switch.
    if span >= 2 {
        let offset = 1 + (((span - 1) * i128::from(fraction)) >> 64);
        prop_assert!(0 < offset && offset < span);
        let between = Timestamp::from_nanosecond(now.as_nanosecond() + offset).unwrap();
        let between = between.to_zoned_datetime(tz.clone());
        prop_assert_eq!(
            theme_at(s, &between),
            theme,
            "theme at {} between {} and {:?}",
            between,
            zoned,
            switch
        );
        prop_assert_eq!(
            next_switch(s, &between),
            next,
            "next switch from {} between {} and {:?}",
            between,
            zoned,
            switch
        );
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Properties
// ---------------------------------------------------------------------------------------------

#[test]
fn next_switch_is_first_future_theme_change() {
    use proptest::prelude::*;
    let strategy = (
        0..ZONES.len(),
        starts_strategy(),
        any::<bool>(),
        ordinary_strategy(),
        -TWO_DAYS_NANOS..=TWO_DAYS_NANOS,
        any::<u64>(),
    );
    runner()
        .run(&strategy, |(zone, (light, dark), near, base, delta, fraction)| {
            let tz = TimeZone::posix(ZONES[zone].0).unwrap();
            let now = instant(&tz, near, base, delta);
            check_switch_invariants(&schedule(light, dark), &tz, now, fraction, false)
                .map_err(|e| TestCaseError::fail(format!("zone {}: {e}", ZONES[zone].0)))
        })
        .unwrap();
}

#[test]
fn fixed_zones_match_wall_clock_periods() {
    use proptest::prelude::*;
    let strategy = (
        proptest::sample::select(FIXED_ZONES.to_vec()),
        starts_strategy(),
        ordinary_strategy(),
    );
    runner()
        .run(&strategy, |(zone, (light, dark), (second, nanos))| {
            let tz = TimeZone::posix(ZONES[zone].0).unwrap();
            let now = Timestamp::new(second, nanos).unwrap().to_zoned_datetime(tz);
            // P7.
            prop_assert_eq!(
                yaw_core::schedule::theme_at(&schedule(light, dark), &now),
                wall_clock_theme(light, dark, now.time()),
                "theme at {}",
                now
            );
            Ok(())
        })
        .unwrap();
}

#[test]
fn range_edges_preserve_switch_invariants() {
    use proptest::prelude::*;
    let distance = prop_oneof![
        1 => Just(0i64),
        1 => Just(NANOS_PER_SECOND),
        4 => 0..=THREE_DAYS_NANOS,
    ];
    let strategy = (
        0..EDGE_PROPERTY_ZONES,
        starts_strategy(),
        any::<bool>(),
        distance,
        any::<u64>(),
    );
    runner()
        .run(
            &strategy,
            |(zone, (light, dark), from_min, distance, fraction)| {
                let (tz, name, fixed) = edge_property_zone(zone);
                let distance = SignedDuration::from_nanos(distance);
                let now = if from_min {
                    Timestamp::MIN.checked_add(distance).unwrap()
                } else {
                    Timestamp::MAX.checked_sub(distance).unwrap()
                };
                let s = schedule(light, dark);
                check_switch_invariants(&s, &tz, now, fraction, true)
                    .map_err(|e| TestCaseError::fail(format!("zone {name}: {e}")))?;
                if fixed {
                    // P7 for the fixed zones, extreme offsets included.
                    let zoned = now.to_zoned_datetime(tz);
                    prop_assert_eq!(
                        yaw_core::schedule::theme_at(&s, &zoned),
                        wall_clock_theme(light, dark, zoned.time()),
                        "zone {}: theme at {}",
                        name,
                        zoned
                    );
                }
                Ok(())
            },
        )
        .unwrap();
}
