#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! The window's commands (DESIGN.md §4.3): their JSON shape, the values they refuse, and what each
//! one asks of the shell or the engine. Settings commands change only the fields they name; a path
//! never comes from the window, only from the shell's own dialog.
//!
//! The contract and the engine are imported inside each test (the engine macros too). All data is
//! synthetic.

#[macro_use]
mod engine_support;

use std::collections::BTreeSet;
use std::path::PathBuf;

use engine_support::*;
use serde_json::{Value, json};
use yaw_core::appearance::{Color, Fit, Theme};
use yaw_core::config::{
    Background, ColorSlideshow, Config, Interval, Mode, Schedule, SingleColor, Source, TimeOfDay,
};
use yaw_core::engine::Message;
use yaw_core::manual_control::{Action, PauseKind};
use yaw_core::state::{Pause, Slideshows};

// ---------------------------------------------------------------------------------------------
// Synthetic values
// ---------------------------------------------------------------------------------------------

fn time(text: &str) -> TimeOfDay {
    text.parse().unwrap()
}

fn minutes(value: u32) -> Interval {
    Interval::new(value).unwrap()
}

/// A path the window tries to send; it must never reach the configuration.
const INJECTED_PICTURE: &str = "C:/Users/you/Injected/evil.jpg";
const INJECTED_FOLDER: &str = "C:/Users/you/Injected";

/// The values of `settings_json`, all different from every background in `distinct_config`.
const SET_PICTURE_FILL: Color = Color::rgb(0x10, 0x20, 0x30);
const SET_SLIDE_FILL: Color = Color::rgb(0x40, 0x50, 0x60);
const SET_COLOR: Color = Color::rgb(0x70, 0x80, 0x90);
const SET_COLORS: [Color; 2] = [Color::rgb(0xA0, 0xB0, 0xC0), Color::rgb(0x0A, 0x0B, 0x0C)];

/// A theme's path-free background settings as the window sends them.
fn settings_json(source: &str, mode: &str) -> Value {
    json!({
        "source": source,
        "mode": mode,
        "picture": { "fit": "center", "fill": "#102030" },
        "pictureSlideshow": {
            "includeSubfolders": true,
            "intervalMinutes": 15,
            "shuffle": true,
            "fit": "tile",
            "fill": "#405060"
        },
        "color": { "value": "#708090" },
        "colorSlideshow": {
            "colors": ["#A0B0C0", "#0A0B0C"],
            "intervalMinutes": 30,
            "shuffle": true
        }
    })
}

/// `background` with every path-free value of `settings_json(source, mode)` applied.
fn applied(mut background: Background, source: Source, mode: Mode) -> Background {
    background.source = source;
    background.mode = mode;
    background.picture.fit = Fit::Center;
    background.picture.fill = SET_PICTURE_FILL;
    background.picture_slideshow.include_subfolders = true;
    background.picture_slideshow.interval_minutes = minutes(15);
    background.picture_slideshow.shuffle = true;
    background.picture_slideshow.fit = Fit::Tile;
    background.picture_slideshow.fill = SET_SLIDE_FILL;
    background.color = SingleColor { value: SET_COLOR };
    background.color_slideshow = ColorSlideshow {
        colors: SET_COLORS.to_vec(),
        interval_minutes: minutes(30),
        shuffle: true,
    };
    background
}

fn background_command(theme: &str, settings: Value) -> Value {
    json!({
        "type": "setBackground",
        "target": { "kind": "shared" },
        "theme": theme,
        "settings": settings
    })
}

fn schedule_command(light: &str, dark: &str) -> Value {
    json!({ "type": "setSchedule", "lightStart": light, "darkStart": dark })
}

/// `value` with the value at `pointer` replaced.
fn changed(mut value: Value, pointer: &str, new: Value) -> Value {
    match value.pointer_mut(pointer) {
        Some(slot) => *slot = new,
        None => panic!("{pointer} is in the command"),
    }
    value
}

/// `value` without the object member at `pointer`.
fn without(mut value: Value, pointer: &str) -> Value {
    let (parent, key) = pointer.rsplit_once('/').unwrap();
    let removed = value
        .pointer_mut(parent)
        .and_then(Value::as_object_mut)
        .and_then(|object| object.remove(key));
    assert!(removed.is_some(), "{pointer} existed");
    value
}

