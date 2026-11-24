#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! The engine's files (DESIGN.md §4.4): starting from config.json and state.json, the first run, a
//! file set aside and its retries, hand edits found by the modification time, YAW's own writes never
//! taken for hand edits, failed reads and writes retried, a state.json whose markers contradict each
//! other normalized when loaded, and the recovered notice.
//!
//! The engine is imported inside each test (its macros too). All data is synthetic.

#[macro_use]
mod engine_support;

use std::collections::{BTreeMap, BTreeSet};

use engine_support::*;
use serde_json::Value;
use yaw_core::appearance::{Color, Theme};
use yaw_core::config::Config;
use yaw_core::fakes::{Call, Op};
use yaw_core::interfaces::{Failure, FailureCause, StoreFile};
use yaw_core::problems::{Check, Problem, Setting};
use yaw_core::state::{AppliedBackground, Shown, State};

fn short() -> Failure {
    Failure::short_lived(FailureCause::Other)
}

const BROKEN: &[u8] = b"{ this is not json";

/// The configuration's JSON with `pointer` replaced by `value`.
fn bytes_with(config: &Config, pointer: &str, value: Value) -> Vec<u8> {
    let mut json: Value = serde_json::from_slice(&config_bytes(config)).unwrap();
    *json.pointer_mut(pointer).unwrap() = value;
    serde_json::to_vec_pretty(&json).unwrap()
}

/// Light with an invalid color value: the loader falls back to Light's default color (white).
fn invalid_light_color() -> (Vec<u8>, Config) {
    let valid = set_bg(config(), Theme::Light, color_bg(C_LIGHT));
    let bytes = bytes_with(&valid, "/light/background/color/value", Value::from("nope"));
    let fallback = set_bg(config(), Theme::Light, color_bg(Color::WHITE));
    (bytes, fallback)
}

fn invalid_value() -> Problem {
    Problem::InvalidValue("/light/background/color/value".to_string())
}

// ---------------------------------------------------------------------------------------------
// Start
// ---------------------------------------------------------------------------------------------

#[test]
fn first_run_writes_defaults_without_state_notice() {
    let world = World::new(None, None, original_desktop());
    let now = at("12:00");
    let mut engine = start!(world, now);

    let calls = world.calls();
    assert_eq!(
        calls[..4],
        [
            Call::Modified(StoreFile::Config),
            Call::Read(StoreFile::Config),
            Call::Read(StoreFile::State),
            Call::Write(StoreFile::Config),
        ]
    );
    // The defaults are written before the evaluation's calls.
    assert!(index(&calls, &Call::Write(StoreFile::Config)) < index(&calls, &Call::Displays));
    assert_eq!(world.config_on_disk(), Config::default());
    assert_eq!(engine.config(), &Config::default());

    // The default schedule (07:00, 19:00) gives Light at noon; "Don't change" without a snapshot
    // records Own and leaves the desktop alone.
    assert_eq!(themes(&calls), vec![Theme::Light]);
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(count(&calls, &Call::Current), 0);
    assert_eq!(world.desktop(), original_desktop());
    let state = world.state_on_disk();
    assert_eq!(state.last_applied.theme, Some(Theme::Light));
    assert_eq!(
        state.last_applied.backgrounds,
        BTreeMap::from([(a(), AppliedBackground::Own)])
    );
    assert_eq!(&state, engine.state());

    // No notice on a first run.
    assert_eq!(shown!(engine), Vec::<Problem>::new());
    assert_eq!(notified!(engine), Vec::<Problem>::new());
}

