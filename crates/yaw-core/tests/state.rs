#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! The runtime state model, `state.json` version 1 (DESIGN.md §4.4, §7): its JSON form, the reset
//! with a one-time notice when the file is missing or unreadable, and times as absolute UTC moments.
//!
//! The API under test is imported inside each test and helper, so that this file stands alone.
//! All data is synthetic: paths use the `C:\Users\you\...` placeholder and display keys are made up.

/// The canonical version-1 file (a synthetic sample, not real state).
const SAMPLE: &str = include_str!("samples/state-v1.json");

/// Seconds since the Unix epoch of 2026-11-13 at 07:00, 20:00, 20:05 and 21:00 UTC.
const AT_0700: i64 = 1_794_553_200;
const AT_2000: i64 = 1_794_600_000;
const AT_2005: i64 = 1_794_600_300;
const AT_2100: i64 = 1_794_603_600;

fn ts(text: &str) -> jiff::Timestamp {
    text.parse().unwrap()
}

fn path(text: &str) -> std::path::PathBuf {
    std::path::PathBuf::from(text)
}

fn key(text: &str) -> yaw_core::state::DisplayKey {
    yaw_core::state::DisplayKey(text.to_owned())
}

/// Writes the state with `to_json`, loads the text again and expects the same state, no notice.
fn assert_round_trip(state: &yaw_core::state::State) {
    use yaw_core::state::State;

    let text = state.to_json().unwrap();
    let loaded = State::load(Some(text.as_bytes()));
    assert_eq!(loaded.notice, None, "notice after loading:\n{text}");
    assert_eq!(&loaded.state, state, "state after loading:\n{text}");
}

fn sample_value() -> serde_json::Value {
    serde_json::from_str(SAMPLE).unwrap()
}

fn load_value(value: &serde_json::Value) -> yaw_core::state::LoadedState {
    let bytes = serde_json::to_vec(value).unwrap();
    yaw_core::state::State::load(Some(&bytes))
}

fn written_value(state: &yaw_core::state::State) -> serde_json::Value {
    serde_json::from_str(&state.to_json().unwrap()).unwrap()
}

/// Replaces the value at a JSON pointer.
fn set(value: &mut serde_json::Value, pointer: &str, new: serde_json::Value) {
    *value
        .pointer_mut(pointer)
        .unwrap_or_else(|| panic!("no {pointer}")) = new;
}

/// Removes the member at a JSON pointer.
fn remove(value: &mut serde_json::Value, pointer: &str) {
    let (parent, name) = pointer.rsplit_once('/').unwrap();
    let object = value.pointer_mut(parent).unwrap().as_object_mut().unwrap();
    assert!(object.remove(name).is_some(), "no {pointer}");
}

/// Adds a member to the object at a JSON pointer ("" = the top level).
fn insert(value: &mut serde_json::Value, pointer: &str, name: &str, new: serde_json::Value) {
    let object = value.pointer_mut(pointer).unwrap().as_object_mut().unwrap();
    object.insert(name.to_owned(), new);
}

/// The sample with one change.
fn mutated_sample(edit: impl FnOnce(&mut serde_json::Value)) -> serde_json::Value {
    let mut value = sample_value();
    edit(&mut value);
    value
}

