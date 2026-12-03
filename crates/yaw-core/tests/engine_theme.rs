#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! The engine's theme and timing (DESIGN.md §4.2, §6.2, §6.4): the scheduled switch, a switch missed
//! during sleep, the user's own theme change standing until the desired theme changes, reboot, zone
//! changes, Switch now, Back to schedule, Pause and Resume, theme failures, and when the engine next
//! needs to run.
//!
//! The engine is imported inside each test (its macros too). All data is synthetic; zones are UTC
//! or fixed offsets.

#[macro_use]
mod engine_support;

use engine_support::*;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use yaw_core::appearance::Theme;
use yaw_core::config::TimeOfDay;
use yaw_core::fakes::{Call, Op};
use yaw_core::interfaces::{Failure, FailureCause, StoreFile};
use yaw_core::manual_control::{Action, PauseKind};
use yaw_core::problems::Problem;
use yaw_core::state::{ManualSwitch, Pause, Shown, State};

fn short() -> Failure {
    Failure::short_lived(FailureCause::Other)
}

// ---------------------------------------------------------------------------------------------
// The schedule
// ---------------------------------------------------------------------------------------------

#[test]
fn scheduled_switch_is_inclusive() {
    use yaw_core::engine::Message;

    let world = World::with(&config());
    let mut engine = start!(world, at("12:00"));
    assert_eq!(themes(&world.take()), vec![Theme::Light]);

    engine.handle(Message::Tick, &at("16:59:59"));
    assert_eq!(themes(&world.take()), Vec::<Theme>::new());
    engine.handle(Message::Tick, &at("17:00"));
    assert_eq!(themes(&world.take()), vec![Theme::Dark]);
    assert_eq!(world.theme.theme(), Some(Theme::Dark));
    assert_eq!(world.state_on_disk().last_applied.theme, Some(Theme::Dark));
}

#[test]
fn wake_applies_current_missed_theme() {
    use yaw_core::engine::Message;

    let world = World::with(&config());
    let mut engine = start!(world, at("16:00"));
    world.take();

    engine.handle(Message::Woke, &at("18:30"));
    assert_eq!(themes(&world.take()), vec![Theme::Dark]);
}

#[test]
fn routine_events_preserve_manual_windows_theme() {
    use yaw_core::engine::Message;

    let world = World::with(&config());
    let mut engine = start!(world, at("20:00"));
    assert_eq!(themes(&world.take()), vec![Theme::Dark]);

    // The user may have switched Windows to Light by hand: nothing re-applies Dark.
    engine.handle(Message::Tick, &at("20:30"));
    engine.handle(Message::Woke, &at("23:00"));
    engine.handle(Message::Locked, &next_day("01:00"));
    engine.handle(Message::Unlocked, &next_day("02:00"));
    engine.handle(Message::ClockChanged, &next_day("03:00"));
    engine.handle(Message::DisplaysChanged, &next_day("07:59"));
    let calls = world.take();
    assert_eq!(themes(&calls), Vec::<Theme>::new());
    assert_eq!(mutations(&calls), Vec::<Call>::new());

    // The next desired change applies.
    engine.handle(Message::Tick, &next_day("08:00"));
    assert_eq!(themes(&world.take()), vec![Theme::Light]);
}

#[test]
fn reboot_preserves_settled_last_applied() {
    let world = World::with(&colors_config());
    let first = start!(world, at("20:00"));
    assert_eq!(world.desktop().color, C_DARK);
    assert_eq!(first.state().last_applied.theme, Some(Theme::Dark));
    drop(first);
    world.take();

    let _second = start!(world, at("21:00"));
    let calls = world.take();
    assert_eq!(themes(&calls), Vec::<Theme>::new());
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(count_op(&calls, Op::Current), 0);
    assert_eq!(count_op(&calls, Op::Write), 0);
}