#[test]
fn delayed_first_run_remains_first_run() {
    use yaw_core::engine::Message;

    let world = World::new(None, None, original_desktop());
    world.fail_store(Op::Read, StoreFile::Config, short());
    let now = at("12:00");
    let mut engine = start!(world, now);

    assert_eq!(
        world.take(),
        vec![Call::Modified(StoreFile::Config), Call::Read(StoreFile::Config)]
    );
    assert_eq!(world.config_content(), None);
    assert_eq!(world.store.fake.content(StoreFile::State), None);
    assert_eq!(engine.next_check(), plus_secs(&now, 60).timestamp());

    // The next message reads both files and is still the first run.
    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_in_order(
        &calls,
        &[
            Call::Modified(StoreFile::Config),
            Call::Read(StoreFile::Config),
            Call::Read(StoreFile::State),
            Call::Write(StoreFile::Config),
            Call::ApplyTheme(Theme::Light),
        ],
    );
    assert_eq!(world.config_on_disk(), Config::default());
    assert_eq!(world.state_on_disk().last_applied.theme, Some(Theme::Light));
    assert_eq!(shown!(engine), Vec::<Problem>::new());
    assert_eq!(notified!(engine), Vec::<Problem>::new());
}

#[test]
fn broken_config_is_set_aside_before_defaults_are_written() {
    use yaw_core::engine::Message;

    let world = World::with(&config());
    world.put_config_bytes(BROKEN);
    let mut engine = start!(world, at("12:00"));

    let calls = world.take();
    assert_in_order(
        &calls,
        &[
            Call::Read(StoreFile::Config),
            Call::SetAsideConfig,
            Call::Write(StoreFile::Config),
        ],
    );
    assert_eq!(count(&calls, &Call::SetAsideConfig), 1);
    assert_eq!(world.store.fake.broken(), Some(BROKEN.to_vec()));
    assert_eq!(world.config_on_disk(), Config::default());
    assert_eq!(engine.config(), &Config::default());
    assert_eq!(shown!(engine), vec![Problem::ConfigUnreadable]);
    assert_eq!(notified!(engine), vec![Problem::ConfigUnreadable]);

    // The notice stays without notifying again; YAW's own files are not read back.
    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_eq!(count(&calls, &Call::Read(StoreFile::Config)), 0);
    assert_eq!(count(&calls, &Call::SetAsideConfig), 0);
    assert_eq!(count(&calls, &Call::Write(StoreFile::Config)), 0);
    assert_eq!(shown!(engine), vec![Problem::ConfigUnreadable]);
    assert_eq!(notified!(engine), Vec::<Problem>::new());
}

#[test]
fn newer_config_is_preserved_with_its_own_notice() {
    let world = World::with(&config());
    let newer = br#"{ "version": 3, "startWithWindows": false }"#;
    world.put_config_bytes(newer);
    let mut engine = start!(world, at("12:00"));

    let calls = world.calls();
    assert_in_order(&calls, &[Call::SetAsideConfig, Call::Write(StoreFile::Config)]);
    assert_eq!(world.store.fake.broken(), Some(newer.to_vec()));
    assert_eq!(world.config_on_disk(), Config::default());
    assert_eq!(shown!(engine), vec![Problem::ConfigFromNewerYaw]);
    assert_eq!(notified!(engine), vec![Problem::ConfigFromNewerYaw]);
}

#[test]
fn invalid_value_is_reported_without_rewriting_file() {
    let (bytes, fallback) = invalid_light_color();
    let world = World::with(&config());
    world.put_config_bytes(&bytes);
    let mut engine = start!(world, at("12:00"));

    // Only the invalid value falls back; the rest of the file is used.
    assert_eq!(engine.config(), &fallback);
    assert_eq!(shown!(engine), vec![invalid_value()]);
    assert_eq!(notified!(engine), vec![invalid_value()]);
    let calls = world.calls();
    assert_eq!(count(&calls, &Call::Write(StoreFile::Config)), 0);
    assert_eq!(count(&calls, &Call::SetAsideConfig), 0);
    assert_eq!(world.config_content(), Some(bytes));
    assert_eq!(world.desktop().color, Color::WHITE);
    assert_eq!(world.desktop().pictures, BTreeMap::from([(a(), None)]));
}