fn background(config: &Config, theme: Theme) -> &Background {
    match theme {
        Theme::Light => &config.light.background,
        Theme::Dark => &config.dark.background,
    }
}

fn background_mut(config: &mut Config, theme: Theme) -> &mut Background {
    match theme {
        Theme::Light => &mut config.light.background,
        Theme::Dark => &mut config.dark.background,
    }
}

fn moon() -> PathBuf {
    path("C:/Users/you/Pictures/Single/moon.jpg")
}

/// Every setting differs from its default, and the two themes differ, including their saved paths.
fn distinct_config() -> Config {
    let mut light = slides_bg(DAY);
    light.picture.path = Some(path(P));
    light.color.value = C_LIGHT;
    light.color_slideshow.colors = vec![C_LIGHT, C_NEW];
    let mut dark = color_slides_bg(&[C_DARK, C_OTHER]);
    dark.picture.path = Some(moon());
    dark.picture_slideshow.folder = Some(path(NIGHT));
    Config {
        start_with_windows: false,
        schedule: Schedule {
            light_start: time("06:30"),
            dark_start: time("18:45"),
        },
        recent_colors: vec![C_NEW, C_OTHER],
        ..set_bg(set_bg(Config::default(), Theme::Light, light), Theme::Dark, dark)
    }
}

// ---------------------------------------------------------------------------------------------
// The JSON shape
// ---------------------------------------------------------------------------------------------

#[test]
fn command_wire_round_trips_every_variant() {
    use yaw_core::contract::{
        BackgroundSettings, Command, PictureSettings, PictureSlideshowSettings, Target,
    };

    let settings = BackgroundSettings {
        source: Source::Picture,
        mode: Mode::Slideshow,
        picture: PictureSettings {
            fit: Fit::Center,
            fill: SET_PICTURE_FILL,
        },
        picture_slideshow: PictureSlideshowSettings {
            include_subfolders: true,
            interval_minutes: minutes(15),
            shuffle: true,
            fit: Fit::Tile,
            fill: SET_SLIDE_FILL,
        },
        color: SingleColor { value: SET_COLOR },
        color_slideshow: ColorSlideshow {
            colors: SET_COLORS.to_vec(),
            interval_minutes: minutes(30),
            shuffle: true,
        },
    };
    let shared = || json!({ "kind": "shared" });
    let cases = vec![
        (json!({ "type": "getSnapshot" }), Command::GetSnapshot),
        (
            schedule_command("06:30", "18:45"),
            Command::SetSchedule {
                light_start: time("06:30"),
                dark_start: time("18:45"),
            },
        ),
        (
            background_command("dark", settings_json("picture", "slideshow")),
            Command::SetBackground {
                target: Target::Shared,
                theme: Theme::Dark,
                settings: settings.clone(),
            },
        ),
        (
            background_command("light", settings_json("picture", "slideshow")),
            Command::SetBackground {
                target: Target::Shared,
                theme: Theme::Light,
                settings,
            },
        ),
        (
            json!({ "type": "choosePicture", "target": shared(), "theme": "light" }),
            Command::ChoosePicture {
                target: Target::Shared,
                theme: Theme::Light,
            },
        ),
        (
            json!({ "type": "choosePicture", "target": shared(), "theme": "dark" }),
            Command::ChoosePicture {
                target: Target::Shared,
                theme: Theme::Dark,
            },
        ),
        (
            json!({ "type": "chooseFolder", "target": shared(), "theme": "light" }),
            Command::ChooseFolder {
                target: Target::Shared,
                theme: Theme::Light,
            },
        ),
        (
            json!({ "type": "chooseFolder", "target": shared(), "theme": "dark" }),
            Command::ChooseFolder {
                target: Target::Shared,
                theme: Theme::Dark,
            },
        ),
        (
            json!({ "type": "switchNow", "theme": "light" }),
            Command::SwitchNow { theme: Theme::Light },
        ),
        (
            json!({ "type": "switchNow", "theme": "dark" }),
            Command::SwitchNow { theme: Theme::Dark },
        ),
        (json!({ "type": "backToSchedule" }), Command::BackToSchedule),
        (json!({ "type": "nextBackground" }), Command::NextBackground),
        (
            json!({ "type": "pause", "kind": "oneHour" }),
            Command::Pause {
                kind: PauseKind::OneHour,
            },
        ),
        (
            json!({ "type": "pause", "kind": "nextSwitch" }),
            Command::Pause {
                kind: PauseKind::NextSwitch,
            },
        ),
        (
            json!({ "type": "pause", "kind": "untilResumed" }),
            Command::Pause {
                kind: PauseKind::UntilResumed,
            },
        ),
        (json!({ "type": "resume" }), Command::Resume),
        (
            json!({ "type": "setStartWithWindows", "on": false }),
            Command::SetStartWithWindows { on: false },
        ),
        (
            json!({ "type": "setStartWithWindows", "on": true }),
            Command::SetStartWithWindows { on: true },
        ),
        (json!({ "type": "resetAll" }), Command::ResetAll),
        (json!({ "type": "copyDetails" }), Command::CopyDetails),
        (
            json!({ "type": "openBackgroundSettings" }),
            Command::OpenBackgroundSettings,
        ),
    ];

    let mut types = BTreeSet::new();
    for (wire, expected) in cases {
        let command: Command =
            serde_json::from_value(wire.clone()).unwrap_or_else(|error| panic!("{wire}: {error}"));
        assert_eq!(command, expected, "{wire}");
        assert_eq!(
            serde_json::to_value(&command).unwrap(),
            wire,
            "{wire} written back"
        );
        let object = wire.as_object().unwrap();
        types.insert(object["type"].as_str().unwrap().to_string());
        if let Some(target) = object.get("target") {
            assert_eq!(target, &shared(), "{wire}");
        }
    }
    let expected_types: BTreeSet<String> = [
        "getSnapshot",
        "setSchedule",
        "setBackground",
        "choosePicture",
        "chooseFolder",
        "switchNow",
        "backToSchedule",
        "nextBackground",
        "pause",
        "resume",
        "setStartWithWindows",
        "resetAll",
        "copyDetails",
        "openBackgroundSettings",
    ]
    .iter()
    .map(|name| name.to_string())
    .collect();
    assert_eq!(types, expected_types);
}

