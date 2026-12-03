#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! The manual control rules (DESIGN.md §6.4): "Switch to Light/Dark now", "Back to schedule", the three
//! pause kinds and resume, each end worked out as a rule from stored values, and what the engine applies
//! while paused.
//!
//! Zones are synthetic POSIX TZ strings, so no time-zone database is needed. Expected instants are written
//! in UTC and parsed independently of the code under test. The new module's symbols are imported inside
//! each test.

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp, ZonedDateTime};
use yaw_core::appearance::Theme::{self, Dark, Light};
use yaw_core::config::{Schedule, TimeOfDay};
use yaw_core::state::{ManualSwitch, Pause};

// ---------------------------------------------------------------------------------------------
// Zones
// ---------------------------------------------------------------------------------------------

const UTC: &str = "UTC0";
const EU: &str = "CET-1CEST,M3.5.0,M10.5.0/3";
const US: &str = "EST5EDT,M3.2.0,M11.1.0";

// ---------------------------------------------------------------------------------------------
// Helpers (existing APIs only)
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

/// S: Light 08:00, Dark 17:00.
fn s() -> Schedule {
    sched((8, 0), (17, 0))
}

/// S3: Light 11:00, Dark 09:00.
fn s3() -> Schedule {
    sched((11, 0), (9, 0))
}

/// S5: Light 08:00, Dark 21:00.
fn s5() -> Schedule {
    sched((8, 0), (21, 0))
}

/// S6: Light 20:15, Dark 17:00.
fn s6() -> Schedule {
    sched((20, 15), (17, 0))
}

fn ts(instant: &str) -> Timestamp {
    instant.parse().unwrap()
}

fn at(posix: &str, instant: &str) -> ZonedDateTime {
    ts(instant).to_zoned_datetime(zone(posix))
}

/// An instant on 2026-11-13 in UTC, as "HH:MM" or "HH:MM:SS".
fn day(time: &str) -> Timestamp {
    ts(&format!("2026-11-13T{time}Z"))
}

/// The moment `time` on 2026-11-13, in UTC.
fn utc(time: &str) -> ZonedDateTime {
    day(time).to_zoned_datetime(zone(UTC))
}

fn max_in(posix: &str) -> ZonedDateTime {
    Timestamp::MAX.to_zoned_datetime(zone(posix))
}

fn manual(theme: Theme, since: Timestamp) -> ManualSwitch {
    ManualSwitch { theme, since }
}

fn ns(since: Timestamp) -> Pause {
    Pause::NextSwitch { since }
}

fn timed(until: Timestamp) -> Pause {
    Pause::Timed { until }
}

// ---------------------------------------------------------------------------------------------
// Manual switch
// ---------------------------------------------------------------------------------------------

#[test]
fn switch_now_lasts_until_the_next_scheduled_switch() {
    use yaw_core::manual_control::{Action, Apply, Control, InEffect, Outcome, control_at, handle};

    let stored = manual(Dark, day("10:00"));
    assert_eq!(
        handle(Action::SwitchNow(Dark), &s(), None, None, &utc("10:00")),
        Outcome {
            manual_switch: Some(stored),
            pause: None,
            apply: Apply::Recheck,
        }
    );
    assert_eq!(
        control_at(&s(), Some(stored), None, &utc("16:59:59")),
        Control {
            theme: Dark,
            manual_switch: Some(InEffect {
                rule: stored,
                until: Some(day("17:00")),
            }),
            pause: None,
        }
    );
    assert_eq!(
        control_at(&s(), Some(stored), None, &utc("17:00")),
        Control {
            theme: Dark,
            manual_switch: None,
            pause: None,
        }
    );
    assert_eq!(
        control_at(&s(), Some(stored), None, &at(UTC, "2026-11-14T08:00Z")),
        Control {
            theme: Light,
            manual_switch: None,
            pause: None,
        }
    );
}