#[test]
fn missing_or_unreadable_state_is_reset_and_written() {
    for broken in [None, Some(b"{ \"version\": 1, \"slideshows\": 7 }".to_vec())] {
        let cfg = set_bg(config(), Theme::Light, color_bg(C_LIGHT));
        let world = World::new(Some(&cfg), None, original_desktop());
        if let Some(bytes) = &broken {
            world.store.fake.put(StoreFile::State, bytes).unwrap();
        }
        let mut engine = start!(world, at("12:00"));

        assert_eq!(shown!(engine), vec![Problem::StateReset], "{broken:?}");
        assert_eq!(notified!(engine), vec![Problem::StateReset]);
        let calls = world.calls();
        assert_eq!(count(&calls, &Call::Write(StoreFile::Config)), 0);
        // The reset state is written with the evaluation's result.
        let state = world.state_on_disk();
        assert_eq!(state.last_applied.theme, Some(Theme::Light));
        assert_eq!(
            state.last_applied.backgrounds,
            BTreeMap::from([(a(), AppliedBackground::Color { value: C_LIGHT })])
        );
        assert_eq!(state.own_background, Some(original_desktop()));
        assert_eq!(&state, engine.state());
    }
}

#[test]
fn unread_config_or_state_delays_all_mutations() {
    use yaw_core::engine::Message;

    let cfg = set_bg(config(), Theme::Light, color_bg(C_LIGHT));
    for file in [StoreFile::Config, StoreFile::State] {
        let world = World::with(&cfg);
        let state_before = world.store.fake.content(StoreFile::State);
        world.fail_store(Op::Read, file, short());
        let now = at("12:00");
        let mut engine = start!(world, now);

        let calls = world.take();
        assert_eq!(count(&calls, &Call::Read(file)), 1, "{file:?}");
        assert_eq!(count_op(&calls, Op::Write), 0, "{file:?}");
        assert_eq!(count_op(&calls, Op::Displays), 0, "{file:?}");
        assert_eq!(themes(&calls), Vec::<Theme>::new(), "{file:?}");
        assert_eq!(mutations(&calls), Vec::<Call>::new(), "{file:?}");
        assert_eq!(world.store.fake.content(StoreFile::State), state_before);
        assert_eq!(engine.next_check(), plus_secs(&now, 60).timestamp());

        // The next message retries the unread file, then evaluates.
        engine.handle(Message::Tick, &at("12:01"));
        let calls = world.take();
        assert_eq!(count(&calls, &Call::Read(file)), 1, "{file:?} retried");
        let read_at = index(&calls, &Call::Read(file));
        assert!(read_at < first_mutation(&calls).unwrap(), "{file:?}");
        assert!(read_at < first_op(&calls, Op::Write).unwrap(), "{file:?}");
        assert_eq!(themes(&calls), vec![Theme::Light], "{file:?}");
        assert_eq!(world.desktop().color, C_LIGHT, "{file:?}");
        assert_eq!(world.state_on_disk().own_background, Some(original_desktop()));
    }
}

#[test]
fn failed_config_write_is_retried() {
    use yaw_core::engine::Message;

    let world = World::with(&set_bg(config(), Theme::Light, color_bg(C_LIGHT)));
    let mut engine = start!(world, at("12:00"));
    let old = world.config_content();
    world.take();

    let new = set_bg(config(), Theme::Light, color_bg(C_NEW));
    world.fail_store(Op::Write, StoreFile::Config, short());
    engine.handle(Message::Settings(new.clone()), &at("12:01"));
    let calls = world.take();
    assert_eq!(count(&calls, &Call::Write(StoreFile::Config)), 1);
    assert_eq!(world.config_content(), old);
    assert_eq!(engine.config(), &new);
    assert_eq!(world.desktop().color, C_NEW);

    engine.handle(Message::Tick, &at("12:02"));
    let calls = world.take();
    assert_eq!(count(&calls, &Call::Read(StoreFile::Config)), 0);
    assert_eq!(count(&calls, &Call::Write(StoreFile::Config)), 1);
    assert_eq!(world.config_on_disk(), new);
    assert_eq!(world.config_content(), Some(config_bytes(&new)));
    assert_eq!(mutations(&calls), Vec::<Call>::new());
}