#[test]
fn invalid_command_values_are_rejected() {
    use yaw_core::contract::Command;

    let parse = |value: &Value| serde_json::from_value::<Command>(value.clone());
    let valid_background = background_command("light", settings_json("picture", "slideshow"));
    let valid_schedule = schedule_command("06:30", "18:45");
    assert!(parse(&valid_background).is_ok());
    assert!(parse(&valid_schedule).is_ok());

    let intervals = [
        "/settings/pictureSlideshow/intervalMinutes",
        "/settings/colorSlideshow/intervalMinutes",
    ];
    let colors = [
        "/settings/picture/fill",
        "/settings/pictureSlideshow/fill",
        "/settings/color/value",
        "/settings/colorSlideshow/colors/0",
    ];
    let times = ["/lightStart", "/darkStart"];

    let mut rejected = Vec::new();
    for value in [
        json!(0),
        json!(1441),
        json!(-1),
        json!(1.5),
        json!("5"),
        Value::Null,
    ] {
        for pointer in intervals {
            rejected.push(changed(valid_background.clone(), pointer, value.clone()));
        }
    }
    for value in ["#GG0000", "red", "#123"] {
        for pointer in colors {
            rejected.push(changed(valid_background.clone(), pointer, json!(value)));
        }
    }
    for value in [
        json!("24:00"),
        json!("12:60"),
        json!("8:00"),
        json!("08:00:00"),
        json!(800),
    ] {
        for pointer in times {
            rejected.push(changed(valid_schedule.clone(), pointer, value.clone()));
        }
    }
    // Unknown names.
    rejected.push(json!({ "type": "explode" }));
    rejected.push(json!({ "kind": "getSnapshot" }));
    rejected.push(changed(
        valid_background.clone(),
        "/settings/source",
        json!("video"),
    ));
    rejected.push(changed(
        valid_background.clone(),
        "/settings/mode",
        json!("random"),
    ));
    rejected.push(changed(
        valid_background.clone(),
        "/settings/picture/fit",
        json!("zoom"),
    ));
    rejected.push(changed(
        valid_background.clone(),
        "/settings/pictureSlideshow/fit",
        json!("zoom"),
    ));
    rejected.push(changed(valid_background.clone(), "/theme", json!("dusk")));
    rejected.push(json!({ "type": "switchNow", "theme": "dusk" }));
    rejected.push(json!({ "type": "pause", "kind": "forever" }));
    // Malformed targets.
    for target in [
        json!({ "kind": "display" }),
        json!({ "kind": "display", "key": 5 }),
        json!({ "kind": "screen", "key": "A" }),
    ] {
        rejected.push(changed(valid_background.clone(), "/target", target.clone()));
        rejected.push(json!({ "type": "choosePicture", "target": target, "theme": "light" }));
    }
    // Every field is required.
    for pointer in [
        "/target",
        "/theme",
        "/settings",
        "/settings/source",
        "/settings/mode",
        "/settings/picture",
        "/settings/picture/fit",
        "/settings/picture/fill",
        "/settings/pictureSlideshow/includeSubfolders",
        "/settings/pictureSlideshow/intervalMinutes",
        "/settings/pictureSlideshow/shuffle",
        "/settings/pictureSlideshow/fit",
        "/settings/pictureSlideshow/fill",
        "/settings/color",
        "/settings/color/value",
        "/settings/colorSlideshow/colors",
        "/settings/colorSlideshow/intervalMinutes",
        "/settings/colorSlideshow/shuffle",
    ] {
        rejected.push(without(valid_background.clone(), pointer));
    }
    for pointer in times {
        rejected.push(without(valid_schedule.clone(), pointer));
    }
    rejected.push(json!({ "type": "setStartWithWindows" }));
    rejected.push(json!({ "type": "pause" }));
    rejected.push(json!({ "type": "switchNow" }));
    rejected.push(json!({ "type": "choosePicture", "target": { "kind": "shared" } }));

    for value in &rejected {
        assert!(parse(value).is_err(), "{value} is refused");
    }

    // Display targets are part of the M4 wire.
    let display = json!({ "kind": "display", "key": "A" });
    for wire in [
        changed(valid_background.clone(), "/target", display.clone()),
        json!({ "type": "choosePicture", "target": display.clone(), "theme": "light" }),
        json!({ "type": "chooseFolder", "target": display.clone(), "theme": "dark" }),
    ] {
        let command = parse(&wire).unwrap_or_else(|error| panic!("{wire}: {error}"));
        let written = serde_json::to_value(&command).unwrap();
        assert_eq!(written, wire);
        assert_eq!(written["target"], display);
    }

    // The boundaries are accepted.
    for value in [1, 1440] {
        for pointer in intervals {
            let wire = changed(valid_background.clone(), pointer, json!(value));
            let command = parse(&wire).unwrap_or_else(|error| panic!("{wire}: {error}"));
            assert_eq!(serde_json::to_value(&command).unwrap(), wire);
        }
    }
    for (light, dark) in [("00:00", "23:59"), ("23:59", "00:00")] {
        let wire = schedule_command(light, dark);
        let command = parse(&wire).unwrap_or_else(|error| panic!("{wire}: {error}"));
        assert_eq!(
            command,
            Command::SetSchedule {
                light_start: time(light),
                dark_start: time(dark),
            }
        );
        assert_eq!(serde_json::to_value(&command).unwrap(), wire);
    }
    // Colors are read in either case and written in upper case.
    for pointer in colors {
        let wire = changed(valid_background.clone(), pointer, json!("#a1b2c3"));
        let command = parse(&wire).unwrap_or_else(|error| panic!("{wire}: {error}"));
        assert_eq!(
            serde_json::to_value(&command).unwrap(),
            changed(wire, pointer, json!("#A1B2C3"))
        );
    }
}

