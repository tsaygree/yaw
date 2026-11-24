#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! The engine and configuration version 2 (DESIGN.md §4.4, §7): a version 1 file that loads
//! cleanly is kept byte for byte, at start and when a hand edit is reloaded, until a setting
//! changes; that save writes version 2 with the version 1 settings, the default spreads and no
//! display settings. Settings of version 2 that the engine does not use yet survive its saves.
//!
//! Only existing APIs are used: the saved files are checked as JSON. All data is synthetic: the
//! samples' placeholder folders are never registered or touched.

#[macro_use]
mod engine_support;

use engine_support::*;
use serde_json::{Value, json};
use yaw_core::config::{Config, LoadOutcome, TimeOfDay};
use yaw_core::fakes::Call;
use yaw_core::interfaces::StoreFile;
use yaw_core::state::State;

const SAMPLE_V1: &[u8] = include_bytes!("samples/config-v1.json");
const SAMPLE_V2: &[u8] = include_bytes!("samples/config-v2.json");

fn json_of(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes).unwrap()
}

/// config.json as the fake store holds it now.
fn saved(world: &World) -> Vec<u8> {
    world.config_content().expect("config.json exists")
}

/// The engine's configuration with Light starting at 06:00 (Dark still starts later).
fn light_at_six(config: &Config) -> Config {
    let mut changed = config.clone();
    changed.schedule.light_start = TimeOfDay::new(6, 0).unwrap();
    changed
}

/// The default spread of each theme, as version 2 writes it.
fn default_spread() -> Value {
    json!({ "pictureSlideshow": "different", "colorSlideshow": "same" })
}

/// config-v1.json after the Light start changed to 06:00, as version 2 writes it.
fn expected_v1_saved() -> Value {
    let sample = json_of(SAMPLE_V1);
    json!({
        "version": 2,
        "startWithWindows": sample["startWithWindows"],
        "schedule": {
            "lightStart": "06:00",
            "darkStart": sample["schedule"]["darkStart"],
        },
        "light": {
            "background": sample["light"]["background"],
            "spread": default_spread(),
        },
        "dark": {
            "background": sample["dark"]["background"],
            "spread": default_spread(),
        },
        "displays": {},
        "recentColors": sample["recentColors"],
    })
}

/// The saved version 1 settings, after the version check that must come first.
fn assert_v1_settings_saved_as_v2(saved: &[u8]) {
    let saved = json_of(saved);
    let sample = json_of(SAMPLE_V1);
    assert_eq!(saved["schedule"]["lightStart"], json!("06:00"), "changed start");
    assert_eq!(saved["startWithWindows"], sample["startWithWindows"]);
    assert_eq!(saved["schedule"]["darkStart"], sample["schedule"]["darkStart"]);
    assert_eq!(saved["light"]["background"], sample["light"]["background"]);
    assert_eq!(saved["dark"]["background"], sample["dark"]["background"]);
    assert_eq!(saved["recentColors"], sample["recentColors"]);
    assert_eq!(saved["light"]["spread"], default_spread());
    assert_eq!(saved["dark"]["spread"], default_spread());
    assert_eq!(saved["displays"], json!({}));
    assert_eq!(saved, expected_v1_saved(), "the whole saved file");
}

/// The saved file loads cleanly as the engine's changed configuration.
fn assert_loads_as(saved: &[u8], config: &Config) {
    let loaded = Config::load(Some(saved));
    assert_eq!(loaded.outcome, LoadOutcome::Loaded);
    assert!(loaded.problems.is_empty(), "{:?}", loaded.problems);
    assert_eq!(&loaded.config, config);
}

