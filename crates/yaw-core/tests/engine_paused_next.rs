#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! Next background while paused (DESIGN.md §6.3, §6.4): the command steps the slideshow of the theme
//! YAW last applied, applies it and restarts its timer; the pause, the theme and every other pending
//! change stay frozen. Nothing happens without an applied theme or without a slideshow on screen.
//!
//! The engine is imported inside each test (its macros too). All data is synthetic.

#[macro_use]
mod engine_support;

use std::path::PathBuf;

use engine_support::*;
use yaw_core::appearance::{Fit, Theme};
use yaw_core::config::Config;
use yaw_core::fakes::{Call, Op};
use yaw_core::interfaces::{Failure, FailureCause, StoreFile};
use yaw_core::manual_control::{Action, PauseKind};
use yaw_core::problems::{Check, Problem};
use yaw_core::state::{ManualSwitch, Pause, Shown, SlideshowState};

fn short() -> Failure {
    Failure::short_lived(FailureCause::Other)
}

fn slides() -> Config {
    set_bg(config(), Theme::Light, slides_bg(DAY))
}

fn shown_at(item: PathBuf, time: &str) -> SlideshowState<PathBuf> {
    SlideshowState {
        current: Some(Shown {
            item,
            at: at(time).timestamp(),
        }),
        bag: Vec::new(),
    }
}

fn set_pictures(calls: &[Call]) -> Vec<Call> {
    calls
        .iter()
        .filter(|call| matches!(call, Call::SetPicture { .. }))
        .cloned()
        .collect()
}

fn background_problems(problems: &[Problem]) -> Vec<Problem> {
    problems
        .iter()
        .filter(|problem| {
            matches!(
                problem.check(),
                Check::Folder(_) | Check::Picture(_) | Check::Hdr(_) | Check::Wallpaper(_)
            )
        })
        .cloned()
        .collect()
}

const PAUSE: Action = Action::Pause(PauseKind::UntilResumed);

#[test]
fn paused_next_steps_visible_slideshow_and_restarts_timer() {
    use yaw_core::engine::Message;

    let world = World::with(&slides());
    let mut engine = start!(world, at("12:00"));
    engine.handle(Message::Control(PAUSE), &at("12:01"));
    world.take();

    engine.handle(Message::NextBackground, &at("12:02"));
    let calls = world.take();
    assert_eq!(count(&calls, &scan(DAY, false)), 1);
    assert_in_order(
        &calls,
        &[Call::Check(day("b.jpg")), set_picture(&a(), &day("b.jpg"))],
    );
    assert_eq!(themes(&calls), Vec::<Theme>::new());
    assert_eq!(engine.state().pause, Some(Pause::UntilResumed));
    let position = shown_at(day("b.jpg"), "12:02");
    assert_eq!(engine.state().slideshows.shared.light.picture, position);
    assert_eq!(world.state_on_disk().slideshows.shared.light.picture, position);
    assert_eq!(world.state_on_disk().pause, Some(Pause::UntilResumed));

    // The old deadline moves nothing (still paused).
    engine.handle(Message::Tick, &at("12:05"));
    assert_eq!(mutations(&world.take()), Vec::<Call>::new());

    // After Resume the timer counts from the command.
    engine.handle(Message::Control(Action::Resume), &at("12:06:45"));
    let calls = world.take();
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(engine.next_check(), at("12:07").timestamp());
    engine.handle(Message::Tick, &at("12:07"));
    assert_eq!(
        set_pictures(&world.take()),
        vec![set_picture(&a(), &day("a.jpg"))]
    );
}