#[test]
fn a_manual_switch_wraps_overnight() {
    use yaw_core::manual_control::{Action, Apply, Control, InEffect, Outcome, control_at, handle};

    let stored = manual(Light, day("20:00"));
    assert_eq!(
        handle(Action::SwitchNow(Light), &s(), None, None, &utc("20:00")),
        Outcome {
            manual_switch: Some(stored),
            pause: None,
            apply: Apply::Recheck,
        }
    );
    assert_eq!(
        control_at(&s(), Some(stored), None, &at(UTC, "2026-11-14T07:59:59Z")),
        Control {
            theme: Light,
            manual_switch: Some(InEffect {
                rule: stored,
                until: Some(ts("2026-11-14T08:00Z")),
            }),
            pause: None,
        }
    );
    assert_eq!(
        control_at(&s(), Some(stored), None, &at(UTC, "2026-11-14T08:00Z")),
        Control {
            theme: Light,
            manual_switch: None,
            pause: None,
        }
    );
}

#[test]
fn switching_to_the_scheduled_theme_stores_nothing() {
    use yaw_core::manual_control::{Action, Apply, Outcome, handle};

    let nothing = Outcome {
        manual_switch: None,
        pause: None,
        apply: Apply::Recheck,
    };
    assert_eq!(
        handle(Action::SwitchNow(Dark), &s(), None, None, &utc("20:00")),
        nothing
    );
    assert_eq!(
        handle(
            Action::SwitchNow(Dark),
            &s(),
            Some(manual(Light, day("19:00"))),
            None,
            &utc("20:00")
        ),
        nothing
    );
}

#[test]
fn back_to_schedule_clears_a_manual_switch() {
    use yaw_core::manual_control::{Action, Apply, Control, Outcome, control_at, handle};

    let nothing = Outcome {
        manual_switch: None,
        pause: None,
        apply: Apply::Recheck,
    };
    let with_switch = handle(
        Action::BackToSchedule,
        &s(),
        Some(manual(Light, day("20:00"))),
        None,
        &utc("21:00"),
    );
    assert_eq!(with_switch, nothing);
    assert_eq!(
        handle(Action::BackToSchedule, &s(), None, None, &utc("21:00")),
        nothing
    );
    assert_eq!(
        control_at(&s(), with_switch.manual_switch, with_switch.pause, &utc("21:00")),
        Control {
            theme: Dark,
            manual_switch: None,
            pause: None,
        }
    );
}

#[test]
fn a_schedule_edit_moves_the_end_of_a_manual_switch() {
    use yaw_core::manual_control::{Control, InEffect, control_at};

    let dark = manual(Dark, day("10:00"));
    assert_eq!(
        control_at(&s(), Some(dark), None, &utc("11:00")),
        Control {
            theme: Dark,
            manual_switch: Some(InEffect {
                rule: dark,
                until: Some(day("17:00")),
            }),
            pause: None,
        }
    );
    assert_eq!(
        control_at(&s3(), Some(dark), None, &utc("10:30")),
        Control {
            theme: Dark,
            manual_switch: Some(InEffect {
                rule: dark,
                until: Some(day("11:00")),
            }),
            pause: None,
        }
    );
    assert_eq!(
        control_at(&s3(), Some(dark), None, &utc("11:00")),
        Control {
            theme: Light,
            manual_switch: None,
            pause: None,
        }
    );

    let light = manual(Light, day("20:00"));
    assert_eq!(
        control_at(&s5(), Some(light), None, &utc("20:30")),
        Control {
            theme: Light,
            manual_switch: Some(InEffect {
                rule: light,
                until: Some(day("21:00")),
            }),
            pause: None,
        }
    );
    assert_eq!(
        control_at(&s5(), Some(light), None, &utc("21:00")),
        Control {
            theme: Dark,
            manual_switch: None,
            pause: None,
        }
    );
}