// ---------------------------------------------------------------------------------------------
// What each command asks for
// ---------------------------------------------------------------------------------------------

#[test]
fn routing_covers_controls_and_shell_requests() {
    use yaw_core::contract::{Command, Request, Target, request};

    let config = distinct_config();
    let original = config.clone();
    let control = |action| Request::Engine(Message::Control(action));
    let mut cases = vec![
        (Command::GetSnapshot, Request::Snapshot),
        (Command::CopyDetails, Request::CopyDetails),
        (Command::OpenBackgroundSettings, Request::OpenBackgroundSettings),
        (Command::BackToSchedule, control(Action::BackToSchedule)),
        (Command::NextBackground, Request::Engine(Message::NextBackground)),
        (Command::Resume, control(Action::Resume)),
    ];
    for theme in [Theme::Light, Theme::Dark] {
        cases.push((
            Command::ChoosePicture {
                target: Target::Shared,
                theme,
            },
            Request::ChoosePicture(theme),
        ));
        cases.push((
            Command::ChooseFolder {
                target: Target::Shared,
                theme,
            },
            Request::ChooseFolder(theme),
        ));
        cases.push((Command::SwitchNow { theme }, control(Action::SwitchNow(theme))));
    }
    for kind in [PauseKind::OneHour, PauseKind::NextSwitch, PauseKind::UntilResumed] {
        cases.push((Command::Pause { kind }, control(Action::Pause(kind))));
    }

    for (command, expected) in cases {
        let label = format!("{command:?}");
        assert_eq!(request(command, &config), expected, "{label}");
        assert_eq!(config, original, "{label} leaves the configuration alone");
    }
}