#[test]
fn paused_next_guards_require_theme_and_slideshow() {
    use yaw_core::engine::Message;

    // A single color on screen: nothing to step.
    let world = World::with(&colors_config());
    let mut engine = start!(world, at("12:00"));
    engine.handle(Message::Control(PAUSE), &at("12:01"));
    let state = engine.state().clone();
    world.take();
    engine.handle(Message::NextBackground, &at("12:02"));
    let calls = world.take();
    for op in [
        Op::Scan,
        Op::Check,
        Op::Displays,
        Op::Current,
        Op::ApplyTheme,
        Op::Write,
    ] {
        assert_eq!(count_op(&calls, op), 0, "{op:?} with a single color");
    }
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(engine.state(), &state);

    // No theme applied yet (the first switch failed): nothing on screen is YAW's.
    let world = World::with(&slides());
    world.fail(Op::ApplyTheme, Failure::lasting(FailureCause::Other));
    let mut engine = start!(world, at("12:00"));
    engine.handle(Message::Control(PAUSE), &at("12:01"));
    assert_eq!(engine.state().last_applied.theme, None);
    let state = engine.state().clone();
    world.take();
    engine.handle(Message::NextBackground, &at("12:02"));
    let calls = world.take();
    for op in [
        Op::Scan,
        Op::Check,
        Op::Displays,
        Op::Current,
        Op::ApplyTheme,
        Op::Write,
    ] {
        assert_eq!(count_op(&calls, op), 0, "{op:?} without an applied theme");
    }
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(engine.state(), &state);

    // A slideshow on screen steps.
    let world = World::with(&slides());
    let mut engine = start!(world, at("12:00"));
    engine.handle(Message::Control(PAUSE), &at("12:01"));
    world.take();
    engine.handle(Message::NextBackground, &at("12:02"));
    let calls = world.take();
    assert_eq!(count(&calls, &scan(DAY, false)), 1);
    assert_eq!(set_pictures(&calls), vec![set_picture(&a(), &day("b.jpg"))]);
    assert_eq!(themes(&calls), Vec::<Theme>::new());
}

#[test]
fn paused_next_uses_settings_changed_during_pause() {
    use yaw_core::engine::Message;

    let world = World::with(&slides());
    let mut engine = start!(world, at("12:00"));
    engine.handle(Message::Control(PAUSE), &at("12:01"));
    let dark = engine.state().slideshows.shared.dark.clone();
    world.take();

    let mut background = slides_bg(NIGHT);
    background.picture_slideshow.fit = Fit::Tile;
    background.picture_slideshow.fill = C_NEW;
    let edited = set_bg(config(), Theme::Light, background);
    engine.handle(Message::Settings(edited.clone()), &at("12:02"));
    let calls = world.take();
    assert_eq!(count(&calls, &Call::Write(StoreFile::Config)), 1);
    assert_eq!(count_op(&calls, Op::Scan), 0);
    assert_eq!(mutations(&calls), Vec::<Call>::new());

    engine.handle(Message::NextBackground, &at("12:03"));
    let calls = world.take();
    assert_eq!(count(&calls, &scan(NIGHT, false)), 1);
    assert_eq!(count(&calls, &scan(DAY, false)), 0);
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(Fit::Tile),
            Call::SetColor(C_NEW),
            set_picture(&a(), &night("c.jpg")),
        ]
    );
    assert_eq!(themes(&calls), Vec::<Theme>::new());
    assert_eq!(engine.state().pause, Some(Pause::UntilResumed));
    assert_eq!(
        engine.state().slideshows.shared.light.picture,
        shown_at(night("c.jpg"), "12:03")
    );
    assert_eq!(engine.state().slideshows.shared.dark, dark);
}

#[test]
fn paused_next_uses_visible_theme_after_schedule_switch() {
    use yaw_core::engine::Message;

    let cfg = set_bg(slides(), Theme::Dark, slides_bg(NIGHT));
    let world = World::with(&cfg);
    let mut engine = start!(world, at("16:00"));
    engine.handle(Message::Control(PAUSE), &at("16:01"));
    let dark = engine.state().slideshows.shared.dark.clone();
    world.take();

    // Dark is scheduled at 18:00, but Light is what YAW last applied.
    engine.handle(Message::NextBackground, &at("18:00"));
    let calls = world.take();
    assert_eq!(count(&calls, &scan(DAY, false)), 1);
    assert_eq!(count(&calls, &scan(NIGHT, false)), 0);
    assert_eq!(set_pictures(&calls), vec![set_picture(&a(), &day("b.jpg"))]);
    assert_eq!(themes(&calls), Vec::<Theme>::new());
    assert_eq!(
        engine.state().slideshows.shared.light.picture,
        shown_at(day("b.jpg"), "18:00")
    );
    assert_eq!(engine.state().slideshows.shared.dark, dark);
    assert_eq!(engine.state().pause, Some(Pause::UntilResumed));
    assert_eq!(engine.state().last_applied.theme, Some(Theme::Light));
}