#[test]
fn a_schedule_edit_with_a_switch_after_the_manual_switch_ends_it() {
    use yaw_core::manual_control::{Control, control_at};

    assert_eq!(
        control_at(&s6(), Some(manual(Light, day("20:00"))), None, &utc("20:30")),
        Control {
            theme: Light,
            manual_switch: None,
            pause: None,
        }
    );
}

#[test]
fn a_time_zone_change_moves_the_end_of_a_manual_switch() {
    use yaw_core::manual_control::{Control, InEffect, control_at};

    let stored = manual(Light, day("19:00"));
    assert_eq!(
        control_at(&s(), Some(stored), None, &at(EU, "2026-11-13T22:00Z")),
        Control {
            theme: Light,
            manual_switch: Some(InEffect {
                rule: stored,
                until: Some(ts("2026-11-14T07:00Z")),
            }),
            pause: None,
        }
    );
    assert_eq!(
        control_at(&s(), Some(stored), None, &at(US, "2026-11-13T21:00Z")),
        Control {
            theme: Light,
            manual_switch: Some(InEffect {
                rule: stored,
                until: Some(ts("2026-11-13T22:00Z")),
            }),
            pause: None,
        }
    );
    assert_eq!(
        control_at(&s(), Some(stored), None, &at(US, "2026-11-13T22:00Z")),
        Control {
            theme: Dark,
            manual_switch: None,
            pause: None,
        }
    );
}

#[test]
fn an_ended_manual_switch_is_dropped_after_sleep() {
    use yaw_core::manual_control::{Control, control_at};

    assert_eq!(
        control_at(
            &s(),
            Some(manual(Light, day("20:00"))),
            None,
            &at(UTC, "2026-11-15T20:00Z")
        ),
        Control {
            theme: Dark,
            manual_switch: None,
            pause: None,
        }
    );
}

#[test]
fn a_manual_switch_after_now_lasts_until_its_end() {
    use yaw_core::manual_control::{Control, InEffect, control_at};

    let stored = manual(Light, day("20:00"));
    assert_eq!(
        control_at(&s(), Some(stored), None, &utc("19:00")),
        Control {
            theme: Light,
            manual_switch: Some(InEffect {
                rule: stored,
                until: Some(ts("2026-11-14T08:00Z")),
            }),
            pause: None,
        }
    );
}

// ---------------------------------------------------------------------------------------------
// Pause
// ---------------------------------------------------------------------------------------------

#[test]
fn pause_for_one_hour_ends_one_hour_later() {
    use yaw_core::manual_control::{
        Action, Apply, Control, InEffect, Outcome, PauseKind, control_at, handle,
    };

    let stored = timed(day("21:00"));
    assert_eq!(
        handle(Action::Pause(PauseKind::OneHour), &s(), None, None, &utc("20:00")),
        Outcome {
            manual_switch: None,
            pause: Some(stored),
            apply: Apply::Nothing,
        }
    );
    assert_eq!(
        control_at(&s(), None, Some(stored), &utc("20:59:59")),
        Control {
            theme: Dark,
            manual_switch: None,
            pause: Some(InEffect {
                rule: stored,
                until: Some(day("21:00")),
            }),
        }
    );
    assert_eq!(
        control_at(&s(), None, Some(stored), &utc("21:00")),
        Control {
            theme: Dark,
            manual_switch: None,
            pause: None,
        }
    );
}

#[test]
fn pause_for_one_hour_ignores_schedule_and_zone_changes() {
    use yaw_core::manual_control::{Control, InEffect, control_at};

    let stored = timed(day("21:00"));
    let cases = [
        (s5(), UTC, Light),
        (s6(), UTC, Light),
        (s(), EU, Dark),
        (s(), US, Light),
    ];
    for (schedule, posix, theme) in cases {
        assert_eq!(
            control_at(&schedule, None, Some(stored), &at(posix, "2026-11-13T20:30Z")),
            Control {
                theme,
                manual_switch: None,
                pause: Some(InEffect {
                    rule: stored,
                    until: Some(day("21:00")),
                }),
            },
            "{schedule:?} in {posix}"
        );
    }
}

