#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! The snapshot fixtures of the window's browser mode (DESIGN.md §4.3): the real engine on the
//! fakes builds five states, this test checks what each one shows and writes it to
//! `ui/src/contract/fixtures/<name>.json`. Every `cargo test` rewrites them, so the clean-tree
//! check fails when a committed fixture is stale.
//!
//! Fixed date, UTC, forward-slash placeholder paths and deterministic randomness, so the bytes are
//! the same on every OS. The contract and the engine are imported inside the test.

#[macro_use]
mod engine_support;

use std::path::Path;

use engine_support::*;
use serde_json::Value;
use yaw_core::appearance::{Color, Fit, Theme};
use yaw_core::config::{Background, Config, Interval, Mode, Source};
use yaw_core::interfaces::PictureFormat;
use yaw_core::problems::Problem;
use yaw_core::state::{Shown, SlideshowState, State};

/// The Dark color slideshow of DESIGN.md §7.
const DARK_COLORS: [Color; 4] = [
    Color::rgb(0x1E, 0x3A, 0x8A),
    Color::rgb(0x4C, 0x4A, 0x48),
    Color::BLACK,
    Color::rgb(0x5C, 0x40, 0x33),
];

const NAMES: [&str; 5] = [
    "normal.json",
    "paused.json",
    "manual-switch.json",
    "missing-folder.json",
    "broken-config.json",
];

/// Schedule 08:00/17:00. Light: a one-minute, in-order picture slideshow of Day (Fill, white). Dark:
/// a two-minute, in-order color slideshow. Single pictures unset; everything else default.
fn normal_config() -> Config {
    let mut light = Background::defaults(Theme::Light);
    light.source = Source::Picture;
    light.mode = Mode::Slideshow;
    light.picture_slideshow.folder = Some(path(DAY));
    light.picture_slideshow.include_subfolders = false;
    light.picture_slideshow.interval_minutes = Interval::new(1).unwrap();
    light.picture_slideshow.shuffle = false;
    let mut dark = Background::defaults(Theme::Dark);
    dark.source = Source::Color;
    dark.mode = Mode::Slideshow;
    dark.color_slideshow.colors = DARK_COLORS.to_vec();
    dark.color_slideshow.interval_minutes = Interval::new(2).unwrap();
    dark.color_slideshow.shuffle = false;
    set_bg(set_bg(config(), Theme::Light, light), Theme::Dark, dark)
}

/// Dark's first color, shown at 13:45, so Dark has a current color and keeps it on a switch.
fn normal_state() -> State {
    let mut state = State::default();
    state.slideshows.shared.dark.color = SlideshowState {
        current: Some(Shown {
            item: DARK_COLORS[0],
            at: at("13:45").timestamp(),
        }),
        bag: Vec::new(),
    };
    state
}

/// The normal world: HDR supported, Day holds a.jpg, b.jpg and an HDR c.jxr.
fn normal_world() -> World {
    let mut world = World::seeded(&normal_config(), &normal_state(), original_desktop());
    world.hdr = true;
    world
        .folder
        .put(&path(DAY), vec![day("a.jpg"), day("b.jpg"), day("c.jxr")]);
    world.set_check(&day("c.jxr"), Ok(PictureFormat::JpegXr));
    world
}

/// Every string under `value`.
fn strings(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::Object(object) => object.values().for_each(|inner| strings(inner, out)),
        Value::Array(items) => items.iter().for_each(|inner| strings(inner, out)),
        Value::String(text) => out.push(text.clone()),
        _ => {}
    }
}