#[test]
fn paused_next_preserves_active_manual_rule() {
    use yaw_core::engine::Message;

    let world = World::with(&set_bg(config(), Theme::Dark, slides_bg(NIGHT)));
    let mut engine = start!(world, at("12:00"));
    engine.handle(Message::Control(Action::SwitchNow(Theme::Dark)), &at("12:00"));
    assert_eq!(world.desktop().pictures[&a()], Some(night("c.jpg")));
    engine.handle(Message::Control(PAUSE), &at("12:01"));
    let manual = Some(ManualSwitch {
        theme: Theme::Dark,
        since: at("12:00").timestamp(),
    });
    assert_eq!(engine.state().manual_switch, manual);
    world.take();

    engine.handle(Message::NextBackground, &at("12:03"));
    let calls = world.take();
    assert_eq!(set_pictures(&calls), vec![set_picture(&a(), &night("d.jpg"))]);
    assert_eq!(themes(&calls), Vec::<Theme>::new());
    assert_eq!(engine.state().manual_switch, manual);
    assert_eq!(engine.state().pause, Some(Pause::UntilResumed));
    assert_eq!(world.state_on_disk().manual_switch, manual);
}

#[test]
fn paused_next_failure_stays_frozen_until_resume() {
    use yaw_core::engine::Message;

    let world = World::with(&slides());
    let mut engine = start!(world, at("12:00"));
    engine.handle(Message::Control(PAUSE), &at("12:01"));
    notified!(engine);
    world.take();

    for (time, item) in [("12:02", "b.jpg"), ("12:03", "a.jpg"), ("12:04", "b.jpg")] {
        world.fail(Op::SetPicture, short());
        engine.handle(Message::NextBackground, &at(time));
        let calls = world.take();
        assert_eq!(
            set_pictures(&calls),
            vec![set_picture(&a(), &day(item))],
            "{time}"
        );
        assert_eq!(themes(&calls), Vec::<Theme>::new(), "{time}");
        let state = world.state_on_disk();
        assert!(state.last_applied.unfinished.contains(&a()), "{time}");
        assert_eq!(state.last_applied.theme, Some(Theme::Light), "{time}");
        if time == "12:04" {
            assert_eq!(notified!(engine), vec![Problem::WallpaperNotApplied(light())]);
        } else {
            assert_eq!(notified!(engine), Vec::<Problem>::new(), "{time}");
        }
    }

    // Routine checks don't retry while paused.
    engine.handle(Message::Tick, &at("12:04:10"));
    assert_eq!(mutations(&world.take()), Vec::<Call>::new());

    // Resume applies the current item and settles the display.
    engine.handle(Message::Control(Action::Resume), &at("12:04:30"));
    let calls = world.take();
    assert_eq!(set_pictures(&calls), vec![set_picture(&a(), &day("b.jpg"))]);
    assert_eq!(world.desktop().pictures[&a()], Some(day("b.jpg")));
    let state = world.state_on_disk();
    assert!(state.last_applied.unfinished.is_empty());
    assert_eq!(state.pause, None);
    assert_eq!(shown!(engine), Vec::<Problem>::new());
}