#[test]
fn pause_for_one_hour_is_elapsed_time() {
    use yaw_core::manual_control::{Action, Apply, Outcome, PauseKind, handle};

    assert_eq!(
        handle(
            Action::Pause(PauseKind::OneHour),
            &s(),
            None,
            None,
            &at(US, "2026-11-01T05:30Z")
        ),
        Outcome {
            manual_switch: None,
            pause: Some(timed(ts("2026-11-01T06:30Z"))),
            apply: Apply::Nothing,
        }
    );
}

#[test]
fn pause_for_one_hour_saturates_at_the_end_of_time() {
    use yaw_core::manual_control::{Action, Apply, Outcome, PauseKind, control_at, handle};

    let now = Timestamp::MAX
        .checked_sub(SignedDuration::from_mins(30))
        .unwrap()
        .to_zoned_datetime(zone(UTC));
    let outcome = handle(Action::Pause(PauseKind::OneHour), &s(), None, None, &now);
    assert_eq!(
        outcome,
        Outcome {
            manual_switch: None,
            pause: Some(timed(Timestamp::MAX)),
            apply: Apply::Nothing,
        }
    );
    assert_eq!(control_at(&s(), None, outcome.pause, &max_in(UTC)).pause, None);
}

#[test]
fn pause_until_the_next_switch_ends_at_the_next_scheduled_switch() {
    use yaw_core::manual_control::{
        Action, Apply, Control, InEffect, Outcome, PauseKind, control_at, handle,
    };

    let stored = ns(day("20:00"));
    assert_eq!(
        handle(
            Action::Pause(PauseKind::NextSwitch),
            &s(),
            None,
            None,
            &utc("20:00")
        ),
        Outcome {
            manual_switch: None,
            pause: Some(stored),
            apply: Apply::Nothing,
        }
    );
    assert_eq!(
        control_at(&s(), None, Some(stored), &at(UTC, "2026-11-14T07:59:59Z")),
        Control {
            theme: Dark,
            manual_switch: None,
            pause: Some(InEffect {
                rule: stored,
                until: Some(ts("2026-11-14T08:00Z")),
            }),
        }
    );
    assert_eq!(
        control_at(&s(), None, Some(stored), &at(UTC, "2026-11-14T08:00Z")),
        Control {
            theme: Light,
            manual_switch: None,
            pause: None,
        }
    );
}

#[test]
fn a_schedule_edit_during_a_pause_until_the_next_switch_moves_its_end() {
    use yaw_core::manual_control::{Control, InEffect, control_at};

    let stored = ns(day("20:00"));
    assert_eq!(
        control_at(&s(), None, Some(stored), &utc("20:00")),
        Control {
            theme: Dark,
            manual_switch: None,
            pause: Some(InEffect {
                rule: stored,
                until: Some(ts("2026-11-14T08:00Z")),
            }),
        }
    );
    assert_eq!(
        control_at(
            &sched((10, 0), (17, 0)),
            None,
            Some(stored),
            &at(UTC, "2026-11-14T09:00Z")
        ),
        Control {
            theme: Dark,
            manual_switch: None,
            pause: Some(InEffect {
                rule: stored,
                until: Some(ts("2026-11-14T10:00Z")),
            }),
        }
    );
    assert_eq!(
        control_at(
            &sched((6, 0), (17, 0)),
            None,
            Some(stored),
            &at(UTC, "2026-11-14T06:00Z")
        ),
        Control {
            theme: Light,
            manual_switch: None,
            pause: None,
        }
    );
    assert_eq!(
        control_at(&s5(), None, Some(stored), &utc("20:30")),
        Control {
            theme: Light,
            manual_switch: None,
            pause: Some(InEffect {
                rule: stored,
                until: Some(day("21:00")),
            }),
        }
    );
}