#[test]
fn zone_change_uses_new_wall_clock() {
    use yaw_core::engine::Message;

    // 15:00 UTC is Light in UTC and 18:00 (Dark) three hours ahead.
    let world = World::with(&config());
    let mut engine = start!(world, at("15:00"));
    assert_eq!(themes(&world.take()), vec![Theme::Light]);

    engine.handle(Message::ClockChanged, &in_offset(&at("15:00"), 3));
    assert_eq!(themes(&world.take()), vec![Theme::Dark]);
}

// ---------------------------------------------------------------------------------------------
// Manual control
// ---------------------------------------------------------------------------------------------

#[test]
fn switch_now_ends_at_next_switch() {
    use yaw_core::engine::Message;

    let world = World::with(&config());
    let mut engine = start!(world, at("12:00"));
    world.take();

    engine.handle(Message::Control(Action::SwitchNow(Theme::Dark)), &at("12:00"));
    assert_eq!(themes(&world.take()), vec![Theme::Dark]);
    let manual = Some(ManualSwitch {
        theme: Theme::Dark,
        since: at("12:00").timestamp(),
    });
    assert_eq!(engine.state().manual_switch, manual);
    assert_eq!(world.state_on_disk().manual_switch, manual);

    engine.handle(Message::Tick, &at("16:59"));
    assert_eq!(themes(&world.take()), Vec::<Theme>::new());
    assert_eq!(engine.state().manual_switch, manual);

    // At the next scheduled switch the schedule governs again (Dark either way).
    engine.handle(Message::Tick, &at("17:00"));
    assert_eq!(themes(&world.take()), Vec::<Theme>::new());
    assert_eq!(engine.state().manual_switch, None);
    assert_eq!(world.state_on_disk().manual_switch, None);

    engine.handle(Message::Tick, &next_day("08:00"));
    assert_eq!(themes(&world.take()), vec![Theme::Light]);
}

#[test]
fn back_to_schedule_clears_manual_switch() {
    use yaw_core::engine::Message;

    let world = World::with(&config());
    let mut engine = start!(world, at("12:00"));
    engine.handle(Message::Control(Action::SwitchNow(Theme::Dark)), &at("12:10"));
    assert_eq!(themes(&world.take()), vec![Theme::Light, Theme::Dark]);

    engine.handle(Message::Control(Action::BackToSchedule), &at("12:30"));
    assert_eq!(themes(&world.take()), vec![Theme::Light]);
    assert_eq!(engine.state().manual_switch, None);
    assert_eq!(world.state_on_disk().manual_switch, None);
}

#[test]
fn pause_freezes_theme_and_slideshow() {
    use yaw_core::engine::Message;

    let world = World::with(&set_bg(config(), Theme::Light, slides_bg(DAY)));
    let mut engine = start!(world, at("12:00"));
    assert_eq!(world.desktop().pictures[&a()], Some(day("a.jpg")));
    let slideshows = engine.state().slideshows.clone();
    world.take();

    engine.handle(
        Message::Control(Action::Pause(PauseKind::UntilResumed)),
        &at("12:01"),
    );
    engine.handle(Message::Tick, &at("12:06"));
    engine.handle(Message::Tick, &at("17:00"));
    let calls = world.take();
    assert_eq!(count_op(&calls, Op::Scan), 0);
    assert_eq!(count_op(&calls, Op::Check), 0);
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(themes(&calls), Vec::<Theme>::new());
    assert_eq!(engine.state().slideshows, slideshows);
    assert_eq!(engine.state().pause, Some(Pause::UntilResumed));
    assert_eq!(world.state_on_disk().pause, Some(Pause::UntilResumed));
    assert_eq!(world.state_on_disk().slideshows, slideshows);
}