/// The state the sample describes, built from the public types (not read from the sample).
fn expected_sample_state() -> yaw_core::state::State {
    use std::collections::BTreeMap;
    use yaw_core::appearance::{Color, Fit, Theme};
    use yaw_core::state::{
        AppliedBackground, LastApplied, ManualSwitch, OwnBackground, Pause, Shown, SlideshowSet,
        SlideshowState, Slideshows, State, ThemeSlideshows,
    };

    let blue = Color::rgb(0x1E, 0x3A, 0x8A);
    State {
        slideshows: Slideshows {
            shared: SlideshowSet {
                light: ThemeSlideshows {
                    picture: SlideshowState {
                        current: Some(Shown {
                            item: path(r"C:\Users\you\Pictures\Day\beach.jpg"),
                            at: ts("2026-11-13T07:00:00Z"),
                        }),
                        bag: vec![
                            path(r"C:\Users\you\Pictures\Day\hills.png"),
                            path(r"C:\Users\you\Pictures\Day\lake.jpg"),
                        ],
                    },
                    color: SlideshowState {
                        current: None,
                        bag: vec![],
                    },
                },
                dark: ThemeSlideshows {
                    picture: SlideshowState {
                        current: None,
                        bag: vec![],
                    },
                    color: SlideshowState {
                        current: Some(Shown {
                            item: blue,
                            at: ts("2026-11-13T17:02:00Z"),
                        }),
                        bag: vec![Color::rgb(0x00, 0x00, 0x00), Color::rgb(0x4C, 0x4A, 0x48)],
                    },
                },
            },
            displays: BTreeMap::new(),
        },
        manual_switch: Some(ManualSwitch {
            theme: Theme::Light,
            since: ts("2026-11-13T20:00:00Z"),
        }),
        pause: Some(Pause::NextSwitch {
            since: ts("2026-11-13T20:05:00Z"),
        }),
        own_background: Some(OwnBackground {
            pictures: BTreeMap::from([
                (key("a1b2c3d4"), Some(path(r"C:\Users\you\Pictures\mine.jpg"))),
                (key("e5f6a7b8"), None),
            ]),
            fit: Fit::Fill,
            color: Color::rgb(0x00, 0x00, 0x00),
            rotation: None,
        }),
        last_applied: LastApplied {
            theme: Some(Theme::Dark),
            backgrounds: BTreeMap::from([
                (key("a1b2c3d4"), AppliedBackground::Color { value: blue }),
                (key("e5f6a7b8"), AppliedBackground::Color { value: blue }),
            ]),
            ..Default::default()
        },
    }
}