#[test]
fn a_schedule_edit_with_a_switch_after_the_pause_ends_it_at_once() {
    use yaw_core::manual_control::{Control, control_at};

    assert_eq!(
        control_at(&s6(), None, Some(ns(day("20:00"))), &utc("20:30")),
        Control {
            theme: Light,
            manual_switch: None,
            pause: None,
        }
    );
}

#[test]
fn a_time_zone_change_moves_the_end_of_a_pause_until_the_next_switch() {
    use yaw_core::manual_control::{Control, InEffect, control_at};

    let stored = ns(day("19:00"));
    assert_eq!(
        control_at(&s(), None, Some(stored), &at(EU, "2026-11-13T22:00Z")),
        Control {
            theme: Dark,
            manual_switch: None,
            pause: Some(InEffect {
                rule: stored,
                until: Some(ts("2026-11-14T07:00Z")),
            }),
        }
    );
    assert_eq!(
        control_at(&s(), None, Some(stored), &at(US, "2026-11-13T21:00Z")),
        Control {
            theme: Light,
            manual_switch: None,
            pause: Some(InEffect {
                rule: stored,
                until: Some(ts("2026-11-13T22:00Z")),
            }),
        }
    );
    assert_eq!(
        control_at(&s(), None, Some(stored), &at(US, "2026-11-13T22:00Z")),
        Control {
            theme: Dark,
            manual_switch: None,
            pause: None,
        }
    );
}

#[test]
fn a_pause_until_the_next_switch_ends_at_a_skipped_start() {
    use yaw_core::manual_control::{Control, InEffect, control_at};

    let schedule = sched((2, 30), (20, 0));
    let stored = ns(ts("2026-03-08T05:00Z"));
    assert_eq!(
        control_at(&schedule, None, Some(stored), &at(US, "2026-03-08T06:59:59Z")),
        Control {
            theme: Dark,
            manual_switch: None,
            pause: Some(InEffect {
                rule: stored,
                until: Some(ts("2026-03-08T07:00Z")),
            }),
        }
    );
    assert_eq!(
        control_at(&schedule, None, Some(stored), &at(US, "2026-03-08T07:00Z")),
        Control {
            theme: Light,
            manual_switch: None,
            pause: None,
        }
    );
}

#[test]
fn a_pause_until_the_next_switch_with_no_switch_left_never_ends() {
    use yaw_core::manual_control::{Control, InEffect, control_at};

    let stored = ns(Timestamp::MAX);
    assert_eq!(
        control_at(&s(), None, Some(stored), &max_in(UTC)),
        Control {
            theme: Dark,
            manual_switch: None,
            pause: Some(InEffect {
                rule: stored,
                until: None,
            }),
        }
    );
}

#[test]
fn pause_until_resumed_never_ends() {
    use yaw_core::manual_control::{
        Action, Apply, Control, InEffect, Outcome, PauseKind, control_at, handle,
    };

    assert_eq!(
        handle(
            Action::Pause(PauseKind::UntilResumed),
            &s(),
            None,
            None,
            &utc("20:00")
        ),
        Outcome {
            manual_switch: None,
            pause: Some(Pause::UntilResumed),
            apply: Apply::Nothing,
        }
    );
    let cases = [
        (s(), at(UTC, "2027-11-13T20:00Z"), Dark),
        (s6(), at(UTC, "2026-11-13T20:30Z"), Light),
        (s(), at(US, "2026-11-13T20:30Z"), Light),
        (s(), max_in(UTC), Dark),
    ];
    for (schedule, now, theme) in cases {
        assert_eq!(
            control_at(&schedule, None, Some(Pause::UntilResumed), &now),
            Control {
                theme,
                manual_switch: None,
                pause: Some(InEffect {
                    rule: Pause::UntilResumed,
                    until: None,
                }),
            },
            "{schedule:?} at {now}"
        );
    }
}