#[test]
fn paused_next_steps_color_slideshow() {
    use yaw_core::engine::Message;

    let world = World::with(&set_bg(
        config(),
        Theme::Light,
        color_slides_bg(&[C_LIGHT, C_NEW]),
    ));
    let mut engine = start!(world, at("12:00"));
    engine.handle(Message::Control(PAUSE), &at("12:01"));
    world.take();

    engine.handle(Message::NextBackground, &at("12:02"));
    let calls = world.take();
    assert_eq!(
        mutations(&calls),
        vec![clear_picture(&a()), Call::SetColor(C_NEW)]
    );
    assert_eq!(themes(&calls), Vec::<Theme>::new());
    assert_eq!(
        engine.state().slideshows.shared.light.color.current,
        Some(Shown {
            item: C_NEW,
            at: at("12:02").timestamp(),
        })
    );
    assert_eq!(engine.state().pause, Some(Pause::UntilResumed));
}

#[test]
fn paused_next_is_explicit_while_session_locked() {
    use yaw_core::engine::Message;

    let world = World::with(&slides());
    let mut engine = start!(world, at("12:00"));
    engine.handle(Message::Control(PAUSE), &at("12:01"));
    engine.handle(Message::Locked, &at("12:01:30"));
    world.take();

    engine.handle(Message::NextBackground, &at("12:02"));
    let calls = world.take();
    assert_eq!(set_pictures(&calls), vec![set_picture(&a(), &day("b.jpg"))]);
    assert_eq!(themes(&calls), Vec::<Theme>::new());
    assert_eq!(
        engine.state().slideshows.shared.light.picture,
        shown_at(day("b.jpg"), "12:02")
    );
    assert_eq!(engine.state().pause, Some(Pause::UntilResumed));

    engine.handle(Message::Tick, &at("12:08"));
    assert_eq!(mutations(&world.take()), Vec::<Call>::new());
}

#[test]
fn paused_next_preserves_empty_selection_problem_rules() {
    use yaw_core::engine::Message;

    // Nothing chosen yet: no background work and no problem.
    let mut no_folder = slides_bg(DAY);
    no_folder.picture_slideshow.folder = None;
    let no_colors = color_slides_bg(&[]);
    for background in [no_folder, no_colors] {
        let world = World::with(&slides());
        let mut engine = start!(world, at("12:00"));
        engine.handle(Message::Control(PAUSE), &at("12:01"));
        engine.handle(
            Message::Settings(set_bg(config(), Theme::Light, background.clone())),
            &at("12:02"),
        );
        world.take();
        engine.handle(Message::NextBackground, &at("12:03"));
        let calls = world.take();
        assert_eq!(count_op(&calls, Op::Scan), 0, "{background:?}");
        assert_eq!(mutations(&calls), Vec::<Call>::new(), "{background:?}");
        assert_eq!(
            background_problems(&shown!(engine)),
            Vec::<Problem>::new(),
            "{background:?}"
        );
        assert_eq!(world.desktop().pictures[&a()], Some(day("a.jpg")));
    }

    // A chosen folder that is missing or empty: the ordinary folder problem, the background stays.
    const GONE: &str = "C:/Users/you/Pictures/Gone";
    const EMPTY: &str = "C:/Users/you/Pictures/Empty";
    for (folder, problem) in [
        (GONE, Problem::FolderMissing(light())),
        (EMPTY, Problem::FolderEmpty(light())),
    ] {
        let world = World::with(&slides());
        world
            .folder
            .put(&path(EMPTY), vec![path(&format!("{EMPTY}/readme.txt"))]);
        let mut engine = start!(world, at("12:00"));
        engine.handle(Message::Control(PAUSE), &at("12:01"));
        engine.handle(
            Message::Settings(set_bg(config(), Theme::Light, slides_bg(folder))),
            &at("12:02"),
        );
        world.take();
        engine.handle(Message::NextBackground, &at("12:03"));
        let calls = world.take();
        assert_eq!(count(&calls, &scan(folder, false)), 1, "{folder}");
        assert_eq!(mutations(&calls), Vec::<Call>::new(), "{folder}");
        assert_eq!(themes(&calls), Vec::<Theme>::new(), "{folder}");
        assert_eq!(background_problems(&shown!(engine)), vec![problem], "{folder}");
        assert_eq!(world.desktop().pictures[&a()], Some(day("a.jpg")));
        assert_eq!(engine.state().pause, Some(Pause::UntilResumed));
    }
}