/// A state with every part filled: shared and per-display slideshows with positions and bags, a
/// manual switch, a timed pause, a snapshot with Windows' own slideshow, and three applied kinds.
fn populated_state() -> yaw_core::state::State {
    use std::collections::BTreeMap;
    use yaw_core::appearance::{Color, Fit, Theme};
    use yaw_core::state::{
        AppliedBackground, LastApplied, ManualSwitch, OwnBackground, Pause, Shown, SlideshowSet,
        SlideshowState, Slideshows, State, ThemeSlideshows, WindowsRotation,
    };

    let shared = SlideshowSet {
        light: ThemeSlideshows {
            picture: SlideshowState {
                current: Some(Shown {
                    item: path(r"C:\Users\you\Pictures\Day\beach.jpg"),
                    at: ts("2026-11-13T07:00:00.123456789Z"),
                }),
                bag: vec![
                    path(r"C:\Users\you\Pictures\Day\lake.jpg"),
                    path(r"C:\Users\you\Pictures\Day\hills.png"),
                    path(r"C:\Users\you\Pictures\Day\dunes.jxr"),
                ],
            },
            color: SlideshowState {
                current: Some(Shown {
                    item: Color::rgb(0xF5, 0xF0, 0xE6),
                    at: ts("2026-11-13T07:00:00Z"),
                }),
                bag: vec![Color::WHITE, Color::rgb(0xDD, 0xE6, 0xF0)],
            },
        },
        dark: ThemeSlideshows {
            picture: SlideshowState {
                current: Some(Shown {
                    item: path(r"C:\Users\you\Pictures\Night\stars.jpg"),
                    at: ts("2026-11-13T17:02:00Z"),
                }),
                bag: vec![path(r"C:\Users\you\Pictures\Night\moon.png")],
            },
            color: SlideshowState {
                current: Some(Shown {
                    item: Color::rgb(0x1E, 0x3A, 0x8A),
                    at: ts("2026-11-13T17:02:00Z"),
                }),
                bag: vec![Color::rgb(0x4C, 0x4A, 0x48), Color::BLACK],
            },
        },
    };
    let display = SlideshowSet {
        light: ThemeSlideshows {
            picture: SlideshowState {
                current: Some(Shown {
                    item: path(r"C:\Users\you\Pictures\Wide\coast.jpg"),
                    at: ts("2026-11-12T07:30:00Z"),
                }),
                bag: vec![path(r"C:\Users\you\Pictures\Wide\valley.jpg")],
            },
            color: SlideshowState {
                current: None,
                bag: vec![Color::rgb(0x12, 0x34, 0x56)],
            },
        },
        dark: ThemeSlideshows {
            picture: SlideshowState {
                current: None,
                bag: vec![],
            },
            color: SlideshowState {
                current: Some(Shown {
                    item: Color::rgb(0xAB, 0xCD, 0xEF),
                    at: ts("2026-11-12T18:00:00Z"),
                }),
                bag: vec![],
            },
        },
    };

    State {
        slideshows: Slideshows {
            shared,
            displays: BTreeMap::from([(key("c9d0e1f2"), display)]),
        },
        manual_switch: Some(ManualSwitch {
            theme: Theme::Light,
            since: ts("2026-11-13T20:00:00Z"),
        }),
        pause: Some(Pause::Timed {
            until: ts("2026-11-13T21:00:00Z"),
        }),
        own_background: Some(OwnBackground {
            pictures: BTreeMap::from([
                (key("a1b2c3d4"), Some(path(r"C:\Users\you\Pictures\mine.jpg"))),
                (key("e5f6a7b8"), None),
            ]),
            fit: Fit::Fill,
            color: Color::BLACK,
            rotation: Some(WindowsRotation::Slideshow {
                folder: path(r"C:\Users\you\Pictures\Rotation"),
                interval_ms: 60_000,
                shuffle: true,
            }),
        }),
        last_applied: LastApplied {
            theme: Some(Theme::Dark),
            backgrounds: BTreeMap::from([
                (
                    key("a1b2c3d4"),
                    AppliedBackground::Picture {
                        path: path(r"C:\Users\you\Pictures\Night\stars.jpg"),
                        fit: Fit::Fit,
                        fill: Color::rgb(0x1E, 0x3A, 0x8A),
                    },
                ),
                (
                    key("e5f6a7b8"),
                    AppliedBackground::Color {
                        value: Color::rgb(0x4C, 0x4A, 0x48),
                    },
                ),
                (key("c9d0e1f2"), AppliedBackground::Own),
            ]),
            ..Default::default()
        },
    }
}

#[test]
fn reset_state_has_empty_runtime_fields() {
    use yaw_core::appearance::Color;
    use yaw_core::state::{SlideshowState, State};

    let state = State::default();
    for (theme, set) in [
        ("light", &state.slideshows.shared.light),
        ("dark", &state.slideshows.shared.dark),
    ] {
        assert_eq!(set.picture.current, None, "{theme} picture current");
        assert!(set.picture.bag.is_empty(), "{theme} picture bag");
        assert_eq!(set.color.current, None, "{theme} color current");
        assert!(set.color.bag.is_empty(), "{theme} color bag");
    }
    assert!(state.slideshows.displays.is_empty());
    assert_eq!(state.manual_switch, None);
    assert_eq!(state.pause, None);
    assert_eq!(state.own_background, None);
    assert_eq!(state.last_applied.theme, None);
    assert!(state.last_applied.backgrounds.is_empty());

    // Color has no Default: the slideshow default must not need one.
    let colors = SlideshowState::<Color>::default();
    assert_eq!(colors.current, None);
    assert!(colors.bag.is_empty());

    let nothing_shown = serde_json::json!({ "current": null, "bag": [] });
    let theme = serde_json::json!({ "picture": nothing_shown, "color": nothing_shown });
    let expected = serde_json::json!({
        "version": 1,
        "slideshows": { "shared": { "light": theme, "dark": theme }, "displays": {} },
        "manualSwitch": null,
        "pause": null,
        "ownBackground": null,
        "lastApplied": { "theme": null, "backgrounds": {} },
    });
    assert_eq!(written_value(&state), expected);
}