#[test]
fn schedule_and_startup_updates_are_narrow() {
    use yaw_core::contract::{Command, Request, request};

    let config = distinct_config();
    let original = config.clone();
    assert!(!config.start_with_windows);

    let mut expected = config.clone();
    expected.schedule = Schedule {
        light_start: time("05:15"),
        dark_start: time("21:40"),
    };
    assert_eq!(
        request(
            Command::SetSchedule {
                light_start: time("05:15"),
                dark_start: time("21:40"),
            },
            &config
        ),
        Request::Engine(Message::Settings(expected))
    );

    // Dark may not start before Light: refused like equal start times.
    assert_eq!(
        request(
            Command::SetSchedule {
                light_start: time("22:00"),
                dark_start: time("04:00"),
            },
            &config
        ),
        Request::Snapshot
    );

    // Equal start times are refused: nothing changes and the window gets the snapshot back.
    for same in ["12:00", "06:30", "18:45"] {
        assert_eq!(
            request(
                Command::SetSchedule {
                    light_start: time(same),
                    dark_start: time(same),
                },
                &config
            ),
            Request::Snapshot,
            "{same}"
        );
    }

    // The startup flag, both ways.
    let mut on = config.clone();
    on.start_with_windows = true;
    assert_eq!(
        request(Command::SetStartWithWindows { on: true }, &config),
        Request::Engine(Message::Settings(on.clone()))
    );
    let mut off = on.clone();
    off.start_with_windows = false;
    assert_eq!(
        request(Command::SetStartWithWindows { on: false }, &on),
        Request::Engine(Message::Settings(off.clone()))
    );
    assert_eq!(off, original);
    assert_eq!(config, original);
}

#[test]
fn background_updates_preserve_paths_and_other_theme() {
    use yaw_core::contract::{Command, Request, request};

    let cases = [
        (
            Theme::Light,
            "light",
            Source::Color,
            Mode::Single,
            "color",
            "single",
        ),
        (
            Theme::Dark,
            "dark",
            Source::Picture,
            Mode::Single,
            "picture",
            "single",
        ),
    ];
    for (theme, name, source, mode, source_wire, mode_wire) in cases {
        let config = distinct_config();
        let original = config.clone();
        let other = match theme {
            Theme::Light => Theme::Dark,
            Theme::Dark => Theme::Light,
        };

        // The window sends paths anyway; they are not part of the settings and are ignored.
        let mut settings = settings_json(source_wire, mode_wire);
        settings["picture"]["path"] = json!(INJECTED_PICTURE);
        settings["pictureSlideshow"]["folder"] = json!(INJECTED_FOLDER);
        settings["path"] = json!(INJECTED_PICTURE);
        let wire = background_command(name, settings);
        let command: Command =
            serde_json::from_value(wire.clone()).unwrap_or_else(|error| panic!("{wire}: {error}"));

        let mut expected = config.clone();
        let target = background_mut(&mut expected, theme);
        *target = applied(target.clone(), source, mode);

        let Request::Engine(Message::Settings(result)) = request(command, &config) else {
            panic!("{name}: SetBackground asks the engine for new settings");
        };
        assert_eq!(result, expected, "{name}");

        let changed_bg = background(&result, theme);
        let before = background(&original, theme);
        assert_ne!(changed_bg.source, before.source, "{name}: source applied");
        assert_ne!(changed_bg.mode, before.mode, "{name}: mode applied");
        assert_eq!(
            changed_bg.picture.path, before.picture.path,
            "{name}: saved picture kept"
        );
        assert_eq!(
            changed_bg.picture_slideshow.folder, before.picture_slideshow.folder,
            "{name}: saved folder kept"
        );
        assert!(before.picture.path.is_some() && before.picture_slideshow.folder.is_some());
        assert_ne!(changed_bg.picture.path, Some(path(INJECTED_PICTURE)));
        assert_ne!(changed_bg.picture_slideshow.folder, Some(path(INJECTED_FOLDER)));
        assert_eq!(
            background(&result, other),
            background(&original, other),
            "{name}: other theme"
        );
        assert_eq!(result.schedule, original.schedule);
        assert_eq!(result.start_with_windows, original.start_with_windows);
        assert_eq!(result.recent_colors, original.recent_colors);
        assert_eq!(config, original);
    }
}