#[test]
fn paused_switch_applies_once_and_keeps_pause() {
    use yaw_core::engine::Message;

    let world = World::with(&colors_config());
    let mut engine = start!(world, at("12:00"));
    engine.handle(
        Message::Control(Action::Pause(PauseKind::UntilResumed)),
        &at("12:01"),
    );
    world.take();

    engine.handle(Message::Control(Action::SwitchNow(Theme::Dark)), &at("12:02"));
    let calls = world.take();
    assert_eq!(
        mutations(&calls),
        vec![clear_picture(&a()), Call::SetColor(C_DARK)]
    );
    assert_eq!(themes(&calls), vec![Theme::Dark]);
    assert!(last_mutation(&calls).unwrap() < index(&calls, &Call::ApplyTheme(Theme::Dark)));
    assert_eq!(engine.state().pause, Some(Pause::UntilResumed));
    assert_eq!(world.state_on_disk().pause, Some(Pause::UntilResumed));

    // Still paused afterwards.
    engine.handle(Message::Tick, &at("12:10"));
    engine.handle(Message::Tick, &next_day("08:00"));
    let calls = world.take();
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(themes(&calls), Vec::<Theme>::new());
}

#[test]
fn paused_back_to_schedule_applies_once() {
    use yaw_core::engine::Message;

    let world = World::with(&colors_config());
    let mut engine = start!(world, at("12:00"));
    engine.handle(Message::Control(Action::SwitchNow(Theme::Dark)), &at("12:01"));
    engine.handle(
        Message::Control(Action::Pause(PauseKind::UntilResumed)),
        &at("12:02"),
    );
    assert_eq!(world.desktop().color, C_DARK);
    world.take();

    engine.handle(Message::Control(Action::BackToSchedule), &at("12:03"));
    let calls = world.take();
    assert_eq!(
        mutations(&calls),
        vec![clear_picture(&a()), Call::SetColor(C_LIGHT)]
    );
    assert_eq!(themes(&calls), vec![Theme::Light]);
    assert!(last_mutation(&calls).unwrap() < index(&calls, &Call::ApplyTheme(Theme::Light)));
    assert_eq!(engine.state().manual_switch, None);
    assert_eq!(engine.state().pause, Some(Pause::UntilResumed));
}

#[test]
fn resume_rechecks_immediately() {
    use yaw_core::engine::Message;

    let world = World::with(&colors_config());
    let mut engine = start!(world, at("12:00"));
    engine.handle(
        Message::Control(Action::Pause(PauseKind::UntilResumed)),
        &at("12:01"),
    );
    engine.handle(Message::Tick, &at("17:30"));
    let calls = world.take();
    assert_eq!(themes(&calls), vec![Theme::Light]);
    assert_eq!(world.desktop().color, C_LIGHT);

    engine.handle(Message::Control(Action::Resume), &at("17:31"));
    let calls = world.take();
    assert_eq!(
        mutations(&calls),
        vec![clear_picture(&a()), Call::SetColor(C_DARK)]
    );
    assert_eq!(themes(&calls), vec![Theme::Dark]);
    assert_eq!(engine.state().pause, None);
    assert_eq!(world.state_on_disk().pause, None);
}

#[test]
fn timed_pause_expiry_is_inclusive() {
    use yaw_core::engine::Message;

    let world = World::with(&colors_config());
    let mut engine = start!(world, at("16:30"));
    engine.handle(Message::Control(Action::Pause(PauseKind::OneHour)), &at("16:30"));
    let pause = Some(Pause::Timed {
        until: at("17:30").timestamp(),
    });
    assert_eq!(world.state_on_disk().pause, pause);
    world.take();

    engine.handle(Message::Tick, &at("17:29:59"));
    let calls = world.take();
    assert_eq!(themes(&calls), Vec::<Theme>::new());
    assert_eq!(mutations(&calls), Vec::<Call>::new());

    engine.handle(Message::Tick, &at("17:30"));
    let calls = world.take();
    assert_eq!(themes(&calls), vec![Theme::Dark]);
    assert_eq!(world.desktop().color, C_DARK);
    assert_eq!(engine.state().pause, None);
    assert_eq!(world.state_on_disk().pause, None);
}

