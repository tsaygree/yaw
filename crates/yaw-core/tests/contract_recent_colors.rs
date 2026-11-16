#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! The window's recent colors (DESIGN.md §4.3, §9.2): the `addRecentColor` command's JSON shape,
//! the values it refuses, and the settings change it asks of the engine. The chosen color goes
//! first, an earlier copy is dropped and at most eight are kept; nothing else in the configuration
//! changes, and a healthy engine saves it without touching the desktop.
//!
//! The contract and the engine are imported inside each test (the engine macros too). All data is
//! synthetic.

#[macro_use]
mod engine_support;

use engine_support::*;
use serde_json::{Value, json};
use yaw_core::appearance::{Color, Theme};
use yaw_core::config::{Config, Schedule, TimeOfDay};
use yaw_core::engine::Message;
use yaw_core::fakes::Op;
use yaw_core::interfaces::{Failure, FailureCause};

// ---------------------------------------------------------------------------------------------
// Synthetic values
// ---------------------------------------------------------------------------------------------

fn time(text: &str) -> TimeOfDay {
    text.parse().unwrap()
}

/// `count` distinct synthetic colors, none equal to `C_NEW`.
fn unique_colors(count: u8) -> Vec<Color> {
    (0..count)
        .map(|index| Color::rgb(0x10 + index, 0x20 + index, 0x30 + index))
        .collect()
}

/// Every setting differs from its default, and the two themes differ, including their saved paths.
fn distinct_config(recent_colors: Vec<Color>) -> Config {
    let mut light = slides_bg(DAY);
    light.picture.path = Some(path(P));
    light.color.value = C_LIGHT;
    light.color_slideshow.colors = vec![C_LIGHT, C_NEW];
    let mut dark = color_slides_bg(&[C_DARK, C_OTHER]);
    dark.picture.path = Some(path("C:/Users/you/Pictures/Single/moon.jpg"));
    dark.picture_slideshow.folder = Some(path(NIGHT));
    let config = Config {
        start_with_windows: !Config::default().start_with_windows,
        schedule: Schedule {
            light_start: time("06:30"),
            dark_start: time("18:45"),
        },
        recent_colors,
        ..set_bg(set_bg(Config::default(), Theme::Light, light), Theme::Dark, dark)
    };
    let defaults = Config::default();
    assert_ne!(config.light, defaults.light, "Light differs from its default");
    assert_ne!(config.dark, defaults.dark, "Dark differs from its default");
    assert_ne!(config.light, config.dark, "the themes differ");
    assert_ne!(config.schedule, defaults.schedule, "schedule differs");
    assert_ne!(
        config.start_with_windows, defaults.start_with_windows,
        "startup differs"
    );
    config
}

/// A healthy Light single-color configuration (Light at 10:00) with one recent color.
fn light_color_config() -> Config {
    Config {
        recent_colors: vec![C_OTHER],
        ..set_bg(config(), Theme::Light, color_bg(C_LIGHT))
    }
}

// ---------------------------------------------------------------------------------------------
// The JSON shape
// ---------------------------------------------------------------------------------------------

#[test]
fn recent_color_command_wire_round_trips() {
    use yaw_core::contract::Command;

    let expected = Color::rgb(0x1E, 0x3A, 0x8A);
    for input in ["#1e3a8a", "#1E3A8A"] {
        let wire = json!({ "type": "addRecentColor", "color": input });
        let command: Command =
            serde_json::from_value(wire.clone()).unwrap_or_else(|error| panic!("{wire}: {error}"));
        assert_eq!(command, Command::AddRecentColor { color: expected }, "{wire}");
        assert_eq!(
            serde_json::to_value(&command).unwrap(),
            json!({ "type": "addRecentColor", "color": "#1E3A8A" }),
            "{wire} written back in upper case"
        );
    }
}