#[test]
fn set_aside_retries_once_per_message() {
    use yaw_core::engine::Message;

    let world = World::with(&config());
    world.put_config_bytes(BROKEN);
    world.fail(
        Op::SetAsideConfig,
        Failure::short_lived(FailureCause::AccessDenied),
    );
    let mut engine = start!(world, at("12:00"));

    let calls = world.take();
    assert_eq!(count(&calls, &Call::SetAsideConfig), 1);
    assert_eq!(count(&calls, &Call::Write(StoreFile::Config)), 0);
    assert_eq!(world.config_content(), Some(BROKEN.to_vec()));
    assert_eq!(world.store.fake.broken(), None);
    assert_eq!(engine.config(), &Config::default());
    assert_eq!(shown!(engine), vec![Problem::ConfigUnreadable]);

    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_eq!(count(&calls, &Call::SetAsideConfig), 1);
    assert_eq!(count(&calls, &Call::Read(StoreFile::Config)), 0);
    assert_in_order(&calls, &[Call::SetAsideConfig, Call::Write(StoreFile::Config)]);
    assert_eq!(world.store.fake.broken(), Some(BROKEN.to_vec()));
    assert_eq!(world.config_on_disk(), Config::default());

    engine.handle(Message::Tick, &at("12:02"));
    let calls = world.take();
    assert_eq!(count(&calls, &Call::SetAsideConfig), 0);
    assert_eq!(count(&calls, &Call::Write(StoreFile::Config)), 0);
}

#[test]
fn external_replacement_cancels_deferred_set_aside() {
    use yaw_core::engine::Message;

    let world = World::with(&config());
    world.put_config_bytes(BROKEN);
    world.fail(Op::SetAsideConfig, short());
    let mut engine = start!(world, at("12:00"));
    world.take();

    // The user replaces the broken file with a valid one.
    let replacement = set_bg(config(), Theme::Light, color_bg(C_LIGHT));
    world.put_config(&replacement);
    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_eq!(count(&calls, &Call::Read(StoreFile::Config)), 1);
    assert_eq!(count(&calls, &Call::SetAsideConfig), 0);
    assert_eq!(count(&calls, &Call::Write(StoreFile::Config)), 0);
    assert_eq!(engine.config(), &replacement);
    assert_eq!(world.desktop().color, C_LIGHT);

    let new = set_bg(config(), Theme::Light, color_bg(C_NEW));
    engine.handle(Message::Settings(new.clone()), &at("12:02"));
    let calls = world.take();
    assert_eq!(count(&calls, &Call::SetAsideConfig), 0);
    assert_eq!(count(&calls, &Call::Write(StoreFile::Config)), 1);
    assert_eq!(world.store.fake.broken(), None);
    assert_eq!(world.config_on_disk(), new);
    assert_eq!(world.desktop().color, C_NEW);
}

#[test]
fn external_deletion_cancels_deferred_set_aside() {
    use yaw_core::engine::Message;

    let world = World::with(&config());
    world.put_config_bytes(BROKEN);
    world.fail(Op::SetAsideConfig, short());
    let mut engine = start!(world, at("12:00"));
    world.take();

    world.store.fake.remove(StoreFile::Config);
    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_eq!(count(&calls, &Call::SetAsideConfig), 0);
    assert_eq!(count(&calls, &Call::Write(StoreFile::Config)), 1);
    assert_eq!(world.config_on_disk(), Config::default());
    assert_eq!(world.store.fake.broken(), None);
}

/// A broken config.json whose set-aside failed at start, then `Settings(new)` whose set-aside
/// succeeds and whose config.json write fails. Returns the world, the engine is left to the caller.
macro_rules! failed_write_after_set_aside {
    ($world:ident, $engine:ident, $new:ident) => {
        let $world = World::with(&config());
        $world.put_config_bytes(BROKEN);
        $world.fail(Op::SetAsideConfig, short());
        let mut $engine = start!($world, at("12:00"));
        $world.take();
        let $new = set_bg(config(), Theme::Light, color_bg(C_NEW));
        $world.fail_store(Op::Write, StoreFile::Config, short());
        $engine.handle(Message::Settings($new.clone()), &at("12:01"));
    };
}

