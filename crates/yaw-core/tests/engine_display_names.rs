#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Display names (DESIGN.md §6.7, §7): while config.json has display entries, YAW asks Windows for
//! the connected displays' names at the first message after the files are read, after each display
//! change and after the set of entries changes, and saves a name that differs. A failed read is
//! retried at the next message without a problem. Unreported and disconnected displays keep their
//! names; an unchanged name writes nothing.
//!
//! The engine is imported inside each test (its macros too). All names are synthetic labels.

#[macro_use]
mod engine_support;

use std::collections::BTreeMap;

use engine_support::*;
use yaw_core::config::Config;
use yaw_core::fakes::{Call, Op};
use yaw_core::interfaces::{Failure, FailureCause, StoreFile};
use yaw_core::problems::Problem;

fn names_asked(calls: &[Call]) -> usize {
    count(calls, &Call::DisplayNames)
}

fn config_writes(calls: &[Call]) -> usize {
    count(calls, &Call::Write(StoreFile::Config))
}

/// Entries A ("Old A") and B ("Old B") with no own settings.
fn named() -> Config {
    set_name(set_name(config(), &a(), "Old A"), &b(), "Old B")
}

fn name_of(config: &Config, display: &yaw_core::state::DisplayKey) -> Option<String> {
    config.displays.get(display).and_then(|entry| entry.name.clone())
}

fn report(entries: &[(&yaw_core::state::DisplayKey, &str)]) -> BTreeMap<yaw_core::state::DisplayKey, String> {
    entries
        .iter()
        .map(|(display, name)| ((*display).clone(), name.to_string()))
        .collect()
}

#[test]
fn startup_refreshes_and_persists_reported_entry_names() {
    let world = World::new(
        Some(&named()),
        Some(&yaw_core::state::State::default()),
        two_displays(),
    );
    world.wallpaper.fake.set_names(report(&[(&a(), "New A")]));
    let engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(names_asked(&calls), 1, "names are read at the first message");

    let expected = set_name(named(), &a(), "New A");
    assert_eq!(
        world.config_on_disk(),
        expected,
        "A's new name saved, B unreported keeps its name"
    );
    assert_eq!(engine.config(), &expected);
}

#[test]
fn events_and_key_changes_refresh_names_once() {
    use yaw_core::engine::Message;

    let world = World::new(
        Some(&named()),
        Some(&yaw_core::state::State::default()),
        two_displays(),
    );
    world.wallpaper.fake.set_names(report(&[(&a(), "New A")]));
    let mut engine = start!(world, at("12:00"));
    assert_eq!(names_asked(&world.take()), 1, "at the first message");

    engine.handle(Message::Tick, &at("12:01"));
    assert_eq!(names_asked(&world.take()), 0, "an ordinary Tick doesn't ask");

    let renamed = set_name(engine.config().clone(), &b(), "Renamed B");
    engine.handle(Message::Settings(renamed.clone()), &at("12:02"));
    assert_eq!(names_asked(&world.take()), 0, "a name-only edit doesn't ask");
    assert_eq!(world.config_on_disk(), renamed);

    engine.handle(Message::DisplaysChanged, &at("12:03"));
    assert_eq!(names_asked(&world.take()), 1, "a display change asks once");

    let added = set_name(engine.config().clone(), &c(), "Third");
    engine.handle(Message::Settings(added), &at("12:04"));
    assert_eq!(names_asked(&world.take()), 1, "a new entry asks once");

    engine.handle(Message::Tick, &at("12:05"));
    assert_eq!(names_asked(&world.take()), 0);

    let mut none = engine.config().clone();
    none.displays.clear();
    engine.handle(Message::Settings(none.clone()), &at("12:06"));
    assert_eq!(names_asked(&world.take()), 0, "no entries: no ask");
    engine.handle(Message::DisplaysChanged, &at("12:07"));
    assert_eq!(
        names_asked(&world.take()),
        0,
        "no entries: no ask after a display change"
    );
    assert_eq!(world.config_on_disk(), none);
}

#[test]
fn failed_name_read_retries_without_problem() {
    use yaw_core::engine::Message;

    for failure in [
        Failure::short_lived(FailureCause::Other),
        Failure::lasting(FailureCause::Unsupported),
    ] {
        let world = World::new(
            Some(&named()),
            Some(&yaw_core::state::State::default()),
            two_displays(),
        );
        world.wallpaper.fake.set_names(report(&[(&a(), "New A")]));
        world.fail(Op::DisplayNames, failure);
        let mut engine = start!(world, at("12:00"));
        let calls = world.take();
        assert_eq!(names_asked(&calls), 1, "{failure:?}: asked at start");
        assert_eq!(config_writes(&calls), 0, "{failure:?}");
        assert_eq!(
            world.config_content(),
            Some(config_bytes(&named())),
            "{failure:?}"
        );
        assert_eq!(shown!(engine), Vec::<Problem>::new(), "{failure:?}: no problem");

        engine.handle(Message::Tick, &at("12:01"));
        let calls = world.take();
        assert_eq!(names_asked(&calls), 1, "{failure:?}: retried at the next message");
        assert_eq!(
            world.config_on_disk(),
            set_name(named(), &a(), "New A"),
            "{failure:?}"
        );
        assert_eq!(shown!(engine), Vec::<Problem>::new(), "{failure:?}");

        engine.handle(Message::Tick, &at("12:02"));
        assert_eq!(names_asked(&world.take()), 0, "{failure:?}: no more retries");
    }
}

#[test]
fn unreported_and_disconnected_names_remain() {
    use yaw_core::engine::Message;

    // B is disconnected: the fake reports only connected displays.
    let world = World::new(
        Some(&named()),
        Some(&yaw_core::state::State::default()),
        original_desktop(),
    );
    world
        .wallpaper
        .fake
        .set_names(report(&[(&a(), "New A"), (&b(), "New B")]));
    let mut engine = start!(world, at("12:00"));
    let saved = world.config_on_disk();
    assert_eq!(
        name_of(&saved, &a()),
        Some("New A".to_string()),
        "A's reported name"
    );
    assert_eq!(
        name_of(&saved, &b()),
        Some("Old B".to_string()),
        "disconnected B keeps its name"
    );
    world.take();

    // A successful empty report erases nothing.
    world.wallpaper.fake.set_names(BTreeMap::new());
    engine.handle(Message::DisplaysChanged, &at("12:01"));
    let calls = world.take();
    assert_eq!(names_asked(&calls), 1);
    assert_eq!(config_writes(&calls), 0);
    let saved = world.config_on_disk();
    assert_eq!(name_of(&saved, &a()), Some("New A".to_string()));
    assert_eq!(name_of(&saved, &b()), Some("Old B".to_string()));
}

#[test]
fn unchanged_name_does_not_rewrite_config() {
    use yaw_core::engine::Message;

    let world = World::new(
        Some(&named()),
        Some(&yaw_core::state::State::default()),
        two_displays(),
    );
    world
        .wallpaper
        .fake
        .set_names(report(&[(&a(), "Old A"), (&b(), "Old B")]));
    let mut engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(names_asked(&calls), 1);
    assert_eq!(config_writes(&calls), 0, "the same names write nothing");
    assert_eq!(world.config_content(), Some(config_bytes(&named())));

    engine.handle(Message::DisplaysChanged, &at("12:01"));
    let calls = world.take();
    assert_eq!(names_asked(&calls), 1);
    assert_eq!(config_writes(&calls), 0);
    assert_eq!(world.config_content(), Some(config_bytes(&named())));
}