#[test]
fn reset_state_round_trips() {
    use yaw_core::state::State;

    assert_round_trip(&State::default());
}

#[test]
fn full_state_round_trips_all_variants() {
    use yaw_core::appearance::{Color, Fit, Theme};
    use yaw_core::state::{AppliedBackground, ManualSwitch, Pause, WindowsRotation};

    let full = populated_state();
    assert_round_trip(&full);

    let pauses = [
        None,
        Some(Pause::Timed {
            until: ts("2026-11-13T21:00:00Z"),
        }),
        Some(Pause::NextSwitch {
            since: ts("2026-11-13T20:05:00Z"),
        }),
        Some(Pause::UntilResumed),
    ];
    for pause in pauses {
        let mut state = full.clone();
        state.pause = pause;
        assert_round_trip(&state);
    }

    let rotations = [
        None,
        Some(WindowsRotation::Slideshow {
            folder: path(r"C:\Users\you\Pictures\Rotation"),
            interval_ms: 60_000,
            shuffle: true,
        }),
        Some(WindowsRotation::Slideshow {
            folder: path(r"C:\Users\you\Pictures\Rotation"),
            interval_ms: 60_000,
            shuffle: false,
        }),
        Some(WindowsRotation::Spotlight),
    ];
    for rotation in rotations {
        let mut state = full.clone();
        state.own_background.as_mut().unwrap().rotation = rotation;
        assert_round_trip(&state);
    }

    let since = ts("2026-11-13T20:00:00Z");
    let manual_switches = [
        None,
        Some(ManualSwitch {
            theme: Theme::Light,
            since,
        }),
        Some(ManualSwitch {
            theme: Theme::Dark,
            since,
        }),
    ];
    for manual_switch in manual_switches {
        let mut state = full.clone();
        state.manual_switch = manual_switch;
        assert_round_trip(&state);
    }

    for theme in [None, Some(Theme::Light), Some(Theme::Dark)] {
        let mut state = full.clone();
        state.last_applied.theme = theme;
        assert_round_trip(&state);
    }

    let mut state = full.clone();
    state.own_background = None;
    assert_round_trip(&state);

    for fit in [
        Fit::Fill,
        Fit::Fit,
        Fit::Stretch,
        Fit::Tile,
        Fit::Center,
        Fit::Span,
    ] {
        let mut state = full.clone();
        state.own_background.as_mut().unwrap().fit = fit;
        state.last_applied.backgrounds.insert(
            key("a1b2c3d4"),
            AppliedBackground::Picture {
                path: path(r"C:\Users\you\Pictures\Day\beach.jpg"),
                fit,
                fill: Color::WHITE,
            },
        );
        assert_round_trip(&state);
    }
}

#[test]
fn documented_v1_sample_matches_typed_state_and_json() {
    use yaw_core::state::{STATE_VERSION, State};

    let expected = expected_sample_state();
    let loaded = State::load(Some(SAMPLE.as_bytes()));
    assert_eq!(loaded.notice, None);
    assert_eq!(loaded.state, expected);

    assert_eq!(written_value(&expected), sample_value());
    assert_eq!(STATE_VERSION, 1);
}

#[test]
fn missing_state_resets_with_missing_notice() {
    use yaw_core::state::{LoadedState, State, StateNotice};

    assert_eq!(
        State::load(None),
        LoadedState {
            state: State::default(),
            notice: Some(StateNotice::Missing)
        }
    );
}

