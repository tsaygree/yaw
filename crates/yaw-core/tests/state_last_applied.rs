#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! The engine's markers in state.json's `lastApplied` (DESIGN.md §5.4, §7): the displays YAW started to
//! change and hasn't finished (`unfinished`), and the displays showing the saved color because their
//! saved picture was missing (`ownMissing`). Both are left out when empty, so a v1 file without them
//! loads and an empty value writes exactly the old JSON.
//!
//! The new type and fields are used inside each test. All data is synthetic.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde_json::{Value, json};
use yaw_core::appearance::{Color, Theme};
use yaw_core::state::{AppliedBackground, DisplayKey, State};

const SAMPLE_V1: &str = include_str!("samples/state-v1.json");

fn key(name: &str) -> DisplayKey {
    DisplayKey(name.to_string())
}

fn value(state: &State) -> Value {
    serde_json::from_str(&state.to_json().unwrap()).unwrap()
}

#[test]
fn old_v1_loads_new_markers_empty() {
    let loaded = State::load(Some(SAMPLE_V1.as_bytes()));
    assert_eq!(loaded.notice, None);
    let state = loaded.state;
    assert!(state.last_applied.unfinished.is_empty());
    assert!(state.last_applied.own_missing.is_empty());
    // The old data is kept.
    assert_eq!(state.last_applied.theme, Some(Theme::Dark));
    let blue = Color::rgb(0x1E, 0x3A, 0x8A);
    assert_eq!(
        state.last_applied.backgrounds,
        BTreeMap::from([
            (key("a1b2c3d4"), AppliedBackground::Color { value: blue }),
            (key("e5f6a7b8"), AppliedBackground::Color { value: blue }),
        ])
    );
    assert!(state.own_background.is_some());
    assert!(state.manual_switch.is_some());
    assert!(state.pause.is_some());
}

#[test]
fn empty_markers_preserve_json_shape() {
    // The default state.
    let default = State::default();
    let written = value(&default);
    assert_eq!(
        written["lastApplied"],
        json!({ "theme": null, "backgrounds": {} })
    );
    assert_eq!(
        State::load(Some(default.to_json().unwrap().as_bytes())).state,
        default
    );

    // A populated state with empty markers writes the old shape and round-trips.
    let sample = State::load(Some(SAMPLE_V1.as_bytes())).state;
    let written = value(&sample);
    let original: Value = serde_json::from_str(SAMPLE_V1).unwrap();
    assert_eq!(written, original);
    let last_applied = written["lastApplied"].as_object().unwrap();
    let mut keys: Vec<&str> = last_applied.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(keys, vec!["backgrounds", "theme"]);
    let reloaded = State::load(Some(sample.to_json().unwrap().as_bytes()));
    assert_eq!(reloaded.notice, None);
    assert_eq!(reloaded.state, sample);
}

#[test]
fn markers_and_fallback_roundtrip() {
    use yaw_core::state::OwnFallback;

    let saved_color = Color::rgb(0x1E, 0x3A, 0x8A);
    let mut state = State::default();
    state.last_applied.theme = Some(Theme::Light);
    state
        .last_applied
        .backgrounds
        .insert(key("C"), AppliedBackground::Own);
    state.last_applied.unfinished.insert(key("B"));
    state.last_applied.unfinished.insert(key("A"));
    state.last_applied.own_missing.insert(
        key("C"),
        OwnFallback {
            picture: PathBuf::from("C:/Users/you/Own/mine.jpg"),
            color: saved_color,
        },
    );

    let written = value(&state);
    assert_eq!(written["lastApplied"]["unfinished"], json!(["A", "B"]));
    assert_eq!(
        written["lastApplied"]["ownMissing"],
        json!({ "C": { "picture": "C:/Users/you/Own/mine.jpg", "color": "#1E3A8A" } })
    );
    assert_eq!(
        written["lastApplied"]["backgrounds"],
        json!({ "C": { "kind": "own" } })
    );

    let loaded = State::load(Some(state.to_json().unwrap().as_bytes()));
    assert_eq!(loaded.notice, None);
    assert_eq!(loaded.state, state);
}
