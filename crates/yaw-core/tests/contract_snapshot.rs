#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! The snapshot the window shows (DESIGN.md §4.3): its JSON shape, the status line and tray text, each
//! theme's current item and picture count, and the problems. The engine builds it on the fakes; taking
//! it reads the engine and changes nothing.
//!
//! The contract and the engine are imported inside each test (the engine macros too). All data is
//! synthetic: placeholder paths with forward slashes, UTC, fixed offsets or a POSIX zone rule.

#[macro_use]
mod engine_support;

use std::collections::BTreeSet;
use std::num::NonZeroU32;
use std::path::PathBuf;

use engine_support::*;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};
use serde::Serialize;
use serde_json::{Value, json};
use yaw_core::appearance::{Color, Fit, Theme};
use yaw_core::config::{Background, Config, Interval, Mode, Schedule, Source, TimeOfDay};
use yaw_core::engine::Message;
use yaw_core::fakes::{Call, Op};
use yaw_core::interfaces::{Failure, FailureCause, PictureFormat, StoreFile};
use yaw_core::manual_control::{Action, PauseKind};
use yaw_core::problems::{BackgroundSetting, Problem};
use yaw_core::state::{ManualSwitch, Pause, Shown, SlideshowState, State};

// ---------------------------------------------------------------------------------------------
// Helpers (existing APIs only; the contract's names appear inside the macros)
// ---------------------------------------------------------------------------------------------

/// The expected status, built where the macro expands.
macro_rules! status {
    ($theme:expr, $manual:expr, $paused:expr, $text:expr, $tray:expr) => {
        yaw_core::contract::Status {
            theme: $theme,
            manual: $manual,
            paused: $paused,
            text: $text.to_string(),
            tray: $tray.to_string(),
        }
    };
}

/// A theme's view in a snapshot.
macro_rules! view {
    ($snapshot:expr, $theme:expr) => {
        match $theme {
            Theme::Light => &$snapshot.light,
            Theme::Dark => &$snapshot.dark,
        }
    };
}

/// The status of a fresh engine on `config`'s world, started and read at `now`.
macro_rules! status_at {
    ($config:expr, $now:expr) => {{
        let world = World::with(&$config);
        let now: ZonedDateTime = $now;
        let engine = start!(world, now);
        engine.snapshot(&now).status
    }};
}

fn to_json<T: Serialize>(value: &T) -> Value {
    serde_json::to_value(value).unwrap()
}

fn keys(value: &Value) -> BTreeSet<String> {
    value
        .as_object()
        .unwrap_or_else(|| panic!("{value} is an object"))
        .keys()
        .cloned()
        .collect()
}

fn names(list: &[&str]) -> BTreeSet<String> {
    list.iter().map(|name| name.to_string()).collect()
}

fn n(count: u32) -> NonZeroU32 {
    NonZeroU32::new(count).unwrap()
}

fn time(text: &str) -> TimeOfDay {
    text.parse().unwrap()
}

fn other(theme: Theme) -> Theme {
    match theme {
        Theme::Light => Theme::Dark,
        Theme::Dark => Theme::Light,
    }
}

fn max_utc() -> ZonedDateTime {
    Timestamp::MAX.to_zoned_datetime(TimeZone::UTC)
}

