#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! Engine edge cases required by DESIGN.md sections 4.2, 4.4, 4.5 and 6.3/6.6.

#[macro_use]
mod engine_support;

use std::collections::BTreeMap;

use engine_support::*;
use yaw_core::appearance::Theme;
use yaw_core::config::Config;
use yaw_core::fakes::Op;
use yaw_core::interfaces::{Failure, FailureCause, StoreFile};
use yaw_core::problems::Problem;
use yaw_core::state::{AppliedBackground, LastApplied, State};

fn picture_slideshow_config() -> Config {
    set_bg(config(), Theme::Light, slides_bg(DAY))
}

fn has_wallpaper_problem(problems: &[Problem]) -> bool {
    problems.contains(&Problem::WallpaperNotApplied(light()))
}

#[test]
fn color_slideshow_deadline_sets_next_check() {
    use yaw_core::engine::Message;
    let world = World::with(&set_bg(
        config(),
        Theme::Light,
        color_slides_bg(&[C_LIGHT, C_NEW]),
    ));
    let mut engine = start!(world, at("12:00"));
    engine.handle(Message::Tick, &at("12:04:30"));
    assert_eq!(engine.next_check(), at("12:05").timestamp());
}

#[test]
fn failed_step_at_deadline_waits_for_minute_check() {
    use yaw_core::engine::Message;
    let world = World::with(&picture_slideshow_config());
    let mut engine = start!(world, at("12:00"));
    world.fail(Op::Scan, Failure::short_lived(FailureCause::NotReady));
    engine.handle(Message::Tick, &at("12:05"));
    assert_eq!(engine.next_check(), at("12:06").timestamp());
}

#[test]
fn deferred_takeover_keeps_wallpaper_problem() {
    use yaw_core::engine::Message;
    let state = State {
        own_background: Some(original_desktop()),
        last_applied: LastApplied {
            theme: Some(Theme::Light),
            backgrounds: BTreeMap::from([(a(), AppliedBackground::Own)]),
            ..LastApplied::default()
        },
        ..State::default()
    };
    let world = World::seeded(&config(), &state, two_displays());
    world.fail(Op::Current, Failure::lasting(FailureCause::Other));
    let mut engine = start!(world, at("12:00"));
    assert!(has_wallpaper_problem(&shown!(engine)), "{:?}", shown!(engine));
    world.take();
    world.fail_store(
        Op::Write,
        StoreFile::State,
        Failure::lasting(FailureCause::AccessDenied),
    );
    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert!(count_op(&calls, Op::Write) >= 1, "{calls:?}");
    assert!(
        shown!(engine).contains(&Problem::FilesNotAccessible),
        "{:?}",
        shown!(engine)
    );
    assert!(has_wallpaper_problem(&shown!(engine)), "{:?}", shown!(engine));
}

#[test]
fn missing_folder_keeps_wallpaper_problem() {
    use yaw_core::engine::Message;
    let world = World::with(&picture_slideshow_config());
    world.fail(Op::Displays, Failure::lasting(FailureCause::Other));
    let mut engine = start!(world, at("12:00"));
    assert!(has_wallpaper_problem(&shown!(engine)), "{:?}", shown!(engine));
    world.folder.remove(&path(DAY));
    engine.handle(Message::NextBackground, &at("12:01"));
    assert!(
        shown!(engine).contains(&Problem::FolderMissing(light())),
        "{:?}",
        shown!(engine)
    );
    assert!(has_wallpaper_problem(&shown!(engine)), "{:?}", shown!(engine));
}

#[test]
fn lasting_wallpaper_failure_shows_at_once() {
    let world = World::with(&set_bg(config(), Theme::Light, picture_bg(P)));
    world.fail(Op::SetFit, Failure::lasting(FailureCause::AccessDenied));
    let engine = start!(world, at("12:00"));
    assert_eq!(shown!(engine), vec![Problem::WallpaperNotApplied(light())]);
}

#[test]
fn hand_edit_after_unconfirmed_write_is_loaded() {
    use yaw_core::engine::Message;
    let world = World::with(&colors_config());
    let mut engine = start!(world, at("12:00"));
    let ours = set_bg(colors_config(), Theme::Light, color_bg(C_NEW));
    let theirs = set_bg(colors_config(), Theme::Light, color_bg(C_OTHER));
    world.fail(Op::Modified, Failure::short_lived(FailureCause::Other));
    world.fail(Op::Modified, Failure::short_lived(FailureCause::Other));
    engine.handle(Message::Settings(ours.clone()), &at("12:01"));
    assert_eq!(world.config_on_disk(), ours);
    world.put_config(&theirs);
    engine.handle(Message::Tick, &at("12:02"));
    assert_eq!(engine.config(), &theirs);
}

#[test]
fn set_aside_waits_for_a_known_stamp() {
    use yaw_core::engine::Message;
    let world = World::with(&config());
    world.put_config_bytes(b"{ not json");
    world.fail(Op::SetAsideConfig, Failure::lasting(FailureCause::AccessDenied));
    let mut engine = start!(world, at("12:00"));
    assert_eq!(world.config_content(), Some(b"{ not json".to_vec()));
    world.take();
    world.fail(Op::Modified, Failure::short_lived(FailureCause::Other));
    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_eq!(count_op(&calls, Op::SetAsideConfig), 0, "{calls:?}");
    assert_eq!(world.config_content(), Some(b"{ not json".to_vec()));
}

#[test]
fn skipped_current_picture_is_not_retried() {
    use yaw_core::engine::Message;
    let world = World::with(&picture_slideshow_config());
    world.fail(Op::SetPicture, Failure::lasting(FailureCause::Unsupported));
    world.fail(Op::SetPicture, Failure::lasting(FailureCause::Unsupported));
    let mut engine = start!(world, at("12:00"));
    assert!(
        shown!(engine).contains(&Problem::FolderEmpty(light())),
        "{:?}",
        shown!(engine)
    );
    world.take();
    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_eq!(count_op(&calls, Op::SetPicture), 0, "{calls:?}");
}