#[test]
fn failed_write_after_set_aside_preserves_pending_settings() {
    use yaw_core::engine::Message;

    failed_write_after_set_aside!(world, engine, new);
    let calls = world.take();
    assert_eq!(count(&calls, &Call::SetAsideConfig), 1);
    assert_eq!(count(&calls, &Call::Write(StoreFile::Config)), 1);
    assert_in_order(&calls, &[Call::SetAsideConfig, Call::Write(StoreFile::Config)]);
    assert_eq!(world.store.fake.broken(), Some(BROKEN.to_vec()));
    assert_eq!(world.config_content(), None);
    assert_eq!(engine.config(), &new);
    assert_eq!(world.desktop().color, C_NEW);

    // YAW's own set-aside is not a hand edit: nothing is read, the new settings are written.
    engine.handle(Message::Tick, &at("12:02"));
    let calls = world.take();
    assert_eq!(count(&calls, &Call::Read(StoreFile::Config)), 0);
    assert_eq!(count(&calls, &Call::SetAsideConfig), 0);
    assert_eq!(count(&calls, &Call::Write(StoreFile::Config)), 1);
    assert_eq!(world.config_content(), Some(config_bytes(&new)));
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(world.desktop().color, C_NEW);
    assert_eq!(engine.config(), &new);
    assert!(shown!(engine).contains(&Problem::ConfigUnreadable));
}

#[test]
fn external_edit_after_set_aside_write_failure_still_loads() {
    use yaw_core::engine::Message;

    failed_write_after_set_aside!(world, engine, new);
    assert_eq!(engine.config(), &new);
    world.take();

    let external = set_bg(config(), Theme::Light, color_bg(C_OTHER));
    world.put_config(&external);
    engine.handle(Message::Tick, &at("12:02"));
    let calls = world.take();
    assert_eq!(count(&calls, &Call::Read(StoreFile::Config)), 1);
    assert_eq!(count(&calls, &Call::SetAsideConfig), 0);
    assert_eq!(count(&calls, &Call::Write(StoreFile::Config)), 0);
    assert_eq!(engine.config(), &external);
    assert_eq!(world.config_content(), Some(config_bytes(&external)));
    assert_eq!(world.desktop().color, C_OTHER);
}

#[test]
fn own_set_aside_deletion_is_not_a_hand_edit() {
    use yaw_core::engine::Message;

    let world = World::with(&config());
    world.put_config_bytes(BROKEN);
    world.fail_store(Op::Write, StoreFile::Config, short());
    let mut engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(count(&calls, &Call::SetAsideConfig), 1);
    assert_eq!(count(&calls, &Call::Write(StoreFile::Config)), 1);
    assert_eq!(world.config_content(), None);

    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_eq!(count(&calls, &Call::Read(StoreFile::Config)), 0);
    assert_eq!(count(&calls, &Call::SetAsideConfig), 0);
    assert_eq!(count(&calls, &Call::Write(StoreFile::Config)), 1);
    assert_eq!(world.config_on_disk(), Config::default());
    assert_eq!(shown!(engine), vec![Problem::ConfigUnreadable]);
}

#[test]
fn failed_post_write_stamp_is_acknowledged_once() {
    use yaw_core::engine::Message;

    let (bytes, fallback) = invalid_light_color();
    let world = World::with(&config());
    world.put_config_bytes(&bytes);
    let mut engine = start!(world, at("12:00"));
    assert_eq!(shown!(engine), vec![invalid_value()]);
    notified!(engine);
    world.take();

    // E1's stamp read and the stamp read after the write both fail; the write succeeds.
    world.fail(Op::Modified, short());
    world.fail(Op::Modified, short());
    let new = set_bg(fallback, Theme::Light, color_bg(C_NEW));
    engine.handle(Message::Settings(new.clone()), &at("12:01"));
    let calls = world.take();
    assert_eq!(count(&calls, &Call::Modified(StoreFile::Config)), 2);
    assert_eq!(count(&calls, &Call::Read(StoreFile::Config)), 0);
    assert_in_order(
        &calls,
        &[
            Call::Modified(StoreFile::Config),
            Call::Write(StoreFile::Config),
            Call::Modified(StoreFile::Config),
        ],
    );
    assert_eq!(world.config_content(), Some(config_bytes(&new)));
    assert_eq!(shown!(engine), Vec::<Problem>::new());
    assert_eq!(world.desktop().color, C_NEW);

    // The next message reads YAW's own bytes and adopts the stamp: no load, no write, no change.
    engine.handle(Message::Tick, &at("12:02"));
    let calls = world.take();
    assert_in_order(
        &calls,
        &[Call::Modified(StoreFile::Config), Call::Read(StoreFile::Config)],
    );
    assert_eq!(count(&calls, &Call::Read(StoreFile::Config)), 1);
    assert_eq!(count(&calls, &Call::Write(StoreFile::Config)), 0);
    assert_eq!(count(&calls, &Call::SetAsideConfig), 0);
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(themes(&calls), Vec::<Theme>::new());
    assert_eq!(engine.config(), &new);
    assert_eq!(shown!(engine), Vec::<Problem>::new());
    assert_eq!(notified!(engine), Vec::<Problem>::new());

    // The acknowledgement is used once: the stamp is now known.
    engine.handle(Message::Tick, &at("12:03"));
    let calls = world.take();
    assert_eq!(count(&calls, &Call::Read(StoreFile::Config)), 0);
    assert_eq!(count(&calls, &Call::Write(StoreFile::Config)), 0);
}