#[test]
fn next_switch_pause_tracks_schedule_edit() {
    use yaw_core::engine::Message;

    let world = World::with(&colors_config());
    let mut engine = start!(world, at("12:00"));
    engine.handle(
        Message::Control(Action::Pause(PauseKind::NextSwitch)),
        &at("12:00"),
    );
    world.take();

    // Dark now starts at 15:00: saved, nothing applied while paused.
    let mut edited = colors_config();
    edited.schedule.dark_start = TimeOfDay::new(15, 0).unwrap();
    engine.handle(Message::Settings(edited.clone()), &at("12:05"));
    let calls = world.take();
    assert_eq!(count(&calls, &Call::Write(StoreFile::Config)), 1);
    assert_eq!(world.config_on_disk(), edited);
    assert_eq!(themes(&calls), Vec::<Theme>::new());
    assert_eq!(mutations(&calls), Vec::<Call>::new());

    engine.handle(Message::Tick, &at("14:59:59"));
    let calls = world.take();
    assert_eq!(themes(&calls), Vec::<Theme>::new());
    assert_eq!(mutations(&calls), Vec::<Call>::new());

    // The pause ends at the next switch of the edited schedule.
    engine.handle(Message::Tick, &at("15:00"));
    let calls = world.take();
    assert_eq!(themes(&calls), vec![Theme::Dark]);
    assert_eq!(world.desktop().color, C_DARK);
    assert_eq!(engine.state().pause, None);
}

// ---------------------------------------------------------------------------------------------
// Failures
// ---------------------------------------------------------------------------------------------

#[test]
fn theme_failure_retries_and_notifies_at_third() {
    use yaw_core::engine::Message;

    let world = World::with(&config());
    for _ in 0..3 {
        world.fail(Op::ApplyTheme, short());
    }
    let mut engine = start!(world, at("12:00"));
    assert_eq!(themes(&world.take()), vec![Theme::Light]);
    assert_eq!(notified!(engine), Vec::<Problem>::new());
    assert_eq!(engine.state().last_applied.theme, None);

    engine.handle(Message::Tick, &at("12:01"));
    assert_eq!(themes(&world.take()), vec![Theme::Light]);
    assert_eq!(notified!(engine), Vec::<Problem>::new());

    engine.handle(Message::Tick, &at("12:02"));
    assert_eq!(themes(&world.take()), vec![Theme::Light]);
    assert_eq!(notified!(engine), vec![Problem::ThemeNotApplied]);
    assert_eq!(shown!(engine), vec![Problem::ThemeNotApplied]);

    engine.handle(Message::Tick, &at("12:03"));
    assert_eq!(themes(&world.take()), vec![Theme::Light]);
    assert_eq!(shown!(engine), Vec::<Problem>::new());
    assert_eq!(engine.state().last_applied.theme, Some(Theme::Light));
    assert_eq!(world.state_on_disk().last_applied.theme, Some(Theme::Light));

    engine.handle(Message::Tick, &at("12:04"));
    assert_eq!(themes(&world.take()), Vec::<Theme>::new());
}

#[test]
fn background_failure_does_not_block_theme() {
    use yaw_core::engine::Message;

    let cfg = set_bg(config(), Theme::Light, color_bg(C_LIGHT));

    // The state write before the first background change fails: no wallpaper call at all.
    let world = World::with(&cfg);
    world.fail_store(Op::Write, StoreFile::State, short());
    let mut engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(themes(&calls), vec![Theme::Light]);
    assert!(index(&calls, &Call::Write(StoreFile::State)) < index(&calls, &Call::ApplyTheme(Theme::Light)));
    assert_eq!(world.desktop(), original_desktop());
    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_eq!(
        mutations(&calls),
        vec![clear_picture(&a()), Call::SetColor(C_LIGHT)]
    );
    assert_eq!(themes(&calls), Vec::<Theme>::new());

    // A wallpaper call fails: the calls after it are not made, the theme still switches.
    let world = World::with(&cfg);
    world.fail(Op::ClearPicture, short());
    let mut engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(mutations(&calls), vec![clear_picture(&a())]);
    assert_eq!(themes(&calls), vec![Theme::Light]);
    assert!(index(&calls, &clear_picture(&a())) < index(&calls, &Call::ApplyTheme(Theme::Light)));
    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_eq!(
        mutations(&calls),
        vec![clear_picture(&a()), Call::SetColor(C_LIGHT)]
    );
    assert_eq!(world.desktop().color, C_LIGHT);
}

