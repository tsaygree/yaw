#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! The `problems` snapshot fixture of the window's browser mode (DESIGN.md §4.3, §9.1): the real
//! engine on the fakes starts with a problem at every place (the notice at the top of the window,
//! the schedule, Light's background with its Open Settings action, and Start with Windows). This
//! test checks what the snapshot shows and writes it to `ui/src/contract/fixtures/problems.json`.
//! Every `cargo test` rewrites it, so the clean-tree check fails when the committed fixture is stale.
//!
//! Fixed date, UTC and no path in the snapshot, so the bytes are the same on every OS. The
//! contract and the engine are imported inside the test.

#[macro_use]
mod engine_support;

use std::collections::BTreeMap;
use std::path::Path;

use engine_support::*;
use serde_json::Value;
use yaw_core::appearance::{Color, Theme};
use yaw_core::config::Config;
use yaw_core::fakes::{FakeAutostart, Op};
use yaw_core::interfaces::{Failure, FailureCause};
use yaw_core::problems::Problem;
use yaw_core::state::{AppliedBackground, OwnBackground, State, WindowsRotation};

/// The recent color that loads; the one after it ("nope") is invalid.
const RECENT: Color = Color::rgb(0x1E, 0x3A, 0x8A);

/// Schedule 08:00/17:00. Light: "Don't change". Dark: the single color C_DARK.
fn problems_config() -> Config {
    set_bg(config(), Theme::Dark, color_bg(C_DARK))
}

/// YAW last applied Dark and showed C_DARK on A over the user's own background, which had
/// Windows Spotlight on.
fn problems_state() -> State {
    let mut state = State {
        own_background: Some(OwnBackground {
            rotation: Some(WindowsRotation::Spotlight),
            ..original_desktop()
        }),
        ..State::default()
    };
    state.last_applied.theme = Some(Theme::Dark);
    state
        .last_applied
        .backgrounds
        .insert(a(), AppliedBackground::Color { value: C_DARK });
    state
}

/// The screen as YAW left it: no picture on A, the color C_DARK.
fn problems_screen() -> OwnBackground {
    OwnBackground {
        pictures: BTreeMap::from([(a(), None)]),
        fit: PIC_FIT,
        color: C_DARK,
        rotation: None,
    }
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
fn write_problems_snapshot_from_real_engine() {
    use yaw_core::contract::{
        Current, ProblemAction, ProblemActionKind, ProblemKind, ProblemPlace, ProblemView, Status,
    };
    use yaw_core::engine::{Capabilities, Engine, Platform};

    let now = at("13:45");
    let mut world = World::seeded(&problems_config(), &problems_state(), problems_screen());
    world.hdr = true;
    // config.json with one invalid recent color: the notice at the top of the window.
    let mut file: Value = serde_json::from_slice(&config_bytes(&problems_config())).unwrap();
    file["recentColors"] = serde_json::json!(["#1E3A8A", "nope"]);
    world.put_config_bytes(serde_json::to_string_pretty(&file).unwrap().as_bytes());
    // Switching to Light fails for good: the schedule's problem.
    world.fail(Op::ApplyTheme, Failure::lasting(FailureCause::AccessDenied));
    // Registering to start with Windows fails for good: the toggle's problem.
    let autostart = FakeAutostart::new();
    autostart.fail_next(Failure::lasting(FailureCause::AccessDenied));

    let engine = Engine::start(
        Platform {
            theme: world.theme.clone(),
            wallpaper: world.wallpaper.clone(),
            folder: world.folder.clone(),
            store: world.store.clone(),
            autostart: Box::new(autostart.clone()),
        },
        world.random.clone(),
        Capabilities {
            hdr: world.hdr,
            ..Capabilities::default()
        },
        &now,
    );
    let snapshot = engine.snapshot(&now);

    let view = |problem: &Problem, kind, at, action| ProblemView {
        kind,
        text: problem.text(),
        at,
        action,
    };
    assert_eq!(
        snapshot.problems,
        vec![
            view(
                &Problem::InvalidValue("/recentColors/1".into()),
                ProblemKind::InvalidValue,
                ProblemPlace::Window,
                None
            ),
            view(
                &Problem::StartWithWindowsFailed,
                ProblemKind::StartWithWindowsFailed,
                ProblemPlace::StartWithWindows,
                None
            ),
            view(
                &Problem::SpotlightWasOn(light()),
                ProblemKind::SpotlightWasOn,
                ProblemPlace::Background {
                    theme: Theme::Light,
                    display: None,
                },
                Some(ProblemAction {
                    kind: ProblemActionKind::OpenBackgroundSettings,
                    label: "Open Settings".to_string(),
                })
            ),
            view(
                &Problem::ThemeNotApplied,
                ProblemKind::ThemeNotApplied,
                ProblemPlace::Schedule,
                None
            ),
        ]
    );
    assert_eq!(
        snapshot.problems[0].text,
        "The value at /recentColors/1 in config.json isn't valid, so YAW uses its default."
    );
    let expected = Config {
        recent_colors: vec![RECENT],
        ..problems_config()
    };
    assert_eq!(snapshot.config, expected);
    assert!(snapshot.config.start_with_windows);
    assert_eq!(
        snapshot.status,
        Status {
            theme: Theme::Light,
            manual: false,
            paused: false,
            text: "Light now. Dark starts at 17:00, in 3 h 15 min.".to_string(),
            tray: "Light until 17:00".to_string(),
        }
    );
    assert_eq!(snapshot.light.current, Current::Own);
    assert_eq!(snapshot.dark.current, Current::Color { value: C_DARK });
    assert_eq!(snapshot.light.pictures, None);
    assert_eq!(snapshot.dark.pictures, None);

    // Write it: pretty JSON with one trailing LF.
    let out = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("ui")
        .join("src")
        .join("contract")
        .join("fixtures");
    std::fs::create_dir_all(&out).unwrap();
    let wire = serde_json::to_value(&snapshot).unwrap();
    let mut texts = Vec::new();
    for part in ["config", "light", "dark"] {
        strings(&wire[part], &mut texts);
    }
    for text in &texts {
        assert!(!text.contains('\\'), "{text} uses forward slashes");
    }
    let mut text = serde_json::to_string_pretty(&snapshot).unwrap();
    text.push('\n');
    std::fs::write(out.join("problems.json"), &text).unwrap();

    // Read it back: the engine's snapshot, LF only, ending with exactly one line break.
    let text = std::fs::read_to_string(out.join("problems.json")).unwrap();
    assert!(text.ends_with("}\n"), "problems.json ends with one line break");
    assert!(!text.contains('\r'), "problems.json has LF line endings only");
    let value: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(value, wire);
}