#[test]
fn historical_own_bytes_do_not_suppress_a_hand_edit() {
    use yaw_core::engine::Message;

    let world = World::with(&config());
    let mut engine = start!(world, at("12:00"));
    let own = set_bg(config(), Theme::Light, color_bg(C_NEW));
    engine.handle(Message::Settings(own.clone()), &at("12:01"));
    let own_bytes = world.config_content().unwrap();
    assert_eq!(own_bytes, config_bytes(&own));
    assert_eq!(world.desktop().color, C_NEW);
    world.take();

    // A hand edit B loads once.
    let external = set_bg(config(), Theme::Light, color_bg(C_OTHER));
    world.put_config(&external);
    engine.handle(Message::Tick, &at("12:02"));
    let calls = world.take();
    assert_eq!(count(&calls, &Call::Read(StoreFile::Config)), 1);
    assert_eq!(engine.config(), &external);
    assert_eq!(world.desktop().color, C_OTHER);

    // A hand edit back to exactly the bytes YAW once wrote is still a hand edit.
    world.put_config_bytes(&own_bytes);
    engine.handle(Message::Tick, &at("12:03"));
    let calls = world.take();
    assert_eq!(count(&calls, &Call::Read(StoreFile::Config)), 1);
    assert_eq!(count(&calls, &Call::Write(StoreFile::Config)), 0);
    assert_eq!(engine.config(), &own);
    assert_eq!(world.desktop().color, C_NEW);

    engine.handle(Message::Tick, &at("12:04"));
    let calls = world.take();
    assert_eq!(count(&calls, &Call::Read(StoreFile::Config)), 0);
}

#[test]
fn hand_edit_reloads_once() {
    use yaw_core::engine::Message;

    let world = World::with(&set_bg(config(), Theme::Light, color_bg(C_LIGHT)));
    let mut engine = start!(world, at("12:00"));
    world.take();

    let edited = set_bg(config(), Theme::Light, color_bg(C_NEW));
    world.put_config(&edited);
    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_in_order(
        &calls,
        &[Call::Modified(StoreFile::Config), Call::Read(StoreFile::Config)],
    );
    assert_eq!(count(&calls, &Call::Write(StoreFile::Config)), 0);
    assert_eq!(engine.config(), &edited);
    assert_eq!(world.desktop().color, C_NEW);

    engine.handle(Message::Tick, &at("12:02"));
    let calls = world.take();
    assert_eq!(count(&calls, &Call::Modified(StoreFile::Config)), 1);
    assert_eq!(count(&calls, &Call::Read(StoreFile::Config)), 0);
}