/// A slideshow folder, whether subfolders count, the saved picture and the picture it shows.
type PictureCase = (Option<&'static str>, bool, Option<PathBuf>, Option<PathBuf>);

fn shown<T>(item: T, at_time: &str) -> SlideshowState<T> {
    SlideshowState {
        current: Some(Shown {
            item,
            at: at(at_time).timestamp(),
        }),
        bag: Vec::new(),
    }
}

/// Every object key and every string anywhere in `value`.
fn walk(value: &Value, keys: &mut Vec<String>, strings: &mut Vec<String>, numbers: &mut Vec<Value>) {
    match value {
        Value::Object(object) => {
            for (key, inner) in object {
                keys.push(key.clone());
                walk(inner, keys, strings, numbers);
            }
        }
        Value::Array(items) => {
            for inner in items {
                walk(inner, keys, strings, numbers);
            }
        }
        Value::String(text) => strings.push(text.clone()),
        Value::Number(_) => numbers.push(value.clone()),
        _ => {}
    }
}

/// Light's picture slideshow of Day, everything else on "Don't change".
fn light_slides() -> Config {
    set_bg(config(), Theme::Light, slides_bg(DAY))
}

/// `light_slides` with Light's background changed by `change`.
fn light_changed(change: impl FnOnce(&mut Background)) -> Config {
    let mut config = light_slides();
    change(&mut config.light.background);
    config
}

// ---------------------------------------------------------------------------------------------
// The JSON shape
// ---------------------------------------------------------------------------------------------

#[test]
fn snapshot_wire_shape_includes_config_and_capabilities() {
    let mut light = own_bg();
    light.picture.path = Some(path(P));
    light.picture_slideshow.folder = Some(path(DAY));
    let mut dark = Background::defaults(Theme::Dark);
    dark.picture_slideshow.folder = Some(path(NIGHT));
    let cfg = set_bg(set_bg(config(), Theme::Light, light), Theme::Dark, dark);

    let mut world = World::with(&cfg);
    world.hdr = true;
    let now = at("13:45:59");
    let mut engine = start!(world, now);
    engine.record_recovery();
    let snapshot = engine.snapshot(&now);

    assert_eq!(snapshot.version, env!("CARGO_PKG_VERSION"));
    assert_eq!(snapshot.time, TimeOfDay::new(13, 45).unwrap());
    assert_eq!(snapshot.config, cfg);
    assert!(snapshot.capabilities.hdr);

    let wire = to_json(&snapshot);
    assert_eq!(
        keys(&wire),
        names(&[
            "version",
            "time",
            "config",
            "status",
            "light",
            "dark",
            "displays",
            "problems",
            "capabilities",
            "revision"
        ])
    );
    assert_eq!(wire["displays"], json!([]));
    // A snapshot read straight from the engine has revision 0; the shell sets the real one.
    assert_eq!(wire["revision"], json!(0));
    assert_eq!(wire["version"], json!(env!("CARGO_PKG_VERSION")));
    assert_eq!(wire["time"], json!("13:45"));
    assert_eq!(wire["config"], to_json(&cfg));
    assert_eq!(wire["config"], to_json(engine.config()));
    assert!(wire["config"].get("version").is_none(), "no file version");
    assert_eq!(wire["capabilities"], json!({ "hdr": true, "webp": "works" }));
    assert_eq!(
        keys(&wire["status"]),
        names(&["theme", "manual", "paused", "text", "tray"])
    );
    assert_eq!(wire["status"]["theme"], json!("light"));
    for theme in ["light", "dark"] {
        assert_eq!(keys(&wire[theme]), names(&["current", "pictures"]), "{theme}");
        // Unknown counts are present as null, never left out.
        assert_eq!(wire[theme]["pictures"], Value::Null, "{theme}");
        assert_eq!(wire[theme]["current"], json!({ "kind": "own" }), "{theme}");
    }
    // Paths in the configuration are display strings; a missing one is null.
    assert_eq!(wire["config"]["light"]["background"]["picture"]["path"], json!(P));
    assert_eq!(
        wire["config"]["light"]["background"]["pictureSlideshow"]["folder"],
        json!(DAY)
    );
    assert_eq!(
        wire["config"]["dark"]["background"]["picture"]["path"],
        Value::Null
    );
    assert_eq!(
        wire["config"]["dark"]["background"]["pictureSlideshow"]["folder"],
        json!(NIGHT)
    );
    // A problem without a button has action null.
    let problems = wire["problems"].as_array().unwrap();
    assert_eq!(problems.len(), 1);
    assert_eq!(keys(&problems[0]), names(&["kind", "text", "at", "action"]));
    assert_eq!(problems[0]["kind"], json!("internalErrorRecovered"));
    assert_eq!(problems[0]["at"], json!({ "kind": "window" }));
    assert_eq!(problems[0]["action"], Value::Null);

    // No runtime state, no timestamp and no integer wider than 32 bits.
    let (mut all_keys, mut strings, mut numbers) = (Vec::new(), Vec::new(), Vec::new());
    walk(&wire, &mut all_keys, &mut strings, &mut numbers);
    for forbidden in [
        "slideshows",
        "manualSwitch",
        "pause",
        "lastApplied",
        "ownBackground",
        "since",
        "until",
        "bag",
        "nextCheck",
    ] {
        assert!(
            !all_keys.iter().any(|key| key == forbidden),
            "{forbidden} in {wire}"
        );
    }
    for text in &strings {
        assert!(text.parse::<Timestamp>().is_err(), "timestamp {text} in {wire}");
    }
    for number in &numbers {
        let value = number
            .as_u64()
            .unwrap_or_else(|| panic!("{number} is a whole number"));
        assert!(value <= u64::from(u32::MAX), "{number} fits in 32 bits");
    }

    // Without HDR support.
    let world = World::with(&cfg);
    let engine = start!(world, now);
    assert_eq!(
        to_json(&engine.snapshot(&now))["capabilities"],
        json!({ "hdr": false, "webp": "works" })
    );
}

// ---------------------------------------------------------------------------------------------
// Status
// ---------------------------------------------------------------------------------------------

#[test]
fn snapshot_scheduled_status_and_boundaries() {
    let cases = [
        (
            at("13:45"),
            status!(
                Theme::Light,
                false,
                false,
                "Light now. Dark starts at 17:00, in 3 h 15 min.",
                "Light until 17:00"
            ),
        ),
        (
            at("08:00"),
            status!(
                Theme::Light,
                false,
                false,
                "Light now. Dark starts at 17:00, in 9 h 0 min.",
                "Light until 17:00"
            ),
        ),
        (
            at("17:00"),
            status!(
                Theme::Dark,
                false,
                false,
                "Dark now. Light starts at 08:00, in 15 h 0 min.",
                "Dark until 08:00"
            ),
        ),
        (
            next_day("00:00"),
            status!(
                Theme::Dark,
                false,
                false,
                "Dark now. Light starts at 08:00, in 8 h 0 min.",
                "Dark until 08:00"
            ),
        ),
    ];
    for (now, expected) in cases {
        let label = now.to_string();
        assert_eq!(status_at!(config(), now), expected, "{label}");
    }

    // The JSON names of the status.
    let world = World::with(&config());
    let now = at("13:45");
    let engine = start!(world, now);
    assert_eq!(
        to_json(&engine.snapshot(&now).status),
        json!({
            "theme": "light",
            "manual": false,
            "paused": false,
            "text": "Light now. Dark starts at 17:00, in 3 h 15 min.",
            "tray": "Light until 17:00"
        })
    );
}

#[test]
fn snapshot_duration_rounds_up_elapsed_minutes() {
    let cases = [
        ("16:01:00", "59 min"),
        ("16:00:00", "1 h 0 min"),
        ("15:59:00", "1 h 1 min"),
        ("16:00:01", "1 h 0 min"),
        ("16:59:59.999999999", "1 min"),
    ];
    for (clock, duration) in cases {
        let expected = status!(
            Theme::Light,
            false,
            false,
            format!("Light now. Dark starts at 17:00, in {duration}."),
            "Light until 17:00"
        );
        assert_eq!(status_at!(config(), at(clock)), expected, "{clock}");
    }
}

#[test]
fn snapshot_uses_local_zone_and_elapsed_dst_time() {
    // 13:45 UTC is 16:45 at +03:00; the schedule is local.
    let now = in_offset(&at("13:45"), 3);
    let world = World::with(&config());
    let engine = start!(world, now);
    let snapshot = engine.snapshot(&now);
    assert_eq!(
        snapshot.status,
        status!(
            Theme::Light,
            false,
            false,
            "Light now. Dark starts at 17:00, in 15 min.",
            "Light until 17:00"
        )
    );
    assert_eq!(snapshot.time, time("16:45"));
    assert_eq!(to_json(&snapshot)["time"], json!("16:45"));

    // US Eastern, spring forward at 02:00 on 2026-03-08. At 01:30 local, Dark at 04:00 local is
    // 1 h 30 min of elapsed time away, not the 2 h 30 min the wall clock suggests.
    let zone = TimeZone::posix("EST5EDT,M3.2.0/2,M11.1.0/2").unwrap();
    let now = ts("2026-03-08T06:30:00Z").to_zoned_datetime(zone);
    assert_eq!((now.hour(), now.minute()), (1, 30));
    let cfg = Config {
        schedule: Schedule {
            light_start: time("00:00"),
            dark_start: time("04:00"),
        },
        ..Config::default()
    };
    let world = World::with(&cfg);
    let engine = start!(world, now);
    let snapshot = engine.snapshot(&now);
    assert_eq!(
        snapshot.status,
        status!(
            Theme::Light,
            false,
            false,
            "Light now. Dark starts at 04:00, in 1 h 30 min.",
            "Light until 04:00"
        )
    );
    assert_eq!(snapshot.time, time("01:30"));
}

#[test]
fn snapshot_manual_status_uses_actual_return() {
    // Switching to Dark in a Light period ends at 17:00, when the schedule gives Dark anyway: Light
    // returns at 08:00 the next day.
    let world = World::with(&config());
    let now = at("13:45");
    let mut engine = start!(world, now);
    engine.handle(Message::Control(Action::SwitchNow(Theme::Dark)), &now);
    assert_eq!(
        engine.snapshot(&now).status,
        status!(
            Theme::Dark,
            true,
            false,
            "Dark now, switched manually. Light returns at 08:00, in 18 h 15 min.",
            "Dark until 08:00 (manual)"
        )
    );

    let five = at("17:00");
    engine.handle(Message::Tick, &five);
    assert_eq!(
        engine.snapshot(&five).status,
        status!(
            Theme::Dark,
            false,
            false,
            "Dark now. Light starts at 08:00, in 15 h 0 min.",
            "Dark until 08:00"
        )
    );

    let morning = next_day("08:00");
    engine.handle(Message::Tick, &morning);
    assert_eq!(
        engine.snapshot(&morning).status,
        status!(
            Theme::Light,
            false,
            false,
            "Light now. Dark starts at 17:00, in 9 h 0 min.",
            "Light until 17:00"
        )
    );

    // Switching to Light in a Dark period ends at 08:00, when the schedule gives Light anyway: Dark
    // returns at 17:00 the next day.
    let world = World::with(&config());
    let now = at("20:00");
    let mut engine = start!(world, now);
    engine.handle(Message::Control(Action::SwitchNow(Theme::Light)), &now);
    assert_eq!(
        engine.snapshot(&now).status,
        status!(
            Theme::Light,
            true,
            false,
            "Light now, switched manually. Dark returns at 17:00, in 21 h 0 min.",
            "Light until 17:00 (manual)"
        )
    );
}

#[test]
fn snapshot_pause_texts_and_priority() {
    let cases = [
        (PauseKind::OneHour, "until 14:45"),
        (PauseKind::NextSwitch, "until the next switch at 17:00"),
        (PauseKind::UntilResumed, "until you resume"),
    ];
    for (kind, until) in cases {
        let world = World::with(&config());
        let now = at("13:45");
        let mut engine = start!(world, now);
        engine.handle(Message::Control(Action::Pause(kind)), &now);
        assert_eq!(
            engine.snapshot(&now).status,
            status!(
                Theme::Light,
                false,
                true,
                format!("Paused {until}. Light and the current background stay as they are."),
                format!("Light, paused {until}")
            ),
            "{kind:?}"
        );
    }

    // A pause wins over a manual switch in the texts; both flags stay accurate.
    let world = World::with(&config());
    let now = at("13:45");
    let mut engine = start!(world, now);
    engine.handle(Message::Control(Action::SwitchNow(Theme::Dark)), &now);
    engine.handle(Message::Control(Action::Pause(PauseKind::UntilResumed)), &now);
    assert_eq!(
        engine.snapshot(&now).status,
        status!(
            Theme::Dark,
            true,
            true,
            "Paused until you resume. Dark and the current background stay as they are.",
            "Dark, paused until you resume"
        )
    );
    // Resuming brings back the manual switch's text.
    engine.handle(Message::Control(Action::Resume), &now);
    assert_eq!(
        engine.snapshot(&now).status,
        status!(
            Theme::Dark,
            true,
            false,
            "Dark now, switched manually. Light returns at 08:00, in 18 h 15 min.",
            "Dark until 08:00 (manual)"
        )
    );

    // Switching while paused applies the theme once and keeps the pause; switching back to the
    // scheduled theme ends the manual switch.
    let world = World::with(&config());
    let mut engine = start!(world, now);
    engine.handle(Message::Control(Action::Pause(PauseKind::UntilResumed)), &now);
    engine.handle(Message::Control(Action::SwitchNow(Theme::Dark)), &now);
    assert_eq!(
        engine.snapshot(&now).status,
        status!(
            Theme::Dark,
            true,
            true,
            "Paused until you resume. Dark and the current background stay as they are.",
            "Dark, paused until you resume"
        )
    );
    engine.handle(Message::Control(Action::SwitchNow(Theme::Light)), &now);
    assert_eq!(engine.state().last_applied.theme, Some(Theme::Light));
    assert_eq!(
        engine.snapshot(&now).status,
        status!(
            Theme::Light,
            false,
            true,
            "Paused until you resume. Light and the current background stay as they are.",
            "Light, paused until you resume"
        )
    );
    engine.handle(Message::Control(Action::Resume), &now);
    assert_eq!(
        engine.snapshot(&now).status,
        status!(
            Theme::Light,
            false,
            false,
            "Light now. Dark starts at 17:00, in 3 h 15 min.",
            "Light until 17:00"
        )
    );
}

#[test]
fn snapshot_pause_keeps_last_applied_theme() {
    // Paused with Light on screen: after 17:00 the desired theme is Dark, but Light stays.
    let world = World::with(&config());
    let mut engine = start!(world, at("16:59"));
    engine.handle(
        Message::Control(Action::Pause(PauseKind::UntilResumed)),
        &at("16:59"),
    );
    let later = at("17:01");
    engine.handle(Message::Tick, &later);
    assert_eq!(engine.state().last_applied.theme, Some(Theme::Light));
    assert_eq!(
        engine.snapshot(&later).status,
        status!(
            Theme::Light,
            false,
            true,
            "Paused until you resume. Light and the current background stay as they are.",
            "Light, paused until you resume"
        )
    );

    // Paused before any theme was applied: the desired theme is shown.
    let state = State {
        pause: Some(Pause::UntilResumed),
        ..State::default()
    };
    let world = World::seeded(&config(), &state, original_desktop());
    let now = at("17:30");
    let engine = start!(world, now);
    assert_eq!(engine.state().pause, Some(Pause::UntilResumed));
    assert_eq!(engine.state().last_applied.theme, None);
    let before = engine.state().clone();
    assert_eq!(
        engine.snapshot(&now).status,
        status!(
            Theme::Dark,
            false,
            true,
            "Paused until you resume. Dark and the current background stay as they are.",
            "Dark, paused until you resume"
        )
    );
    assert_eq!(
        engine.state(),
        &before,
        "the snapshot writes no theme into the state"
    );
}

#[test]
fn snapshot_rules_expire_at_their_exclusive_end() {
    // One hour from 13:45 ends at 14:45.
    let world = World::with(&config());
    let now = at("13:45");
    let mut engine = start!(world, now);
    engine.handle(Message::Control(Action::Pause(PauseKind::OneHour)), &now);
    let almost = at("14:44:59");
    engine.handle(Message::Tick, &almost);
    assert_eq!(
        engine.snapshot(&almost).status,
        status!(
            Theme::Light,
            false,
            true,
            "Paused until 14:45. Light and the current background stay as they are.",
            "Light, paused until 14:45"
        )
    );
    let end = at("14:45");
    engine.handle(Message::Tick, &end);
    assert_eq!(
        engine.snapshot(&end).status,
        status!(
            Theme::Light,
            false,
            false,
            "Light now. Dark starts at 17:00, in 2 h 15 min.",
            "Light until 17:00"
        )
    );

    // Until the next switch ends at 17:00.
    let world = World::with(&config());
    let mut engine = start!(world, now);
    engine.handle(Message::Control(Action::Pause(PauseKind::NextSwitch)), &now);
    let almost = at("16:59:59");
    engine.handle(Message::Tick, &almost);
    assert!(engine.snapshot(&almost).status.paused);
    let end = at("17:00");
    engine.handle(Message::Tick, &end);
    assert_eq!(
        engine.snapshot(&end).status,
        status!(
            Theme::Dark,
            false,
            false,
            "Dark now. Light starts at 08:00, in 15 h 0 min.",
            "Dark until 08:00"
        )
    );

    // A manual switch ends at its scheduled boundary too.
    let world = World::with(&config());
    let mut engine = start!(world, now);
    engine.handle(Message::Control(Action::SwitchNow(Theme::Dark)), &now);
    let almost = at("16:59:59");
    engine.handle(Message::Tick, &almost);
    assert!(engine.snapshot(&almost).status.manual);
    let end = at("17:00");
    engine.handle(Message::Tick, &end);
    assert!(!engine.snapshot(&end).status.manual);
}

#[test]
fn snapshot_range_end_fallbacks() {
    // At the end of the supported range there is no later scheduled switch (Timestamp::MAX is 22:00 UTC).
    let now = max_utc();
    let world = World::with(&config());
    let engine = start!(world, now);
    let snapshot = engine.snapshot(&now);
    assert_eq!(
        snapshot.status,
        status!(Theme::Dark, false, false, "Dark now.", "Dark")
    );
    assert_eq!(snapshot.time, time("22:00"));

    // A manual switch anchored at the end has no end either.
    let manual = ManualSwitch {
        theme: Theme::Light,
        since: Timestamp::MAX,
    };
    let state = State {
        manual_switch: Some(manual),
        ..State::default()
    };
    let world = World::seeded(&config(), &state, original_desktop());
    let engine = start!(world, now);
    assert_eq!(
        engine.state().manual_switch,
        Some(manual),
        "the rule stays in effect"
    );
    assert_eq!(
        engine.snapshot(&now).status,
        status!(
            Theme::Light,
            true,
            false,
            "Light now, switched manually.",
            "Light (manual)"
        )
    );

    // Pauses: until the next switch, which never comes, and until resumed.
    let cases = [
        (
            Pause::NextSwitch {
                since: Timestamp::MAX,
            },
            "until the next switch",
        ),
        (Pause::UntilResumed, "until you resume"),
    ];
    for (pause, until) in cases {
        let state = State {
            pause: Some(pause),
            ..State::default()
        };
        let world = World::seeded(&config(), &state, original_desktop());
        let engine = start!(world, now);
        assert_eq!(engine.state().pause, Some(pause), "the rule stays in effect");
        assert_eq!(
            engine.snapshot(&now).status,
            status!(
                Theme::Dark,
                false,
                true,
                format!("Paused {until}. Dark and the current background stay as they are."),
                format!("Dark, paused {until}")
            ),
            "{pause:?}"
        );
    }
}

// ---------------------------------------------------------------------------------------------
// Current item
// ---------------------------------------------------------------------------------------------

#[test]
fn snapshot_current_single_backgrounds() {
    use yaw_core::contract::Current;

    let mut no_path = picture_bg(P);
    no_path.picture.path = None;
    let mut own_slideshow = slides_bg(DAY);
    own_slideshow.source = Source::None;

    for theme in [Theme::Light, Theme::Dark] {
        // Values go on the theme that is not on now, so applying the desktop does not interfere.
        let now = match theme {
            Theme::Light => at("20:00"),
            Theme::Dark => at("13:45"),
        };
        let cases = vec![
            (own_bg(), Current::Own, json!({ "kind": "own" })),
            (own_slideshow.clone(), Current::Own, json!({ "kind": "own" })),
            (
                color_bg(C_NEW),
                Current::Color { value: C_NEW },
                json!({ "kind": "color", "value": "#445566" }),
            ),
            (
                picture_bg(P),
                Current::Picture {
                    path: path(P),
                    fit: PIC_FIT,
                    fill: PIC_FILL,
                },
                json!({ "kind": "picture", "path": P, "fit": "fit", "fill": "#202122" }),
            ),
            (no_path.clone(), Current::Nothing, json!({ "kind": "nothing" })),
        ];
        for (background, expected, wire) in cases {
            let cfg = set_bg(
                set_bg(config(), theme, background.clone()),
                other(theme),
                color_bg(C_OTHER),
            );
            let world = World::with(&cfg);
            let engine = start!(world, now);
            let snapshot = engine.snapshot(&now);
            assert_eq!(
                view!(snapshot, theme).current,
                expected,
                "{theme:?} {background:?}"
            );
            assert_eq!(to_json(&view!(snapshot, theme).current), wire, "{theme:?}");
            assert_eq!(view!(snapshot, theme).pictures, None, "{theme:?}");
            assert_eq!(
                view!(snapshot, other(theme)).current,
                Current::Color { value: C_OTHER },
                "{theme:?}: the other theme"
            );
        }
    }
}

#[test]
fn snapshot_current_slideshow_items_and_stale_values() {
    use yaw_core::contract::Current;

    // Dark is not on at 13:45, so its saved slots are only read.
    let now = at("13:45");
    let nested = path(&format!("{NIGHT}/sub/e.jpg"));
    let picture_cases: Vec<PictureCase> = vec![
        (Some(NIGHT), false, Some(night("c.jpg")), Some(night("c.jpg"))),
        (Some(NIGHT), true, Some(night("c.jpg")), Some(night("c.jpg"))),
        (Some(NIGHT), false, Some(nested.clone()), None),
        (Some(NIGHT), true, Some(nested.clone()), Some(nested.clone())),
        (Some(NIGHT), false, Some(day("a.jpg")), None),
        (Some(NIGHT), true, Some(day("a.jpg")), None),
        (
            Some(NIGHT),
            true,
            Some(path("C:/Users/you/Pictures/Night2/x.jpg")),
            None,
        ),
        (
            Some(NIGHT),
            false,
            Some(path("C:/Users/you/Pictures/Nightfall.jpg")),
            None,
        ),
        (None, false, Some(night("c.jpg")), None),
        (None, true, Some(night("c.jpg")), None),
        (Some(NIGHT), false, Some(path(NIGHT)), None),
        (Some(NIGHT), true, Some(path(NIGHT)), None),
        (Some(NIGHT), false, None, None),
        (Some(NIGHT), true, None, None),
    ];
    for (folder, subfolders, saved, expected) in picture_cases {
        let label = format!("{folder:?} {subfolders} {saved:?}");
        let mut background = slides_bg(NIGHT);
        background.picture_slideshow.folder = folder.map(path);
        background.picture_slideshow.include_subfolders = subfolders;
        let cfg = set_bg(config(), Theme::Dark, background);
        let mut state = State::default();
        state.slideshows.shared.dark.picture = SlideshowState {
            current: saved.map(|item| Shown {
                item,
                at: at("13:00").timestamp(),
            }),
            bag: Vec::new(),
        };
        let world = World::seeded(&cfg, &state, original_desktop());
        let engine = start!(world, now);
        let snapshot = engine.snapshot(&now);
        let expected = match expected {
            Some(path) => Current::Picture {
                path,
                fit: SLIDE_FIT,
                fill: SLIDE_FILL,
            },
            None => Current::Nothing,
        };
        assert_eq!(snapshot.dark.current, expected, "{label}");
        assert_eq!(
            engine.state().slideshows.shared.dark,
            state.slideshows.shared.dark,
            "{label}: saved slot unchanged"
        );
    }

    // The JSON of a slideshow picture.
    let cfg = set_bg(config(), Theme::Dark, slides_bg(NIGHT));
    let mut state = State::default();
    state.slideshows.shared.dark.picture = shown(night("c.jpg"), "13:00");
    let world = World::seeded(&cfg, &state, original_desktop());
    let engine = start!(world, now);
    assert_eq!(
        to_json(&engine.snapshot(&now).dark.current),
        json!({
            "kind": "picture",
            "path": format!("{NIGHT}/c.jpg"),
            "fit": "stretch",
            "fill": "#303132"
        })
    );

    // Color slideshows.
    let color_cases: Vec<(Vec<Color>, Option<Color>, Option<Color>)> = vec![
        (vec![C_DARK, C_NEW], Some(C_NEW), Some(C_NEW)),
        (vec![C_DARK, C_NEW], Some(C_OTHER), None),
        (Vec::new(), Some(C_NEW), None),
        (vec![C_DARK, C_NEW], None, None),
    ];
    for (colors, saved, expected) in color_cases {
        let label = format!("{colors:?} {saved:?}");
        let cfg = set_bg(config(), Theme::Dark, color_slides_bg(&colors));
        let mut state = State::default();
        state.slideshows.shared.dark.color = SlideshowState {
            current: saved.map(|item| Shown {
                item,
                at: at("13:00").timestamp(),
            }),
            bag: Vec::new(),
        };
        let world = World::seeded(&cfg, &state, original_desktop());
        let engine = start!(world, now);
        let snapshot = engine.snapshot(&now);
        let expected = match expected {
            Some(value) => Current::Color { value },
            None => Current::Nothing,
        };
        assert_eq!(snapshot.dark.current, expected, "{label}");
        assert_eq!(snapshot.dark.pictures, None, "{label}");
        assert_eq!(
            engine.state().slideshows.shared.dark,
            state.slideshows.shared.dark,
            "{label}: saved slot unchanged"
        );
    }
}

// ---------------------------------------------------------------------------------------------
// Picture counts
// ---------------------------------------------------------------------------------------------

#[test]
fn snapshot_counts_match_successful_scan() {
    use yaw_core::contract::{PictureCount, ProblemView};

    let cfg = set_bg(light_slides(), Theme::Dark, slides_bg(NIGHT));
    let files = vec![
        day("a.jpg"),
        day("b.PNG"),
        day("c.JXR"),
        day("ignored.txt"),
        day("a.jpg"),
    ];
    let now = at("13:45");

    // HDR supported: three pictures, one of them HDR. Dark's folder was not scanned.
    let mut world = World::with(&cfg);
    world.hdr = true;
    world.folder.put(&path(DAY), files.clone());
    let engine = start!(world, now);
    world.take();
    let snapshot = engine.snapshot(&now);
    assert_eq!(
        world.calls(),
        Vec::<Call>::new(),
        "no scan or check for the snapshot"
    );
    assert_eq!(
        snapshot.light.pictures,
        Some(PictureCount { pictures: 3, hdr: 1 })
    );
    assert_eq!(snapshot.dark.pictures, None);
    assert!(snapshot.problems.is_empty(), "{:?}", snapshot.problems);
    let wire = to_json(&snapshot);
    assert_eq!(wire["light"]["pictures"], json!({ "pictures": 3, "hdr": 1 }));
    assert_eq!(wire["dark"]["pictures"], Value::Null);

    // Without HDR support the .jxr is not counted and stays a problem.
    let world = World::with(&cfg);
    world.folder.put(&path(DAY), files);
    let engine = start!(world, now);
    world.take();
    let snapshot = engine.snapshot(&now);
    assert_eq!(world.calls(), Vec::<Call>::new());
    assert_eq!(
        snapshot.light.pictures,
        Some(PictureCount { pictures: 2, hdr: 0 })
    );
    assert_eq!(
        snapshot.problems,
        vec![ProblemView::from(&Problem::HdrNeedsNewerWindows(light(), n(1)))]
    );

    // An empty folder was scanned successfully: zero pictures, and the folder problem.
    let world = World::with(&cfg);
    world.folder.put(&path(DAY), Vec::new());
    let engine = start!(world, now);
    world.take();
    let snapshot = engine.snapshot(&now);
    assert_eq!(world.calls(), Vec::<Call>::new());
    assert_eq!(
        snapshot.light.pictures,
        Some(PictureCount { pictures: 0, hdr: 0 })
    );
    assert_eq!(
        snapshot.problems,
        vec![ProblemView::from(&Problem::FolderEmpty(light()))]
    );
}

#[test]
fn snapshot_failed_rescan_clears_count() {
    use yaw_core::contract::{Current, PictureCount, ProblemView};

    let cases = [
        (FailureCause::NotFound, Problem::FolderMissing(light())),
        (FailureCause::AccessDenied, Problem::FolderUnreadable(light())),
    ];
    for (cause, problem) in cases {
        let world = World::with(&light_slides());
        let now = at("13:45");
        let mut engine = start!(world, now);
        assert_eq!(
            engine.snapshot(&now).light.pictures,
            Some(PictureCount { pictures: 2, hdr: 0 }),
            "{cause:?}"
        );

        world.take();
        world.fail(Op::Scan, Failure::lasting(cause));
        let later = at("13:46");
        engine.handle(Message::NextBackground, &later);
        let calls = world.take();
        assert_eq!(count_op(&calls, Op::Scan), 1, "{cause:?}: one scan, which failed");

        let config = engine.config().clone();
        let state = engine.state().clone();
        let snapshot = engine.snapshot(&later);
        assert_eq!(world.calls(), Vec::<Call>::new(), "{cause:?}: no retry");
        assert_eq!(snapshot.light.pictures, None, "{cause:?}");
        assert_eq!(snapshot.problems, vec![ProblemView::from(&problem)], "{cause:?}");
        // The saved picture is still in the selected folder, so it stays the preview.
        assert_eq!(
            snapshot.light.current,
            Current::Picture {
                path: day("a.jpg"),
                fit: SLIDE_FIT,
                fill: SLIDE_FILL,
            },
            "{cause:?}"
        );
        assert_eq!(engine.config(), &config);
        assert_eq!(engine.state(), &state);
    }
}

#[test]
fn snapshot_selection_changes_invalidate_counts() {
    use yaw_core::contract::PictureCount;

    let known = Some(PictureCount { pictures: 2, hdr: 0 });

    // Each change of what the slideshow plays, made while Light is not on: its count is unknown.
    let cases: Vec<(&str, Vec<Config>)> = vec![
        (
            "folder",
            vec![light_changed(|bg| {
                bg.picture_slideshow.folder = Some(path(NIGHT))
            })],
        ),
        (
            "subfolders",
            vec![light_changed(|bg| bg.picture_slideshow.include_subfolders = true)],
        ),
        (
            "source",
            vec![light_changed(|bg| bg.source = Source::Color), light_slides()],
        ),
        (
            "mode",
            vec![light_changed(|bg| bg.mode = Mode::Single), light_slides()],
        ),
        (
            "single picture",
            vec![light_changed(|bg| bg.picture.path = Some(path(P)))],
        ),
    ];
    for (name, changes) in cases {
        let world = World::with(&light_slides());
        let mut engine = start!(world, at("13:45"));
        assert_eq!(engine.snapshot(&at("13:45")).light.pictures, known, "{name}");
        engine.handle(Message::Control(Action::SwitchNow(Theme::Dark)), &at("13:46"));
        assert_eq!(
            engine.snapshot(&at("13:46")).light.pictures,
            known,
            "{name}: kept while Light is not on"
        );
        world.take();
        let last = changes.last().unwrap().clone();
        let mut now = at("13:46");
        for change in changes {
            now = plus_mins(&now, 1);
            engine.handle(Message::Settings(change), &now);
        }
        assert_eq!(engine.config(), &last, "{name}");
        assert_eq!(count_op(&world.take(), Op::Scan), 0, "{name}: nothing scanned");
        assert_eq!(engine.snapshot(&now).light.pictures, None, "{name}");
    }

    // While paused, a folder change drops the count without a scan.
    let world = World::with(&light_slides());
    let mut engine = start!(world, at("13:45"));
    engine.handle(
        Message::Control(Action::Pause(PauseKind::UntilResumed)),
        &at("13:46"),
    );
    assert_eq!(engine.snapshot(&at("13:46")).light.pictures, known);
    world.take();
    let now = at("13:47");
    engine.handle(
        Message::Settings(light_changed(|bg| {
            bg.picture_slideshow.folder = Some(path(NIGHT))
        })),
        &now,
    );
    assert_eq!(count_op(&world.take(), Op::Scan), 0);
    assert_eq!(engine.snapshot(&now).light.pictures, None);

    // Fit, fill, interval and shuffle do not change what is played: the count stays. Views that are
    // not picture slideshows (here Dark's color slideshow) have no count.
    let start_config = set_bg(light_slides(), Theme::Dark, color_slides_bg(&[C_DARK, C_NEW]));
    let world = World::with(&start_config);
    let mut engine = start!(world, at("13:45"));
    engine.handle(Message::Control(Action::SwitchNow(Theme::Dark)), &at("13:46"));
    let mut edited = start_config.clone();
    let slideshow = &mut edited.light.background.picture_slideshow;
    slideshow.fit = Fit::Center;
    slideshow.fill = C_NEW;
    slideshow.interval_minutes = Interval::new(10).unwrap();
    slideshow.shuffle = true;
    let now = at("13:47");
    engine.handle(Message::Settings(edited.clone()), &now);
    assert_eq!(engine.config(), &edited);
    let snapshot = engine.snapshot(&now);
    assert_eq!(snapshot.light.pictures, known);
    assert_eq!(snapshot.dark.pictures, None);
}

// ---------------------------------------------------------------------------------------------
// Problems
// ---------------------------------------------------------------------------------------------

#[test]
fn problem_view_maps_every_kind_place_text_and_action() {
    use yaw_core::contract::{ProblemAction, ProblemActionKind, ProblemKind, ProblemPlace, ProblemView};

    let shared = |theme| ProblemPlace::Background { theme, display: None };
    let custom = BackgroundSetting {
        theme: Theme::Dark,
        display: Some(key("display-7")),
    };
    let on_custom = ProblemPlace::Background {
        theme: Theme::Dark,
        display: Some("display-7".to_string()),
    };
    let cases = vec![
        (
            Problem::ThemeNotApplied,
            ProblemKind::ThemeNotApplied,
            "themeNotApplied",
            ProblemPlace::Schedule,
        ),
        (
            Problem::WallpaperNotApplied(light()),
            ProblemKind::WallpaperNotApplied,
            "wallpaperNotApplied",
            shared(Theme::Light),
        ),
        (
            Problem::FolderMissing(dark()),
            ProblemKind::FolderMissing,
            "folderMissing",
            shared(Theme::Dark),
        ),
        (
            Problem::FolderUnreadable(custom.clone()),
            ProblemKind::FolderUnreadable,
            "folderUnreadable",
            on_custom.clone(),
        ),
        (
            Problem::FolderEmpty(light()),
            ProblemKind::FolderEmpty,
            "folderEmpty",
            shared(Theme::Light),
        ),
        (
            Problem::PictureMissing(dark()),
            ProblemKind::PictureMissing,
            "pictureMissing",
            shared(Theme::Dark),
        ),
        (
            Problem::PictureNotApplied(light()),
            ProblemKind::PictureNotApplied,
            "pictureNotApplied",
            shared(Theme::Light),
        ),
        (
            Problem::PicturesSkipped(light(), n(2)),
            ProblemKind::PicturesSkipped,
            "picturesSkipped",
            shared(Theme::Light),
        ),
        (
            Problem::HdrNeedsNewerWindows(custom.clone(), n(1)),
            ProblemKind::HdrNeedsNewerWindows,
            "hdrNeedsNewerWindows",
            on_custom.clone(),
        ),
        (
            Problem::SpotlightWasOn(dark()),
            ProblemKind::SpotlightWasOn,
            "spotlightWasOn",
            shared(Theme::Dark),
        ),
        (
            Problem::OwnPictureMissing(light()),
            ProblemKind::OwnPictureMissing,
            "ownPictureMissing",
            shared(Theme::Light),
        ),
        (
            Problem::StartWithWindowsFailed,
            ProblemKind::StartWithWindowsFailed,
            "startWithWindowsFailed",
            ProblemPlace::StartWithWindows,
        ),
        (
            Problem::InvalidValue("/schedule/darkStart".into()),
            ProblemKind::InvalidValue,
            "invalidValue",
            ProblemPlace::Schedule,
        ),
        (
            Problem::InvalidValue("/light/background/picture/fit".into()),
            ProblemKind::InvalidValue,
            "invalidValue",
            shared(Theme::Light),
        ),
        (
            Problem::InvalidValue("/dark/background".into()),
            ProblemKind::InvalidValue,
            "invalidValue",
            shared(Theme::Dark),
        ),
        (
            Problem::InvalidValue("/startWithWindows".into()),
            ProblemKind::InvalidValue,
            "invalidValue",
            ProblemPlace::StartWithWindows,
        ),
        (
            Problem::InvalidValue("/recentColors/1".into()),
            ProblemKind::InvalidValue,
            "invalidValue",
            ProblemPlace::Window,
        ),
        (
            Problem::SameStartTimes,
            ProblemKind::SameStartTimes,
            "sameStartTimes",
            ProblemPlace::Schedule,
        ),
        (
            Problem::ConfigUnreadable,
            ProblemKind::ConfigUnreadable,
            "configUnreadable",
            ProblemPlace::Window,
        ),
        (
            Problem::ConfigFromNewerYaw,
            ProblemKind::ConfigFromNewerYaw,
            "configFromNewerYaw",
            ProblemPlace::Window,
        ),
        (
            Problem::StateReset,
            ProblemKind::StateReset,
            "stateReset",
            ProblemPlace::Window,
        ),
        (
            Problem::InternalErrorRecovered,
            ProblemKind::InternalErrorRecovered,
            "internalErrorRecovered",
            ProblemPlace::Window,
        ),
        (
            Problem::FilesNotAccessible,
            ProblemKind::FilesNotAccessible,
            "filesNotAccessible",
            ProblemPlace::Window,
        ),
    ];

    let mut kinds = BTreeSet::new();
    for (problem, kind, wire_kind, place) in cases {
        let spotlight = matches!(problem, Problem::SpotlightWasOn(_));
        let action = spotlight.then(|| ProblemAction {
            kind: ProblemActionKind::OpenBackgroundSettings,
            label: "Open Settings".to_string(),
        });
        let expected = ProblemView {
            kind,
            text: problem.text(),
            at: place,
            action,
        };
        let view = ProblemView::from(&problem);
        assert_eq!(view, expected, "{problem:?}");

        let wire = to_json(&view);
        assert_eq!(
            keys(&wire),
            names(&["kind", "text", "at", "action"]),
            "{problem:?}"
        );
        assert_eq!(wire["kind"], json!(wire_kind), "{problem:?}");
        assert_eq!(wire["text"], json!(problem.text()), "{problem:?}");
        if spotlight {
            assert_eq!(
                wire["action"],
                json!({ "kind": "openBackgroundSettings", "label": "Open Settings" })
            );
        } else {
            assert_eq!(wire["action"], Value::Null, "{problem:?}");
        }
        kinds.insert(wire_kind);
    }
    assert_eq!(kinds.len(), 19, "every kind of problem");

    // The places' JSON, including the display of a display's own settings.
    assert_eq!(to_json(&ProblemPlace::Schedule), json!({ "kind": "schedule" }));
    assert_eq!(
        to_json(&shared(Theme::Light)),
        json!({ "kind": "background", "theme": "light", "display": null })
    );
    assert_eq!(
        to_json(&on_custom),
        json!({ "kind": "background", "theme": "dark", "display": "display-7" })
    );
    assert_eq!(
        to_json(&ProblemPlace::StartWithWindows),
        json!({ "kind": "startWithWindows" })
    );
    assert_eq!(to_json(&ProblemPlace::Window), json!({ "kind": "window" }));
    // Counts and pointers stay in the text: the kind has no payload.
    assert_eq!(
        to_json(&ProblemView::from(&Problem::PicturesSkipped(light(), n(2))))["text"],
        json!("2 pictures skipped")
    );
}

#[test]
fn snapshot_preserves_problem_order() {
    use yaw_core::contract::ProblemView;

    let bytes = br##"{
        "version": 1,
        "startWithWindows": "yes",
        "schedule": { "lightStart": "8 am" },
        "recentColors": ["#12345"]
    }"##;
    let world = World::with(&config());
    world.put_config_bytes(bytes);
    let now = at("13:45");
    let mut engine = start!(world, now);
    engine.record_recovery();

    let expected: Vec<ProblemView> = engine.problems().current().map(ProblemView::from).collect();
    let snapshot = engine.snapshot(&now);
    assert_eq!(snapshot.problems, expected);
    assert!(expected.len() >= 4, "{expected:?}");
    let wire = to_json(&snapshot);
    let kinds: Vec<Value> = wire["problems"]
        .as_array()
        .unwrap()
        .iter()
        .map(|problem| problem["kind"].clone())
        .collect();
    let first_invalid = kinds.iter().position(|kind| kind == "invalidValue");
    let recovery = kinds.iter().position(|kind| kind == "internalErrorRecovered");
    assert!(first_invalid.is_some(), "{kinds:?}");
    assert_eq!(
        recovery,
        Some(kinds.len() - 1),
        "recorded last, listed last: {kinds:?}"
    );
    assert_eq!(wire["problems"], to_json(&expected));

    // The snapshot takes no notification.
    let shown_now: Vec<Problem> = engine.problems().current().cloned().collect();
    assert_eq!(engine.take_notifications(false), shown_now);
}