#[test]
fn resume_ends_every_pause_kind() {
    use yaw_core::manual_control::{Action, Apply, Outcome, handle};

    let stored = manual(Light, day("20:00"));
    let pauses = [
        Some(timed(day("21:00"))),
        Some(ns(day("20:00"))),
        Some(Pause::UntilResumed),
        None,
    ];
    for pause in pauses {
        assert_eq!(
            handle(Action::Resume, &s(), Some(stored), pause, &utc("20:30")),
            Outcome {
                manual_switch: Some(stored),
                pause: None,
                apply: Apply::Recheck,
            },
            "{pause:?}"
        );
    }
}

#[test]
fn pausing_again_replaces_the_pause() {
    use yaw_core::manual_control::{Action, Apply, Outcome, PauseKind, handle};

    assert_eq!(
        handle(
            Action::Pause(PauseKind::UntilResumed),
            &s(),
            None,
            Some(timed(day("21:00"))),
            &utc("20:30")
        ),
        Outcome {
            manual_switch: None,
            pause: Some(Pause::UntilResumed),
            apply: Apply::Nothing,
        }
    );
}

#[test]
fn an_ended_pause_is_dropped() {
    use yaw_core::manual_control::{Control, control_at};

    assert_eq!(
        control_at(&s(), None, Some(timed(day("20:00"))), &utc("20:30")),
        Control {
            theme: Dark,
            manual_switch: None,
            pause: None,
        }
    );
}

#[test]
fn pause_for_one_hour_at_the_end_of_time_has_already_ended() {
    use yaw_core::manual_control::{Action, Apply, Outcome, PauseKind, handle};

    assert_eq!(
        handle(Action::Pause(PauseKind::OneHour), &s(), None, None, &max_in(UTC)),
        Outcome {
            manual_switch: None,
            pause: None,
            apply: Apply::Recheck,
        }
    );
}

// ---------------------------------------------------------------------------------------------
// Commands while paused
// ---------------------------------------------------------------------------------------------

#[test]
fn switch_now_while_paused_applies_the_theme_once() {
    use yaw_core::manual_control::{Action, Apply, Outcome, handle};

    assert_eq!(
        handle(
            Action::SwitchNow(Light),
            &s(),
            None,
            Some(Pause::UntilResumed),
            &utc("20:10")
        ),
        Outcome {
            manual_switch: Some(manual(Light, day("20:10"))),
            pause: Some(Pause::UntilResumed),
            apply: Apply::Once(Light),
        }
    );
}

#[test]
fn switching_to_the_scheduled_theme_while_paused_applies_it_once() {
    use yaw_core::manual_control::{Action, Apply, Outcome, handle};

    for current in [None, Some(manual(Light, day("20:00")))] {
        assert_eq!(
            handle(
                Action::SwitchNow(Dark),
                &s(),
                current,
                Some(Pause::UntilResumed),
                &utc("20:10")
            ),
            Outcome {
                manual_switch: None,
                pause: Some(Pause::UntilResumed),
                apply: Apply::Once(Dark),
            },
            "{current:?}"
        );
    }
}

#[test]
fn back_to_schedule_while_paused_applies_the_scheduled_theme_once() {
    use yaw_core::manual_control::{Action, Apply, Outcome, handle};

    assert_eq!(
        handle(
            Action::BackToSchedule,
            &s(),
            Some(manual(Light, day("20:00"))),
            Some(Pause::UntilResumed),
            &utc("20:10")
        ),
        Outcome {
            manual_switch: None,
            pause: Some(Pause::UntilResumed),
            apply: Apply::Once(Dark),
        }
    );
}