#[test]
fn unreadable_state_resets_with_unreadable_notice() {
    use serde_json::json;
    use yaw_core::state::{LoadedState, State, StateNotice};

    // The sample itself loads, so each mutation below breaks exactly one thing.
    assert_eq!(load_value(&sample_value()).notice, None);
    // A timed pause with a valid end loads too (the control for the malformed `until` case).
    let valid_timed = mutated_sample(|v| {
        set(
            v,
            "/pause",
            json!({ "kind": "timed", "until": "2026-11-13T21:00:00Z" }),
        )
    });
    assert_eq!(load_value(&valid_timed).notice, None, "valid timed pause");

    let mut cases: Vec<(&str, Vec<u8>)> = vec![
        ("empty", b"".to_vec()),
        ("not json", b"not json".to_vec()),
        ("invalid UTF-8", vec![0xFF]),
        ("null", b"null".to_vec()),
        ("array", b"[]".to_vec()),
        ("empty object", b"{}".to_vec()),
        ("version only", br#"{"version":1}"#.to_vec()),
    ];
    let mutations: Vec<(&str, serde_json::Value)> = vec![
        ("version missing", mutated_sample(|v| remove(v, "/version"))),
        (
            "version as a string",
            mutated_sample(|v| set(v, "/version", json!("1"))),
        ),
        ("version 0", mutated_sample(|v| set(v, "/version", json!(0)))),
        (
            "version 2 (newer)",
            mutated_sample(|v| set(v, "/version", json!(2))),
        ),
        ("version -1", mutated_sample(|v| set(v, "/version", json!(-1)))),
        ("version 1.5", mutated_sample(|v| set(v, "/version", json!(1.5)))),
        (
            "version 2^32",
            mutated_sample(|v| set(v, "/version", json!(4_294_967_296_u64))),
        ),
        (
            "unknown pause kind",
            mutated_sample(|v| set(v, "/pause/kind", json!("forever"))),
        ),
        (
            "unknown applied background kind",
            mutated_sample(|v| set(v, "/lastApplied/backgrounds/a1b2c3d4/kind", json!("gradient"))),
        ),
        (
            "unknown rotation kind",
            mutated_sample(|v| set(v, "/ownBackground/rotation", json!({ "kind": "carousel" }))),
        ),
        (
            "malformed manualSwitch.since",
            mutated_sample(|v| set(v, "/manualSwitch/since", json!("not a time"))),
        ),
        (
            "malformed Shown.at",
            mutated_sample(|v| {
                set(
                    v,
                    "/slideshows/shared/light/picture/current/at",
                    json!("2026-13-45T99:00:00Z"),
                )
            }),
        ),
        (
            "malformed timed pause until",
            mutated_sample(|v| set(v, "/pause", json!({ "kind": "timed", "until": "tomorrow" }))),
        ),
        (
            "invalid color",
            mutated_sample(|v| set(v, "/lastApplied/backgrounds/a1b2c3d4/value", json!("#12345G"))),
        ),
        ("missing slideshows", mutated_sample(|v| remove(v, "/slideshows"))),
        (
            "missing shared.light",
            mutated_sample(|v| remove(v, "/slideshows/shared/light")),
        ),
        (
            "missing lastApplied.backgrounds",
            mutated_sample(|v| remove(v, "/lastApplied/backgrounds")),
        ),
    ];
    for (label, value) in mutations {
        cases.push((label, serde_json::to_vec(&value).unwrap()));
    }

    for (label, bytes) in cases {
        assert_eq!(
            State::load(Some(&bytes)),
            LoadedState {
                state: State::default(),
                notice: Some(StateNotice::Unreadable)
            },
            "{label}"
        );
    }
}

#[test]
fn saved_reset_has_no_repeat_notice() {
    use yaw_core::state::{LoadedState, State, StateNotice};

    let cases: [(&str, Option<&[u8]>, StateNotice); 2] = [
        ("missing", None, StateNotice::Missing),
        ("unreadable", Some(b"not json"), StateNotice::Unreadable),
    ];
    for (label, file, notice) in cases {
        let first = State::load(file);
        assert_eq!(
            first,
            LoadedState {
                state: State::default(),
                notice: Some(notice)
            },
            "{label}: first load"
        );

        let saved = first.state.to_json().unwrap();
        let second = State::load(Some(saved.as_bytes()));
        assert_eq!(
            second,
            LoadedState {
                state: State::default(),
                notice: None
            },
            "{label}: after saving"
        );
    }
}

#[test]
fn timestamps_are_utc_instants_and_keep_nanoseconds() {
    use jiff::Timestamp;
    use serde_json::json;
    use yaw_core::appearance::Theme;
    use yaw_core::state::{LoadedState, ManualSwitch, Pause, State, StateNotice};

    let shown_at = Timestamp::new(AT_0700, 123_456_789).unwrap();
    let manual_since = Timestamp::new(AT_2000, 987_654_321).unwrap();
    let timed_until = Timestamp::new(AT_2100, 1).unwrap();
    let next_switch_since = Timestamp::new(AT_2005, 456_789_123).unwrap();

    let mut timed = populated_state();
    timed.slideshows.shared.light.picture.current.as_mut().unwrap().at = shown_at;
    timed.manual_switch = Some(ManualSwitch {
        theme: Theme::Dark,
        since: manual_since,
    });
    timed.pause = Some(Pause::Timed { until: timed_until });
    let written = written_value(&timed);
    assert_eq!(
        written.pointer("/slideshows/shared/light/picture/current/at"),
        Some(&json!("2026-11-13T07:00:00.123456789Z")),
        "Shown.at"
    );
    assert_eq!(
        written.pointer("/manualSwitch/since"),
        Some(&json!("2026-11-13T20:00:00.987654321Z"))
    );
    assert_eq!(
        written.pointer("/pause/until"),
        Some(&json!("2026-11-13T21:00:00.000000001Z"))
    );
    assert_round_trip(&timed);

    let mut next_switch = populated_state();
    next_switch.pause = Some(Pause::NextSwitch {
        since: next_switch_since,
    });
    let written = written_value(&next_switch);
    assert_eq!(
        written.pointer("/pause/since"),
        Some(&json!("2026-11-13T20:05:00.456789123Z"))
    );
    assert_round_trip(&next_switch);

    // An explicit offset is read as the same instant and written back in UTC.
    let with_offset = mutated_sample(|v| set(v, "/manualSwitch/since", json!("2026-11-13T21:00:00+01:00")));
    let loaded = load_value(&with_offset);
    assert_eq!(loaded.notice, None);
    let since = loaded.state.manual_switch.unwrap().since;
    assert_eq!(since, ts("2026-11-13T20:00:00Z"));
    assert_eq!(since, Timestamp::new(AT_2000, 0).unwrap());
    assert_eq!(
        written_value(&loaded.state).pointer("/manualSwitch/since"),
        Some(&json!("2026-11-13T20:00:00Z"))
    );

    // A time without an offset is not an instant: the file is unreadable.
    let without_offset = mutated_sample(|v| set(v, "/manualSwitch/since", json!("2026-11-13T20:00:00")));
    assert_eq!(
        load_value(&without_offset),
        LoadedState {
            state: State::default(),
            notice: Some(StateNotice::Unreadable)
        }
    );
}

#[test]
fn writer_places_version_first_and_uses_pretty_json() {
    use serde_json::json;
    use yaw_core::state::State;

    let text = State::default().to_json().unwrap();
    assert!(text.starts_with("{\n  \"version\": 1,"), "{text}");

    let value: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(value.get("version"), Some(&json!(1)));
    assert_eq!(
        value.get("state"),
        None,
        "the state is not nested under an envelope member"
    );
    for field in [
        "slideshows",
        "manualSwitch",
        "pause",
        "ownBackground",
        "lastApplied",
    ] {
        assert!(value.get(field).is_some(), "{field} at the top level");
    }
}

#[test]
fn unknown_fields_are_ignored_and_missing_options_are_none() {
    use serde_json::json;
    use yaw_core::state::{LoadedState, State};

    let with_unknown = mutated_sample(|v| {
        insert(v, "", "futureField", json!({ "any": [1, 2] }));
        insert(v, "/slideshows/shared/light/picture", "futureField", json!(true));
        insert(v, "/pause", "futureField", json!("later"));
    });
    assert_eq!(
        load_value(&with_unknown),
        LoadedState {
            state: expected_sample_state(),
            notice: None
        }
    );

    let without_options = mutated_sample(|v| {
        remove(v, "/manualSwitch");
        remove(v, "/pause");
        remove(v, "/ownBackground");
        remove(v, "/lastApplied/theme");
        remove(v, "/slideshows/shared/light/picture/current");
    });
    let mut expected: State = expected_sample_state();
    expected.manual_switch = None;
    expected.pause = None;
    expected.own_background = None;
    expected.last_applied.theme = None;
    expected.slideshows.shared.light.picture.current = None;
    assert_eq!(
        load_value(&without_options),
        LoadedState {
            state: expected,
            notice: None
        }
    );
}

fn timestamp_strategy() -> proptest::strategy::BoxedStrategy<jiff::Timestamp> {
    use proptest::prelude::*;

    (-60_000_000_000_i64..=60_000_000_000_i64, 0_i32..1_000_000_000_i32)
        .prop_map(|(second, nanosecond)| jiff::Timestamp::new(second, nanosecond).unwrap())
        .boxed()
}

fn color_strategy() -> proptest::strategy::BoxedStrategy<yaw_core::appearance::Color> {
    use proptest::prelude::*;
    use yaw_core::appearance::Color;

    any::<(u8, u8, u8)>()
        .prop_map(|(r, g, b)| Color::rgb(r, g, b))
        .boxed()
}

fn theme_strategy() -> proptest::strategy::BoxedStrategy<yaw_core::appearance::Theme> {
    use proptest::prelude::*;
    use yaw_core::appearance::Theme;

    prop_oneof![Just(Theme::Light), Just(Theme::Dark)].boxed()
}

fn fit_strategy() -> proptest::strategy::BoxedStrategy<yaw_core::appearance::Fit> {
    use proptest::prelude::*;
    use yaw_core::appearance::Fit;

    prop_oneof![
        Just(Fit::Fill),
        Just(Fit::Fit),
        Just(Fit::Stretch),
        Just(Fit::Tile),
        Just(Fit::Center),
        Just(Fit::Span),
    ]
    .boxed()
}

/// Short UTF-8 paths (a `String` is always valid UTF-8, so `to_json` cannot fail on them).
fn path_strategy() -> proptest::strategy::BoxedStrategy<std::path::PathBuf> {
    use proptest::prelude::*;

    ".{0,12}".prop_map(std::path::PathBuf::from).boxed()
}

fn display_key_strategy() -> proptest::strategy::BoxedStrategy<yaw_core::state::DisplayKey> {
    use proptest::prelude::*;
    use yaw_core::state::DisplayKey;

    ".{0,8}".prop_map(DisplayKey).boxed()
}

fn slideshow_state_strategy<T: Clone + std::fmt::Debug + 'static>(
    item: proptest::strategy::BoxedStrategy<T>,
) -> proptest::strategy::BoxedStrategy<yaw_core::state::SlideshowState<T>> {
    use proptest::prelude::*;
    use yaw_core::state::{Shown, SlideshowState};

    let current =
        proptest::option::of((item.clone(), timestamp_strategy()).prop_map(|(item, at)| Shown { item, at }));
    let bag = proptest::collection::vec(item, 0..=3);
    (current, bag)
        .prop_map(|(current, bag)| SlideshowState { current, bag })
        .boxed()
}