#[test]
fn v1_file_is_kept_until_a_setting_changes() {
    use yaw_core::engine::Message;

    let world = World::new(None, Some(&State::default()), original_desktop());
    world.put_config_bytes(SAMPLE_V1);

    let mut engine = start!(world, at("12:00"));
    engine.handle(Message::Tick, &at("12:00"));
    let calls = world.calls();
    assert_eq!(
        count(&calls, &Call::Write(StoreFile::Config)),
        0,
        "no config write"
    );
    assert_eq!(count(&calls, &Call::SetAsideConfig), 0, "nothing set aside");
    assert_eq!(saved(&world), SAMPLE_V1, "the version 1 bytes stay");

    let changed = light_at_six(engine.config());
    engine.handle(Message::Settings(changed.clone()), &at("12:01"));
    let bytes = saved(&world);
    assert_eq!(json_of(&bytes)["version"], json!(2), "the save writes version 2");
    assert_v1_settings_saved_as_v2(&bytes);
    assert_eq!(
        count(&world.calls(), &Call::SetAsideConfig),
        0,
        "nothing set aside"
    );
    assert_loads_as(&bytes, &changed);
}

#[test]
fn v1_hand_edit_is_loaded_without_rewrite() {
    use yaw_core::engine::Message;

    let world = World::with(&Config::default());
    let mut engine = start!(world, at("12:00"));
    world.take();

    world.put_config_bytes(SAMPLE_V1);
    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_eq!(count(&calls, &Call::Read(StoreFile::Config)), 1, "one reload");
    assert_eq!(
        count(&calls, &Call::Write(StoreFile::Config)),
        0,
        "no config write"
    );
    assert_eq!(count(&calls, &Call::SetAsideConfig), 0, "nothing set aside");
    assert_eq!(saved(&world), SAMPLE_V1, "the version 1 bytes stay");
    let loaded = Config::load(Some(SAMPLE_V1));
    assert_eq!(loaded.outcome, LoadOutcome::Loaded);
    assert!(loaded.problems.is_empty(), "{:?}", loaded.problems);
    assert_eq!(
        engine.config(),
        &loaded.config,
        "the hand edit is the configuration"
    );

    let changed = light_at_six(engine.config());
    engine.handle(Message::Settings(changed.clone()), &at("12:02"));
    let bytes = saved(&world);
    assert_eq!(json_of(&bytes)["version"], json!(2), "the save writes version 2");
    assert_v1_settings_saved_as_v2(&bytes);
    assert_eq!(
        count(&world.calls(), &Call::SetAsideConfig),
        0,
        "nothing set aside"
    );
    assert_loads_as(&bytes, &changed);
}

#[test]
fn v2_settings_the_engine_does_not_use_survive_its_saves() {
    use yaw_core::engine::Message;

    let world = World::new(None, Some(&State::default()), original_desktop());
    world.put_config_bytes(SAMPLE_V2);
    let mut engine = start!(world, at("12:00"));

    let changed = light_at_six(engine.config());
    engine.handle(Message::Settings(changed.clone()), &at("12:01"));
    let bytes = saved(&world);
    let saved = json_of(&bytes);
    let sample = json_of(SAMPLE_V2);
    assert_eq!(saved["displays"], sample["displays"], "the display settings stay");
    assert_eq!(saved["light"]["spread"], sample["light"]["spread"]);
    assert_eq!(saved["dark"]["spread"], sample["dark"]["spread"]);
    assert_eq!(saved["startWithWindows"], sample["startWithWindows"]);
    assert_eq!(saved["schedule"]["darkStart"], sample["schedule"]["darkStart"]);
    assert_eq!(saved["light"]["background"], sample["light"]["background"]);
    assert_eq!(saved["dark"]["background"], sample["dark"]["background"]);
    assert_eq!(saved["recentColors"], sample["recentColors"]);
    assert_eq!(saved["schedule"]["lightStart"], json!("06:00"), "changed start");
    let mut expected = sample.clone();
    expected["schedule"]["lightStart"] = json!("06:00");
    assert_eq!(saved, expected, "the whole saved file");

    assert_eq!(
        count(&world.calls(), &Call::SetAsideConfig),
        0,
        "nothing set aside"
    );
    assert_loads_as(&bytes, &changed);
}