#[test]
fn chosen_paths_are_rust_only_and_narrow() {
    use yaw_core::contract::{Chosen, chosen};

    let config = distinct_config();
    let original = config.clone();
    let picture = path("C:/Users/you/Pictures/Chosen/new.jpg");
    let folder = path("C:/Users/you/Pictures/Chosen");

    for theme in [Theme::Light, Theme::Dark] {
        let mut expected = config.clone();
        background_mut(&mut expected, theme).picture.path = Some(picture.clone());
        assert_eq!(
            chosen(&config, theme, Chosen::Picture(picture.clone())),
            Message::Settings(expected),
            "{theme:?} picture"
        );

        let mut expected = config.clone();
        background_mut(&mut expected, theme).picture_slideshow.folder = Some(folder.clone());
        assert_eq!(
            chosen(&config, theme, Chosen::Folder(folder.clone())),
            Message::Settings(expected),
            "{theme:?} folder"
        );
    }
    // Choosing does not select a source or mode: Dark stays a color slideshow.
    assert_eq!(config.dark.background.source, Source::Color);
    assert_eq!(config, original);
}

#[test]
fn reset_all_preserves_startup_and_recent_colors() {
    use yaw_core::contract::{Command, Request, request};

    // Non-default schedule and backgrounds without slideshows, so no slideshow position is filled.
    let config = Config {
        start_with_windows: false,
        schedule: Schedule {
            light_start: time("06:30"),
            dark_start: time("18:45"),
        },
        recent_colors: vec![C_NEW, C_OTHER],
        ..set_bg(
            set_bg(Config::default(), Theme::Light, color_bg(C_LIGHT)),
            Theme::Dark,
            picture_bg(P),
        )
    };
    let expected = Config {
        start_with_windows: false,
        recent_colors: vec![C_NEW, C_OTHER],
        ..Config::default()
    };
    assert_eq!(
        request(Command::ResetAll, &config),
        Request::Engine(Message::Settings(expected.clone()))
    );

    // Through a paused engine with an active manual switch: only the settings change.
    let world = World::with(&config);
    let now = at("13:45");
    let mut engine = start!(world, now);
    engine.handle(Message::Control(Action::SwitchNow(Theme::Dark)), &now);
    engine.handle(Message::Control(Action::Pause(PauseKind::UntilResumed)), &now);
    let before = engine.state().clone();
    assert!(before.manual_switch.is_some(), "manual switch active");
    assert_eq!(before.pause, Some(Pause::UntilResumed));
    assert_eq!(before.slideshows, Slideshows::default());

    let Request::Engine(message) = request(Command::ResetAll, engine.config()) else {
        panic!("ResetAll asks the engine for new settings");
    };
    engine.handle(message, &now);
    assert_eq!(engine.config(), &expected);
    assert_eq!(world.config_on_disk(), expected);
    let after = engine.state();
    assert_eq!(after.manual_switch, before.manual_switch);
    assert_eq!(after.pause, before.pause);
    assert_eq!(after.slideshows, before.slideshows);

    // Schedule defaults still put 13:45 in Light, so the Dark manual switch stays in effect.
    let snapshot = engine.snapshot(&now);
    assert_eq!(snapshot.config, expected);
    assert!(snapshot.status.manual);
    assert!(snapshot.status.paused);
    assert_eq!(snapshot.status.theme, Theme::Dark);
}