fn slideshow_set_strategy() -> proptest::strategy::BoxedStrategy<yaw_core::state::SlideshowSet> {
    use proptest::prelude::*;
    use yaw_core::state::{SlideshowSet, ThemeSlideshows};

    let theme = || {
        (
            slideshow_state_strategy(path_strategy()),
            slideshow_state_strategy(color_strategy()),
        )
            .prop_map(|(picture, color)| ThemeSlideshows { picture, color })
    };
    (theme(), theme())
        .prop_map(|(light, dark)| SlideshowSet { light, dark })
        .boxed()
}

fn state_strategy() -> proptest::strategy::BoxedStrategy<yaw_core::state::State> {
    use proptest::collection::btree_map;
    use proptest::option;
    use proptest::prelude::*;
    use yaw_core::state::{
        AppliedBackground, LastApplied, ManualSwitch, OwnBackground, Pause, Slideshows, State,
        WindowsRotation,
    };

    let slideshows = (
        slideshow_set_strategy(),
        btree_map(display_key_strategy(), slideshow_set_strategy(), 0..=3),
    )
        .prop_map(|(shared, displays)| Slideshows { shared, displays });
    let manual_switch = option::of(
        (theme_strategy(), timestamp_strategy()).prop_map(|(theme, since)| ManualSwitch { theme, since }),
    );
    let pause = option::of(prop_oneof![
        timestamp_strategy().prop_map(|until| Pause::Timed { until }),
        timestamp_strategy().prop_map(|since| Pause::NextSwitch { since }),
        Just(Pause::UntilResumed),
    ]);
    let rotation = option::of(prop_oneof![
        (path_strategy(), any::<u32>(), any::<bool>()).prop_map(|(folder, interval_ms, shuffle)| {
            WindowsRotation::Slideshow {
                folder,
                interval_ms,
                shuffle,
            }
        }),
        Just(WindowsRotation::Spotlight),
    ]);
    let own_background = option::of(
        (
            btree_map(display_key_strategy(), option::of(path_strategy()), 0..=3),
            fit_strategy(),
            color_strategy(),
            rotation,
        )
            .prop_map(|(pictures, fit, color, rotation)| OwnBackground {
                pictures,
                fit,
                color,
                rotation,
            }),
    );
    let applied = prop_oneof![
        (path_strategy(), fit_strategy(), color_strategy())
            .prop_map(|(path, fit, fill)| AppliedBackground::Picture { path, fit, fill }),
        color_strategy().prop_map(|value| AppliedBackground::Color { value }),
        Just(AppliedBackground::Own),
    ];
    let last_applied = (
        option::of(theme_strategy()),
        btree_map(display_key_strategy(), applied, 0..=3),
    )
        .prop_map(|(theme, backgrounds)| LastApplied {
            theme,
            backgrounds,
            ..Default::default()
        });

    (slideshows, manual_switch, pause, own_background, last_applied)
        .prop_map(
            |(slideshows, manual_switch, pause, own_background, last_applied)| State {
                slideshows,
                manual_switch,
                pause,
                own_background,
                last_applied,
            },
        )
        .boxed()
}

proptest::proptest! {
    // At least the default 256 cases; no failure persistence, so a failure never writes files.
    #![proptest_config(proptest::test_runner::Config {
        cases: 256,
        failure_persistence: None,
        ..proptest::test_runner::Config::default()
    })]

    #[test]
    fn generated_states_round_trip(state in state_strategy()) {
        use yaw_core::state::State;

        let text = state.to_json();
        proptest::prop_assert!(text.is_ok(), "to_json failed: {:?}", text);
        let text = text.unwrap();
        let loaded = State::load(Some(text.as_bytes()));
        proptest::prop_assert_eq!(loaded.notice, None);
        proptest::prop_assert_eq!(&loaded.state, &state);
    }
}