#[test]
fn recent_color_command_rejects_invalid_input() {
    use yaw_core::contract::Command;

    let parse = |value: &Value| serde_json::from_value::<Command>(value.clone());
    let valid = json!({ "type": "addRecentColor", "color": "#1E3A8A" });
    assert_eq!(
        parse(&valid).unwrap(),
        Command::AddRecentColor {
            color: Color::rgb(0x1E, 0x3A, 0x8A)
        }
    );

    let rejected = [
        json!({ "type": "addRecentColor" }),
        json!({ "type": "addRecentColor", "color": "#12345" }),
        json!({ "type": "addRecentColor", "color": "red" }),
        json!({ "type": "addRecentColor", "color": "#1E3A8AFF" }),
    ];
    for value in &rejected {
        assert!(parse(value).is_err(), "{value} is refused");
    }
}

// ---------------------------------------------------------------------------------------------
// What the command asks for
// ---------------------------------------------------------------------------------------------

#[test]
fn recent_color_request_changes_only_recents() {
    use yaw_core::contract::{Command, Request, request};

    let a = Color::rgb(0xA1, 0x00, 0x00);
    let b = Color::rgb(0x00, 0xB2, 0x00);
    let c = Color::rgb(0x00, 0x00, 0xC3);
    let eight = unique_colors(8);
    let ten = unique_colors(10);
    let first_seven = |old: &[Color]| {
        let mut wanted = vec![C_NEW];
        wanted.extend_from_slice(&old[..7]);
        wanted
    };
    let cases: Vec<(&str, Vec<Color>, Color, Vec<Color>)> = vec![
        ("empty", vec![], a, vec![a]),
        ("new before two", vec![a, b], c, vec![c, a, b]),
        ("every old copy dropped", vec![a, b, a, c], a, vec![a, b, c]),
        ("eight old", eight.clone(), C_NEW, first_seven(&eight)),
        ("ten old", ten.clone(), C_NEW, first_seven(&ten)),
    ];

    for (label, old, color, wanted) in cases {
        let config = distinct_config(old);
        let original = config.clone();
        let mut expected = original.clone();
        expected.recent_colors = wanted;
        assert_eq!(
            request(Command::AddRecentColor { color }, &config),
            Request::Engine(Message::Settings(expected)),
            "{label}"
        );
        assert_eq!(config, original, "{label}: the input configuration is unchanged");
    }
}

#[test]
fn recent_color_settings_save_without_mutation_when_healthy() {
    use yaw_core::contract::{Command, Request, request};

    let config = light_color_config();
    let world = World::with(&config);
    let now = at("10:00");
    let mut engine = start!(world, now);
    let state_before = engine.state().clone();
    let problems_before = shown!(engine);
    world.take();

    let Request::Engine(message) = request(Command::AddRecentColor { color: C_NEW }, engine.config()) else {
        panic!("AddRecentColor asks the engine for new settings");
    };
    engine.handle(message, &now);
    let calls = world.take();

    let mut expected = config.clone();
    expected.recent_colors = vec![C_NEW, C_OTHER];
    assert_eq!(world.config_on_disk(), expected);
    assert_eq!(themes(&calls), Vec::<Theme>::new(), "no theme applied");
    assert_eq!(mutations(&calls), Vec::new(), "the desktop is not changed");
    assert_eq!(engine.state(), &state_before, "state unchanged");
    assert_eq!(shown!(engine), problems_before, "problems unchanged");
}

#[test]
fn recent_color_settings_keep_normal_theme_retry() {
    use yaw_core::contract::{Command, Request, request};

    let config = light_color_config();
    let world = World::with(&config);
    world.fail(Op::ApplyTheme, Failure::short_lived(FailureCause::NotReady));
    let now = at("10:00");
    let mut engine = start!(world, now);
    assert_ne!(
        engine.state().last_applied.theme,
        Some(Theme::Light),
        "the first theme apply failed"
    );
    world.take();

    let Request::Engine(message) = request(Command::AddRecentColor { color: C_NEW }, engine.config()) else {
        panic!("AddRecentColor asks the engine for new settings");
    };
    engine.handle(message, &now);
    let calls = world.take();

    let mut expected = config.clone();
    expected.recent_colors = vec![C_NEW, C_OTHER];
    assert_eq!(themes(&calls), vec![Theme::Light], "the theme is retried");
    assert_eq!(engine.state().last_applied.theme, Some(Theme::Light));
    assert_eq!(world.config_on_disk(), expected);
}