#[test]
#[allow(clippy::disallowed_methods)]
fn write_browser_snapshots_from_real_engine() {
    use yaw_core::contract::{
        Current, PictureCount, ProblemKind, ProblemPlace, ProblemView, Snapshot, Status,
    };
    use yaw_core::engine::Message;
    use yaw_core::manual_control::{Action, PauseKind};

    let now = at("13:45");
    let light_picture = Current::Picture {
        path: day("a.jpg"),
        fit: Fit::Fill,
        fill: Color::WHITE,
    };
    let dark_color = Current::Color {
        value: DARK_COLORS[0],
    };
    let light_count = Some(PictureCount { pictures: 3, hdr: 1 });
    let status = |theme, manual, paused, text: &str, tray: &str| Status {
        theme,
        manual,
        paused,
        text: text.to_string(),
        tray: tray.to_string(),
    };
    let mut fixtures: Vec<(&str, Snapshot)> = Vec::new();

    // normal: Light's slideshow on screen with its count, Dark's saved color, no problems.
    let world = normal_world();
    let engine = start!(world, now);
    let snapshot = engine.snapshot(&now);
    assert_eq!(snapshot.config, normal_config());
    assert_eq!(
        snapshot.status,
        status(
            Theme::Light,
            false,
            false,
            "Light now. Dark starts at 17:00, in 3 h 15 min.",
            "Light until 17:00"
        )
    );
    assert_eq!(snapshot.light.current, light_picture);
    assert_eq!(snapshot.light.pictures, light_count);
    assert_eq!(snapshot.dark.current, dark_color);
    assert_eq!(snapshot.dark.pictures, None);
    assert!(snapshot.problems.is_empty(), "{:?}", snapshot.problems);
    assert!(snapshot.capabilities.hdr);
    fixtures.push(("normal.json", snapshot));

    // paused: the normal state, paused until the next switch.
    let world = normal_world();
    let mut engine = start!(world, now);
    engine.handle(Message::Control(Action::Pause(PauseKind::NextSwitch)), &now);
    let snapshot = engine.snapshot(&now);
    assert_eq!(
        snapshot.status,
        status(
            Theme::Light,
            false,
            true,
            "Paused until the next switch at 17:00. Light and the current background stay as they are.",
            "Light, paused until the next switch at 17:00"
        )
    );
    assert_eq!(snapshot.light.current, light_picture);
    assert_eq!(snapshot.light.pictures, light_count);
    assert_eq!(snapshot.dark.current, dark_color);
    assert_eq!(snapshot.dark.pictures, None);
    assert!(snapshot.problems.is_empty(), "{:?}", snapshot.problems);
    fixtures.push(("paused.json", snapshot));

    // manual-switch: the normal state, switched to Dark now.
    let world = normal_world();
    let mut engine = start!(world, now);
    engine.handle(Message::Control(Action::SwitchNow(Theme::Dark)), &now);
    let snapshot = engine.snapshot(&now);
    assert_eq!(
        snapshot.status,
        status(
            Theme::Dark,
            true,
            false,
            "Dark now, switched manually. Light returns at 08:00, in 18 h 15 min.",
            "Dark until 08:00 (manual)"
        )
    );
    assert_eq!(snapshot.dark.current, dark_color);
    assert_eq!(snapshot.dark.pictures, None);
    assert_eq!(snapshot.light.current, light_picture);
    assert_eq!(snapshot.light.pictures, light_count, "Light's count is kept");
    assert!(snapshot.problems.is_empty(), "{:?}", snapshot.problems);
    fixtures.push(("manual-switch.json", snapshot));

    // missing-folder: Light's folder does not exist.
    let world = normal_world();
    world.folder.remove(&path(DAY));
    let engine = start!(world, now);
    let snapshot = engine.snapshot(&now);
    let missing = Problem::FolderMissing(light());
    assert_eq!(
        snapshot.problems,
        vec![ProblemView {
            kind: ProblemKind::FolderMissing,
            text: missing.text(),
            at: ProblemPlace::Background {
                theme: Theme::Light,
                display: None,
            },
            action: None,
        }]
    );
    assert_eq!(
        snapshot.problems[0].text,
        "This folder doesn't exist. The current background stays."
    );
    assert_eq!(snapshot.light.current, Current::Nothing);
    assert_eq!(snapshot.light.pictures, None);
    assert_eq!(snapshot.dark.current, dark_color);
    assert_eq!(snapshot.config, normal_config());
    assert_eq!(
        snapshot.status,
        status(
            Theme::Light,
            false,
            false,
            "Light now. Dark starts at 17:00, in 3 h 15 min.",
            "Light until 17:00"
        )
    );
    fixtures.push(("missing-folder.json", snapshot));

    // broken-config: config.json is not JSON; YAW runs on the defaults and says so.
    let mut world = World::new(None, Some(&State::default()), original_desktop());
    world.hdr = true;
    world.put_config_bytes(b"not json");
    let engine = start!(world, now);
    let snapshot = engine.snapshot(&now);
    assert_eq!(snapshot.config, Config::default());
    assert_eq!(
        snapshot.problems,
        vec![ProblemView {
            kind: ProblemKind::ConfigUnreadable,
            text: Problem::ConfigUnreadable.text(),
            at: ProblemPlace::Window,
            action: None,
        }]
    );
    assert_eq!(
        snapshot.status,
        status(
            Theme::Light,
            false,
            false,
            "Light now. Dark starts at 19:00, in 5 h 15 min.",
            "Light until 19:00"
        )
    );
    assert_eq!(snapshot.light.current, Current::Own);
    assert_eq!(snapshot.dark.current, Current::Own);
    assert_eq!(snapshot.light.pictures, None);
    assert_eq!(snapshot.dark.pictures, None);
    fixtures.push(("broken-config.json", snapshot));

    // Write them: pretty JSON with one trailing LF.
    let out = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("ui")
        .join("src")
        .join("contract")
        .join("fixtures");
    std::fs::create_dir_all(&out).unwrap();
    let mut written = Vec::new();
    for (name, snapshot) in &fixtures {
        let wire = serde_json::to_value(snapshot).unwrap();
        let mut paths = Vec::new();
        for part in ["config", "light", "dark"] {
            strings(&wire[part], &mut paths);
        }
        for text in &paths {
            assert!(!text.contains('\\'), "{name}: {text} uses forward slashes");
        }
        let mut text = serde_json::to_string_pretty(snapshot).unwrap();
        text.push('\n');
        std::fs::write(out.join(name), &text).unwrap();
        written.push(*name);
    }
    assert_eq!(written, NAMES);

    // Read them back: each is the engine's snapshot, LF only, ending with exactly one line break.
    for (name, snapshot) in &fixtures {
        let text = std::fs::read_to_string(out.join(name)).unwrap();
        assert!(text.ends_with("}\n"), "{name} ends with one line break");
        assert!(!text.contains('\r'), "{name} has LF line endings only");
        let value: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value, serde_json::to_value(snapshot).unwrap(), "{name}");
    }
}