#[test]
fn a_switch_made_while_paused_lasts_after_resume() {
    use yaw_core::manual_control::{Action, Apply, Control, InEffect, Outcome, control_at, handle};

    let switched = handle(
        Action::SwitchNow(Light),
        &s(),
        None,
        Some(Pause::UntilResumed),
        &utc("20:10"),
    );
    let stored = manual(Light, day("20:10"));
    assert_eq!(switched.manual_switch, Some(stored));
    assert_eq!(switched.pause, Some(Pause::UntilResumed));

    // Resumed before the switch's own end: the switch stays, with its original anchor.
    let resumed = handle(
        Action::Resume,
        &s(),
        switched.manual_switch,
        switched.pause,
        &utc("21:00"),
    );
    assert_eq!(
        resumed,
        Outcome {
            manual_switch: Some(stored),
            pause: None,
            apply: Apply::Recheck,
        }
    );
    assert_eq!(
        control_at(&s(), resumed.manual_switch, resumed.pause, &utc("21:00")),
        Control {
            theme: Light,
            manual_switch: Some(InEffect {
                rule: stored,
                until: Some(ts("2026-11-14T08:00Z")),
            }),
            pause: None,
        }
    );

    // Still paused at the switch's own end: the switch ends, the pause stays.
    let morning = at(UTC, "2026-11-14T08:00Z");
    assert_eq!(
        control_at(&s(), Some(stored), Some(Pause::UntilResumed), &morning),
        Control {
            theme: Light,
            manual_switch: None,
            pause: Some(InEffect {
                rule: Pause::UntilResumed,
                until: None,
            }),
        }
    );
    assert_eq!(
        handle(
            Action::Resume,
            &s(),
            Some(stored),
            Some(Pause::UntilResumed),
            &morning
        ),
        Outcome {
            manual_switch: None,
            pause: None,
            apply: Apply::Recheck,
        }
    );
}

#[test]
fn commands_drop_ended_rules_first() {
    use yaw_core::manual_control::{Action, Apply, Outcome, PauseKind, handle};

    assert_eq!(
        handle(
            Action::SwitchNow(Light),
            &s(),
            None,
            Some(timed(day("20:00"))),
            &utc("20:30")
        ),
        Outcome {
            manual_switch: Some(manual(Light, day("20:30"))),
            pause: None,
            apply: Apply::Recheck,
        }
    );
    assert_eq!(
        handle(
            Action::Pause(PauseKind::OneHour),
            &s(),
            Some(manual(Light, ts("2026-11-12T20:00Z"))),
            None,
            &utc("20:30")
        ),
        Outcome {
            manual_switch: None,
            pause: Some(timed(ts("2026-11-13T21:30Z"))),
            apply: Apply::Nothing,
        }
    );
}

// ---------------------------------------------------------------------------------------------
// Coexistence
// ---------------------------------------------------------------------------------------------

#[test]
fn pausing_keeps_a_manual_switch() {
    use yaw_core::manual_control::{
        Action, Apply, Control, InEffect, Outcome, PauseKind, control_at, handle,
    };

    let stored = manual(Light, day("20:00"));
    let outcome = handle(
        Action::Pause(PauseKind::NextSwitch),
        &s(),
        Some(stored),
        None,
        &utc("20:05"),
    );
    let pause = ns(day("20:05"));
    assert_eq!(
        outcome,
        Outcome {
            manual_switch: Some(stored),
            pause: Some(pause),
            apply: Apply::Nothing,
        }
    );
    assert_eq!(
        control_at(
            &s(),
            outcome.manual_switch,
            outcome.pause,
            &at(UTC, "2026-11-14T07:00Z")
        ),
        Control {
            theme: Light,
            manual_switch: Some(InEffect {
                rule: stored,
                until: Some(ts("2026-11-14T08:00Z")),
            }),
            pause: Some(InEffect {
                rule: pause,
                until: Some(ts("2026-11-14T08:00Z")),
            }),
        }
    );
    assert_eq!(
        control_at(
            &s(),
            outcome.manual_switch,
            outcome.pause,
            &at(UTC, "2026-11-14T08:00Z")
        ),
        Control {
            theme: Light,
            manual_switch: None,
            pause: None,
        }
    );
}