// ---------------------------------------------------------------------------------------------
// Purity
// ---------------------------------------------------------------------------------------------

#[test]
fn snapshot_is_a_pure_read() {
    use yaw_core::contract::Current;

    // An active picture slideshow with an HDR problem whose notification is still pending.
    let world = World::with(&light_slides());
    world
        .folder
        .put(&path(DAY), vec![day("a.jpg"), day("b.jpg"), day("c.jxr")]);
    world.set_check(&day("c.jxr"), Ok(PictureFormat::JpegXr));
    let now = at("13:45");
    let mut engine = start!(world, now);

    let config = engine.config().clone();
    let state = engine.state().clone();
    let next_check = engine.next_check();
    let problems = engine.problems().clone();
    let calls = world.calls();
    let desktop = world.desktop();
    let theme = world.theme.theme();
    let config_file = world.store.fake.content(StoreFile::Config);
    let state_file = world.store.fake.content(StoreFile::State);
    assert!(!problems.is_empty());

    let first = engine.snapshot(&now);
    let second = engine.snapshot(&now);
    assert_eq!(first, second);
    assert_eq!(
        first.light.current,
        Current::Picture {
            path: day("a.jpg"),
            fit: SLIDE_FIT,
            fill: SLIDE_FILL,
        }
    );

    // A later time changes the clock and the status, nothing else.
    let later = engine.snapshot(&at("14:10"));
    assert_eq!(later.time, time("14:10"));
    assert_eq!(
        later.status.text,
        "Light now. Dark starts at 17:00, in 2 h 50 min."
    );
    assert_eq!(later.light, first.light);
    assert_eq!(later.problems, first.problems);

    assert_eq!(engine.config(), &config);
    assert_eq!(engine.state(), &state);
    assert_eq!(engine.next_check(), next_check);
    assert_eq!(engine.problems(), &problems);
    assert_eq!(world.calls(), calls, "no interface call");
    assert_eq!(world.desktop(), desktop);
    assert_eq!(world.theme.theme(), theme);
    assert_eq!(world.store.fake.content(StoreFile::Config), config_file);
    assert_eq!(world.store.fake.content(StoreFile::State), state_file);

    // The pending notification is still there, exactly once.
    assert_eq!(
        engine.take_notifications(false),
        vec![Problem::HdrNeedsNewerWindows(light(), n(1))]
    );
    assert_eq!(engine.take_notifications(false), Vec::<Problem>::new());
}