// ---------------------------------------------------------------------------------------------
// The next check (E13)
// ---------------------------------------------------------------------------------------------

#[test]
fn safety_deadline_is_one_minute() {
    let world = World::with(&config());
    let engine = start!(world, at("12:00"));
    assert_eq!(engine.next_check(), at("12:01").timestamp());
}

#[test]
fn schedule_deadline_can_be_earlier() {
    let world = World::with(&config());
    let engine = start!(world, at("16:59:40"));
    assert_eq!(engine.next_check(), at("17:00").timestamp());
}

#[test]
fn slideshow_deadline_can_be_earlier() {
    use yaw_core::engine::Message;

    let world = World::with(&set_bg(config(), Theme::Light, slides_bg(DAY)));
    let mut engine = start!(world, at("12:00"));
    engine.handle(Message::Tick, &at("12:04:35"));
    assert_eq!(engine.next_check(), at("12:05").timestamp());
}

#[test]
fn paused_deadline_ignores_schedule() {
    // The pause ends in 30 s; the schedule's switch in 10 s doesn't count while paused.
    let state = State {
        pause: Some(Pause::Timed {
            until: at("17:00:20").timestamp(),
        }),
        ..State::default()
    };
    let world = World::seeded(&config(), &state, original_desktop());
    let engine = start!(world, at("16:59:50"));
    assert_eq!(engine.next_check(), at("17:00:20").timestamp());

    // Paused until resumed: the safety check.
    let state = State {
        pause: Some(Pause::UntilResumed),
        ..State::default()
    };
    let world = World::seeded(&config(), &state, original_desktop());
    let engine = start!(world, at("16:59:50"));
    assert_eq!(engine.next_check(), at("17:00:50").timestamp());
}

#[test]
fn locked_deadline_ignores_slideshow() {
    use yaw_core::engine::Message;

    let cfg = set_bg(config(), Theme::Light, slides_bg(DAY));
    let world = World::with(&cfg);
    let mut engine = start!(world, at("12:00"));
    engine.handle(Message::Locked, &at("12:04:40"));
    assert_eq!(engine.next_check(), at("12:05:40").timestamp());

    // An earlier scheduled switch still wins while locked.
    let world = World::with(&cfg);
    let mut engine = start!(world, at("16:54:50"));
    engine.handle(Message::Locked, &at("16:59:30"));
    assert_eq!(engine.next_check(), at("17:00").timestamp());
}

#[test]
fn past_slideshow_deadline_does_not_spin() {
    let mut state = State::default();
    state.slideshows.shared.light.picture.current = Some(Shown {
        item: day("a.jpg"),
        at: at("11:00").timestamp(),
    });
    let world = World::seeded(
        &set_bg(config(), Theme::Light, slides_bg(DAY)),
        &state,
        original_desktop(),
    );
    world.folder.remove(&path(DAY));
    let mut engine = start!(world, at("12:00"));
    assert_eq!(shown!(engine), vec![Problem::FolderMissing(light())]);
    assert_eq!(engine.next_check(), at("12:01").timestamp());
    notified!(engine);
}

#[test]
fn next_check_saturates_at_range_end() {
    use yaw_core::engine::Message;

    let state = State {
        pause: Some(Pause::UntilResumed),
        ..State::default()
    };
    let world = World::seeded(&config(), &state, original_desktop());
    let near = Timestamp::MAX
        .checked_sub(SignedDuration::from_secs(30))
        .unwrap()
        .to_zoned_datetime(TimeZone::UTC);
    let mut engine = start!(world, near);
    assert_eq!(engine.next_check(), Timestamp::MAX);

    let end = Timestamp::MAX.to_zoned_datetime(TimeZone::UTC);
    engine.handle(Message::Tick, &end);
    assert_eq!(engine.next_check(), Timestamp::MAX);
}