#[test]
fn acknowledged_own_write_is_not_reloaded() {
    use yaw_core::engine::Message;

    let world = World::with(&config());
    let mut engine = start!(world, at("12:00"));
    let new = set_bg(config(), Theme::Light, color_bg(C_NEW));
    engine.handle(Message::Settings(new.clone()), &at("12:01"));
    let calls = world.take();
    assert_in_order(
        &calls,
        &[Call::Write(StoreFile::Config), Call::Modified(StoreFile::Config)],
    );

    engine.handle(Message::Tick, &at("12:02"));
    let calls = world.take();
    assert_eq!(count(&calls, &Call::Modified(StoreFile::Config)), 1);
    assert_eq!(count(&calls, &Call::Read(StoreFile::Config)), 0);
    assert_eq!(count(&calls, &Call::Write(StoreFile::Config)), 0);
    assert_eq!(engine.config(), &new);
}

#[test]
fn equivalent_hand_edit_changes_no_desktop_value() {
    use yaw_core::engine::Message;

    let cfg = set_bg(config(), Theme::Light, color_bg(C_LIGHT));
    let world = World::with(&cfg);
    let mut engine = start!(world, at("12:00"));
    world.take();

    // The same settings, written compactly by hand.
    let json: Value = serde_json::from_slice(&config_bytes(&cfg)).unwrap();
    let compact = serde_json::to_vec(&json).unwrap();
    assert_ne!(compact, config_bytes(&cfg));
    world.put_config_bytes(&compact);
    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_eq!(count(&calls, &Call::Read(StoreFile::Config)), 1);
    assert_eq!(count(&calls, &Call::Write(StoreFile::Config)), 0);
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(themes(&calls), Vec::<Theme>::new());
    assert_eq!(world.config_content(), Some(compact));
    assert_eq!(engine.config(), &cfg);
}

#[test]
fn broken_hand_edit_restores_own_background() {
    use yaw_core::engine::Message;

    let world = World::with(&set_bg(config(), Theme::Light, picture_bg(P)));
    let mut engine = start!(world, at("12:00"));
    assert_eq!(world.desktop().pictures, BTreeMap::from([(a(), Some(path(P)))]));
    notified!(engine);
    world.take();

    world.put_config_bytes(BROKEN);
    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_eq!(world.store.fake.broken(), Some(BROKEN.to_vec()));
    assert_eq!(world.config_on_disk(), Config::default());
    assert_in_order(
        &calls,
        &[
            Call::Read(StoreFile::Config),
            Call::SetAsideConfig,
            Call::Write(StoreFile::Config),
        ],
    );
    // The defaults say "Don't change": the user's background comes back.
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(ORIG_FIT),
            Call::SetColor(ORIG_COLOR),
            set_picture(&a(), &path(U)),
        ]
    );
    if let Some(theme_at) = calls.iter().position(|call| matches!(call, Call::ApplyTheme(_))) {
        assert!(last_mutation(&calls).unwrap() < theme_at);
    }
    assert_eq!(world.desktop(), original_desktop());
    assert_eq!(shown!(engine), vec![Problem::ConfigUnreadable]);
    assert_eq!(notified!(engine), vec![Problem::ConfigUnreadable]);
}

// ---------------------------------------------------------------------------------------------
// Normalization of loaded state (D15)
// ---------------------------------------------------------------------------------------------

#[test]
fn normalization_handles_missing_snapshot() {
    let mut state = State::default();
    state.last_applied.unfinished.insert(a());
    let cfg = set_bg(config(), Theme::Light, color_bg(C_LIGHT));
    let world = World::seeded(&cfg, &state, original_desktop());
    let mut engine = start!(world, at("12:00"));

    // The mark had nothing to protect: a fresh takeover saves the user's background first.
    let calls = world.calls();
    assert_eq!(
        mutations(&calls),
        vec![clear_picture(&a()), Call::SetColor(C_LIGHT)]
    );
    let written = world.state_writes();
    let (first_index, first) = written.first().unwrap();
    assert!(*first_index < first_mutation(&calls).unwrap());
    assert_eq!(first.own_background, Some(original_desktop()));
    let state = world.state_on_disk();
    assert_eq!(state.own_background, Some(original_desktop()));
    assert_eq!(state.last_applied.unfinished, BTreeSet::new());
    assert_eq!(
        state.last_applied.backgrounds,
        BTreeMap::from([(a(), AppliedBackground::Color { value: C_LIGHT })])
    );
    assert_eq!(shown!(engine), Vec::<Problem>::new());
    assert_eq!(notified!(engine), Vec::<Problem>::new());
}

#[test]
fn normalization_removes_stale_applied_entry() {
    // YAW cleared the picture and was cut off before its color: A shows the user's color, no picture.
    let mut state = State {
        own_background: Some(original_desktop()),
        ..State::default()
    };
    state.last_applied.theme = Some(Theme::Light);
    state
        .last_applied
        .backgrounds
        .insert(a(), AppliedBackground::Color { value: C_LIGHT });
    state.last_applied.unfinished.insert(a());
    let mut screen = original_desktop();
    screen.pictures.insert(a(), None);
    let cfg = set_bg(config(), Theme::Light, color_bg(C_LIGHT));
    let world = World::seeded(&cfg, &state, screen);
    let engine = start!(world, at("12:00"));

    let calls = world.calls();
    assert_eq!(
        mutations(&calls),
        vec![clear_picture(&a()), Call::SetColor(C_LIGHT)]
    );
    assert_eq!(themes(&calls), Vec::<Theme>::new());
    let state = world.state_on_disk();
    assert_eq!(state.own_background, Some(original_desktop()));
    assert_eq!(state.last_applied.unfinished, BTreeSet::new());
    assert_eq!(
        state.last_applied.backgrounds,
        BTreeMap::from([(a(), AppliedBackground::Color { value: C_LIGHT })])
    );
    // No notice for a normalization.
    assert_eq!(shown!(engine), Vec::<Problem>::new());
}

#[test]
fn normalization_drops_non_own_fallback() {
    use yaw_core::state::OwnFallback;

    let mut state = State {
        own_background: Some(original_desktop()),
        ..State::default()
    };
    state.slideshows.shared.dark.color.current = Some(Shown {
        item: C_OTHER,
        at: ts("2026-11-13T17:00:00Z"),
    });
    state.slideshows.shared.dark.color.bag = vec![C_DARK];
    state.last_applied.theme = Some(Theme::Light);
    state
        .last_applied
        .backgrounds
        .insert(a(), AppliedBackground::Color { value: C_LIGHT });
    state.last_applied.own_missing.insert(
        a(),
        OwnFallback {
            picture: path(U),
            color: ORIG_COLOR,
        },
    );
    let mut screen = original_desktop();
    screen.pictures.insert(a(), None);
    screen.color = C_LIGHT;
    let cfg = set_bg(config(), Theme::Light, color_bg(C_LIGHT));
    let world = World::seeded(&cfg, &state, screen.clone());
    let engine = start!(world, at("12:00"));

    let calls = world.calls();
    assert_eq!(count_op(&calls, Op::Exists), 0);
    assert_eq!(count_op(&calls, Op::Current), 0);
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(world.desktop(), screen);
    // The corrected state is written; everything else is kept.
    let mut expected = state.clone();
    expected.last_applied.own_missing.clear();
    assert_eq!(world.state_on_disk(), expected);
    assert_eq!(engine.state(), &expected);
    assert_eq!(shown!(engine), Vec::<Problem>::new());
}

// ---------------------------------------------------------------------------------------------
// The recovered notice (D3)
// ---------------------------------------------------------------------------------------------

#[test]
fn recovery_notice_notifies_once_without_writes() {
    let world = World::with(&config());
    let mut engine = start!(world, at("12:00"));
    notified!(engine);
    world.take();

    engine.record_recovery();
    assert_eq!(notified!(engine), vec![Problem::InternalErrorRecovered]);
    engine.record_recovery();
    assert_eq!(notified!(engine), Vec::<Problem>::new());
    assert_eq!(shown!(engine), vec![Problem::InternalErrorRecovered]);
    assert_eq!(Problem::InternalErrorRecovered.check(), Check::Recovery);
    assert_eq!(Problem::InternalErrorRecovered.setting(), Setting::Window);
    assert_eq!(world.take(), Vec::<Call>::new());

    // A fresh engine (YAW started again) has no such notice.
    let fresh = start!(world, at("12:01"));
    assert_eq!(shown!(fresh), Vec::<Problem>::new());
}
