#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! The configuration model (DESIGN.md §7): defaults, the canonical JSON form, the v1 sample, the
//! file-level outcomes of loading and the per-value fallback of the lenient reader.
//!
//! Expected configurations are always built here, independently of the loader. Inputs are made by
//! writing a valid configuration and changing values that are known to exist.

// ---------------------------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------------------------

fn time(hour: u8, minute: u8) -> yaw_core::config::TimeOfDay {
    yaw_core::config::TimeOfDay::new(hour, minute).unwrap()
}

fn interval(minutes: u32) -> yaw_core::config::Interval {
    yaw_core::config::Interval::new(minutes).unwrap()
}

const THEMES: [yaw_core::appearance::Theme; 2] = [
    yaw_core::appearance::Theme::Light,
    yaw_core::appearance::Theme::Dark,
];

/// The theme's own default color: white for Light, black for Dark.
fn bw(theme: yaw_core::appearance::Theme) -> yaw_core::appearance::Color {
    use yaw_core::appearance::{Color, Theme};
    match theme {
        Theme::Light => Color::WHITE,
        Theme::Dark => Color::BLACK,
    }
}

/// Where a theme's background lives in the file.
fn prefix(theme: yaw_core::appearance::Theme) -> &'static str {
    use yaw_core::appearance::Theme;
    match theme {
        Theme::Light => "/light/background",
        Theme::Dark => "/dark/background",
    }
}

fn background(
    config: &mut yaw_core::config::Config,
    theme: yaw_core::appearance::Theme,
) -> &mut yaw_core::config::Background {
    use yaw_core::appearance::Theme;
    match theme {
        Theme::Light => &mut config.light.background,
        Theme::Dark => &mut config.dark.background,
    }
}

/// The first-run background of a theme, written out here (DESIGN.md §7 first-run defaults).
fn literal_background(theme: yaw_core::appearance::Theme) -> yaw_core::config::Background {
    use yaw_core::appearance::Fit;
    use yaw_core::config::{
        Background, ColorSlideshow, Mode, Picture, PictureSlideshow, SingleColor, Source,
    };
    Background {
        source: Source::None,
        mode: Mode::Single,
        picture: Picture {
            path: None,
            fit: Fit::Fill,
            fill: bw(theme),
        },
        picture_slideshow: PictureSlideshow {
            folder: None,
            include_subfolders: false,
            interval_minutes: interval(5),
            shuffle: false,
            fit: Fit::Fill,
            fill: bw(theme),
        },
        color: SingleColor { value: bw(theme) },
        color_slideshow: ColorSlideshow {
            colors: vec![],
            interval_minutes: interval(5),
            shuffle: false,
        },
    }
}

/// The first-run configuration, written out here. Settings that version 1 files do not have keep
/// their defaults; tests/config_v2.rs writes those out.
fn literal_defaults() -> yaw_core::config::Config {
    use yaw_core::appearance::Theme;
    use yaw_core::config::{Config, Schedule};
    let mut config = Config {
        start_with_windows: true,
        schedule: Schedule {
            light_start: time(7, 0),
            dark_start: time(19, 0),
        },
        recent_colors: vec![],
        ..Config::default()
    };
    config.light.background = literal_background(Theme::Light);
    config.dark.background = literal_background(Theme::Dark);
    config
}

/// The configuration in tests/samples/config-v1.json (the DESIGN.md §7 example). Settings that
/// version 1 files do not have keep their defaults.
fn sample_config() -> yaw_core::config::Config {
    use std::path::PathBuf;
    use yaw_core::appearance::{Color, Fit};
    use yaw_core::config::{
        Background, ColorSlideshow, Config, Mode, Picture, PictureSlideshow, Schedule, SingleColor, Source,
    };
    let mut config = Config {
        start_with_windows: true,
        schedule: Schedule {
            light_start: time(8, 0),
            dark_start: time(17, 0),
        },
        recent_colors: vec![],
        ..Config::default()
    };
    config.light.background = Background {
        source: Source::Picture,
        mode: Mode::Slideshow,
        picture: Picture {
            path: None,
            fit: Fit::Fill,
            fill: Color::WHITE,
        },
        picture_slideshow: PictureSlideshow {
            folder: Some(PathBuf::from("C:\\Users\\<you>\\Pictures\\Day")),
            include_subfolders: false,
            interval_minutes: interval(1),
            shuffle: false,
            fit: Fit::Fill,
            fill: Color::WHITE,
        },
        color: SingleColor { value: Color::WHITE },
        color_slideshow: ColorSlideshow {
            colors: vec![],
            interval_minutes: interval(5),
            shuffle: false,
        },
    };
    config.dark.background = Background {
        source: Source::Color,
        mode: Mode::Slideshow,
        picture: Picture {
            path: None,
            fit: Fit::Fill,
            fill: Color::BLACK,
        },
        picture_slideshow: PictureSlideshow {
            folder: None,
            include_subfolders: false,
            interval_minutes: interval(5),
            shuffle: false,
            fit: Fit::Fill,
            fill: Color::BLACK,
        },
        color: SingleColor { value: Color::BLACK },
        color_slideshow: ColorSlideshow {
            colors: vec![
                Color::rgb(0x1E, 0x3A, 0x8A),
                Color::rgb(0x4C, 0x4A, 0x48),
                Color::BLACK,
                Color::rgb(0x5C, 0x40, 0x33),
            ],
            interval_minutes: interval(2),
            shuffle: false,
        },
    };
    config
}

/// A valid configuration in which every setting differs from its default, with distinct times and
/// populated lists (with a duplicate), so that every fallback is visible. Settings that version 1
/// files do not have keep their defaults (tests/config_v2.rs covers them).
fn rich_config() -> yaw_core::config::Config {
    use std::path::PathBuf;
    use yaw_core::appearance::{Color, Fit};
    use yaw_core::config::{
        Background, ColorSlideshow, Config, Mode, Picture, PictureSlideshow, Schedule, SingleColor, Source,
    };
    let mut config = Config {
        start_with_windows: false,
        schedule: Schedule {
            light_start: time(6, 30),
            dark_start: time(20, 15),
        },
        recent_colors: vec![
            Color::rgb(0x01, 0x02, 0x03),
            Color::rgb(0xA0, 0xB0, 0xC0),
            Color::rgb(0x01, 0x02, 0x03),
        ],
        ..Config::default()
    };
    config.light.background = Background {
        source: Source::Picture,
        mode: Mode::Slideshow,
        picture: Picture {
            path: Some(PathBuf::from("Pictures/Day/morning.png")),
            fit: Fit::Center,
            fill: Color::rgb(0x12, 0x34, 0x56),
        },
        picture_slideshow: PictureSlideshow {
            folder: Some(PathBuf::from("Pictures/Day")),
            include_subfolders: true,
            interval_minutes: interval(30),
            shuffle: true,
            fit: Fit::Tile,
            fill: Color::rgb(0xAB, 0xCD, 0xEF),
        },
        color: SingleColor {
            value: Color::rgb(0xFE, 0xDC, 0xBA),
        },
        color_slideshow: ColorSlideshow {
            colors: vec![
                Color::rgb(0x11, 0x11, 0x11),
                Color::rgb(0x22, 0x22, 0x22),
                Color::rgb(0x11, 0x11, 0x11),
            ],
            interval_minutes: interval(15),
            shuffle: true,
        },
    };
    config.dark.background = Background {
        source: Source::Color,
        mode: Mode::Slideshow,
        picture: Picture {
            path: Some(PathBuf::from("Pictures/Night/stars.jpg")),
            fit: Fit::Span,
            fill: Color::rgb(0x0A, 0x0B, 0x0C),
        },
        picture_slideshow: PictureSlideshow {
            folder: Some(PathBuf::from("Pictures/Night")),
            include_subfolders: true,
            interval_minutes: interval(45),
            shuffle: true,
            fit: Fit::Stretch,
            fill: Color::rgb(0x1E, 0x3A, 0x8A),
        },
        color: SingleColor {
            value: Color::rgb(0x4C, 0x4A, 0x48),
        },
        color_slideshow: ColorSlideshow {
            colors: vec![
                Color::rgb(0x1E, 0x3A, 0x8A),
                Color::rgb(0x4C, 0x4A, 0x48),
                Color::rgb(0x5C, 0x40, 0x33),
            ],
            interval_minutes: interval(2),
            shuffle: true,
        },
    };
    config
}

/// The written form of a valid configuration, as a JSON value to change.
fn to_value(config: &yaw_core::config::Config) -> serde_json::Value {
    serde_json::from_str(&config.to_json().unwrap()).unwrap()
}

/// Replaces the value at `pointer`, which must already exist.
fn set(value: &mut serde_json::Value, pointer: &str, new: serde_json::Value) {
    let slot = value
        .pointer_mut(pointer)
        .unwrap_or_else(|| panic!("no value at {pointer}"));
    *slot = new;
}

/// Removes the key at `pointer`, which must already exist.
fn remove(value: &mut serde_json::Value, pointer: &str) {
    let (parent, key) = pointer.rsplit_once('/').unwrap();
    let object = value
        .pointer_mut(parent)
        .and_then(serde_json::Value::as_object_mut)
        .unwrap_or_else(|| panic!("no object at {parent:?}"));
    assert!(object.remove(key).is_some(), "no key at {pointer}");
}

/// Adds a key the configuration does not know to the object at `parent`.
fn insert_unknown(value: &mut serde_json::Value, parent: &str, key: &str, new: serde_json::Value) {
    let object = value
        .pointer_mut(parent)
        .and_then(serde_json::Value::as_object_mut)
        .unwrap_or_else(|| panic!("no object at {parent:?}"));
    assert!(
        object.insert(key.to_owned(), new).is_none(),
        "{parent}/{key} already exists"
    );
}

fn load_value(value: &serde_json::Value) -> yaw_core::config::LoadedConfig {
    let bytes = serde_json::to_vec(value).unwrap();
    yaw_core::config::Config::load(Some(&bytes))
}

fn load_text(text: &str) -> yaw_core::config::LoadedConfig {
    yaw_core::config::Config::load(Some(text.as_bytes()))
}

fn invalid(pointer: &str) -> yaw_core::config::ConfigProblem {
    yaw_core::config::ConfigProblem {
        pointer: pointer.to_owned(),
        kind: yaw_core::config::ConfigProblemKind::Invalid,
    }
}

fn same_start_times() -> yaw_core::config::ConfigProblem {
    yaw_core::config::ConfigProblem {
        pointer: "/schedule".to_owned(),
        kind: yaw_core::config::ConfigProblemKind::SameStartTimes,
    }
}

fn assert_loaded(
    loaded: &yaw_core::config::LoadedConfig,
    config: &yaw_core::config::Config,
    problems: &[yaw_core::config::ConfigProblem],
    context: &str,
) {
    assert_eq!(loaded.outcome, yaw_core::config::LoadOutcome::Loaded, "{context}");
    assert_eq!(loaded.config, *config, "{context}");
    assert_eq!(loaded.problems, problems, "{context}");
}

/// A file-level outcome: the defaults and no per-value problems.
fn assert_outcome(
    loaded: &yaw_core::config::LoadedConfig,
    outcome: &yaw_core::config::LoadOutcome,
    context: &str,
) {
    assert_eq!(loaded.outcome, *outcome, "{context}");
    assert_eq!(loaded.config, literal_defaults(), "{context}");
    assert!(loaded.problems.is_empty(), "{context}: {:?}", loaded.problems);
}

/// Sets each bad value at `pointer` in the written `base` and checks that only that setting falls
/// back (`reset` applied to `base`), with one Invalid problem at `pointer`.
fn assert_each_falls_back(
    base: &yaw_core::config::Config,
    pointer: &str,
    bad_values: &[serde_json::Value],
    reset: &dyn Fn(&mut yaw_core::config::Config),
) {
    let mut expected = base.clone();
    reset(&mut expected);
    assert_ne!(
        expected, *base,
        "{pointer}: the base must differ from the fallback"
    );
    for bad in bad_values {
        let mut input = to_value(base);
        set(&mut input, pointer, bad.clone());
        assert_loaded(
            &load_value(&input),
            &expected,
            &[invalid(pointer)],
            &format!("{pointer} = {bad}"),
        );
    }
}

/// Sets `good` at `pointer` and checks it loads as `apply` says, with no problem.
fn assert_loads_as(
    base: &yaw_core::config::Config,
    pointer: &str,
    good: serde_json::Value,
    apply: &dyn Fn(&mut yaw_core::config::Config),
) {
    let mut expected = base.clone();
    apply(&mut expected);
    let mut input = to_value(base);
    set(&mut input, pointer, good.clone());
    assert_loaded(
        &load_value(&input),
        &expected,
        &[],
        &format!("{pointer} = {good}"),
    );
}

/// Applies a setting's or a container's default to an expected configuration.
type Reset = Box<dyn Fn(&mut yaw_core::config::Config)>;

/// Applies a background leaf's default for a theme.
type LeafReset = fn(&mut yaw_core::config::Background, yaw_core::appearance::Theme);

/// Every object container with its default subtree, written out here.
fn container_defaults() -> Vec<(String, Reset)> {
    use yaw_core::appearance::Theme;
    use yaw_core::config::{Config, Schedule};
    let mut containers: Vec<(String, Reset)> = vec![
        (
            "/schedule".to_owned(),
            Box::new(|c: &mut Config| {
                c.schedule = Schedule {
                    light_start: time(7, 0),
                    dark_start: time(19, 0),
                };
            }),
        ),
        (
            "/light".to_owned(),
            Box::new(|c: &mut Config| {
                c.light.background = literal_background(Theme::Light);
            }),
        ),
        (
            "/dark".to_owned(),
            Box::new(|c: &mut Config| {
                c.dark.background = literal_background(Theme::Dark);
            }),
        ),
    ];
    for theme in THEMES {
        let p = prefix(theme);
        containers.push((
            p.to_owned(),
            Box::new(move |c: &mut Config| *background(c, theme) = literal_background(theme)),
        ));
        containers.push((
            format!("{p}/picture"),
            Box::new(move |c: &mut Config| background(c, theme).picture = literal_background(theme).picture),
        ));
        containers.push((
            format!("{p}/pictureSlideshow"),
            Box::new(move |c: &mut Config| {
                background(c, theme).picture_slideshow = literal_background(theme).picture_slideshow;
            }),
        ));
        containers.push((
            format!("{p}/color"),
            Box::new(move |c: &mut Config| background(c, theme).color = literal_background(theme).color),
        ));
        containers.push((
            format!("{p}/colorSlideshow"),
            Box::new(move |c: &mut Config| {
                background(c, theme).color_slideshow = literal_background(theme).color_slideshow;
            }),
        ));
    }
    containers
}

/// Every leaf of a theme's background, relative to the background, with its default.
fn background_leaf_defaults() -> Vec<(&'static str, LeafReset)> {
    use yaw_core::appearance::Fit;
    use yaw_core::config::{Mode, Source};
    let leaves: [(&'static str, LeafReset); 15] = [
        ("/source", |b, _| b.source = Source::None),
        ("/mode", |b, _| b.mode = Mode::Single),
        ("/picture/path", |b, _| b.picture.path = None),
        ("/picture/fit", |b, _| b.picture.fit = Fit::Fill),
        ("/picture/fill", |b, t| b.picture.fill = bw(t)),
        ("/pictureSlideshow/folder", |b, _| {
            b.picture_slideshow.folder = None
        }),
        ("/pictureSlideshow/includeSubfolders", |b, _| {
            b.picture_slideshow.include_subfolders = false
        }),
        ("/pictureSlideshow/intervalMinutes", |b, _| {
            b.picture_slideshow.interval_minutes = interval(5)
        }),
        ("/pictureSlideshow/shuffle", |b, _| {
            b.picture_slideshow.shuffle = false
        }),
        ("/pictureSlideshow/fit", |b, _| {
            b.picture_slideshow.fit = Fit::Fill
        }),
        ("/pictureSlideshow/fill", |b, t| b.picture_slideshow.fill = bw(t)),
        ("/color/value", |b, t| b.color.value = bw(t)),
        ("/colorSlideshow/colors", |b, _| b.color_slideshow.colors = vec![]),
        ("/colorSlideshow/intervalMinutes", |b, _| {
            b.color_slideshow.interval_minutes = interval(5)
        }),
        ("/colorSlideshow/shuffle", |b, _| {
            b.color_slideshow.shuffle = false
        }),
    ];
    leaves.to_vec()
}

// ---------------------------------------------------------------------------------------------
// Defaults, values and the sample
// ---------------------------------------------------------------------------------------------

const DEFAULTS_JSON: &str = r##"{
  "version": 2,
  "startWithWindows": true,
  "schedule": {
    "lightStart": "07:00",
    "darkStart": "19:00"
  },
  "light": {
    "background": {
      "source": "none",
      "mode": "single",
      "picture": {
        "path": null,
        "fit": "fill",
        "fill": "#FFFFFF"
      },
      "pictureSlideshow": {
        "folder": null,
        "includeSubfolders": false,
        "intervalMinutes": 5,
        "shuffle": false,
        "fit": "fill",
        "fill": "#FFFFFF"
      },
      "color": {
        "value": "#FFFFFF"
      },
      "colorSlideshow": {
        "colors": [],
        "intervalMinutes": 5,
        "shuffle": false
      }
    },
    "spread": {
      "pictureSlideshow": "different",
      "colorSlideshow": "same"
    }
  },
  "dark": {
    "background": {
      "source": "none",
      "mode": "single",
      "picture": {
        "path": null,
        "fit": "fill",
        "fill": "#000000"
      },
      "pictureSlideshow": {
        "folder": null,
        "includeSubfolders": false,
        "intervalMinutes": 5,
        "shuffle": false,
        "fit": "fill",
        "fill": "#000000"
      },
      "color": {
        "value": "#000000"
      },
      "colorSlideshow": {
        "colors": [],
        "intervalMinutes": 5,
        "shuffle": false
      }
    },
    "spread": {
      "pictureSlideshow": "different",
      "colorSlideshow": "same"
    }
  },
  "displays": {},
  "recentColors": []
}
"##;

#[test]
fn defaults_match_first_run_json() {
    use yaw_core::appearance::Theme;
    use yaw_core::config::{Background, CONFIG_VERSION, Config, Schedule, ThemeSettings};

    assert_eq!(CONFIG_VERSION, 2);
    assert_eq!(Config::default().to_json().unwrap(), DEFAULTS_JSON);
    assert_eq!(Config::default(), literal_defaults());
    assert_eq!(Schedule::default(), literal_defaults().schedule);

    let defaults = Config::default();
    assert_eq!(ThemeSettings::defaults(Theme::Light), defaults.light);
    assert_eq!(ThemeSettings::defaults(Theme::Dark), defaults.dark);
    assert_eq!(Background::defaults(Theme::Light), defaults.light.background);
    assert_eq!(Background::defaults(Theme::Dark), defaults.dark.background);
    assert_eq!(
        Background::defaults(Theme::Light),
        literal_background(Theme::Light)
    );
    assert_eq!(Background::defaults(Theme::Dark), literal_background(Theme::Dark));
}

#[test]
fn defaults_round_trip_as_loaded() {
    use yaw_core::config::{Config, LoadOutcome};

    let json = Config::default().to_json().unwrap();
    let loaded = Config::load(Some(json.as_bytes()));
    assert_eq!(loaded.outcome, LoadOutcome::Loaded);
    assert_eq!(loaded.config, Config::default());
    assert!(loaded.problems.is_empty(), "{:?}", loaded.problems);

    // A written default file is a loaded file, not a first run.
    let first_run = Config::load(None);
    assert_eq!(first_run.outcome, LoadOutcome::FirstRun);
    assert_ne!(first_run.outcome, loaded.outcome);
    assert_eq!(first_run.config, loaded.config);
}

#[test]
fn time_of_day_has_strict_minute_precision() {
    use yaw_core::config::{ParseTimeOfDayError, TimeOfDay};

    let midnight = TimeOfDay::new(0, 0).unwrap();
    assert_eq!((midnight.hour(), midnight.minute()), (0, 0));
    let last = TimeOfDay::new(23, 59).unwrap();
    assert_eq!((last.hour(), last.minute()), (23, 59));

    for (text, hour, minute) in [
        ("00:00", 0, 0),
        ("07:05", 7, 5),
        ("23:59", 23, 59),
        ("19:00", 19, 0),
    ] {
        let parsed: TimeOfDay = text.parse().unwrap();
        assert_eq!(parsed, TimeOfDay::new(hour, minute).unwrap(), "{text}");
        assert_eq!((parsed.hour(), parsed.minute()), (hour, minute), "{text}");
        assert_eq!(parsed.to_string(), text);
        assert_eq!(TimeOfDay::new(hour, minute).unwrap().to_string(), text);
    }
    assert_eq!(TimeOfDay::new(7, 5).unwrap().to_string(), "07:05");

    assert_eq!(TimeOfDay::new(24, 0), None);
    assert_eq!(TimeOfDay::new(0, 60), None);
    assert_eq!(TimeOfDay::new(23, 60), None);
    assert_eq!(TimeOfDay::new(255, 255), None);

    let rejected = [
        "",
        "7:00",
        "07:0",
        "7:5",
        "0700",
        "24:00",
        "12:60",
        "99:99",
        "07:00:00",
        " 07:00",
        "07:00 ",
        "+7:00",
        "-1:00",
        "07:-1",
        "07.00",
        "07-00",
        "07h00",
        "07:00Z",
        "T07:00",
        // Unicode digits: a fullwidth seven and an Arabic-Indic zero.
        "0\u{FF17}:00",
        "\u{0660}7:00",
    ];
    for text in rejected {
        assert_eq!(text.parse::<TimeOfDay>(), Err(ParseTimeOfDayError), "{text:?}");
    }

    assert_eq!(
        ParseTimeOfDayError.to_string(),
        "expected a time of the form HH:MM"
    );
    let error: &dyn std::error::Error = &ParseTimeOfDayError;
    assert_eq!(error.to_string(), "expected a time of the form HH:MM");
}

#[test]
fn interval_accepts_only_supported_minutes() {
    use yaw_core::config::Interval;

    for minutes in [1, 5, 1440] {
        let value = Interval::new(minutes).unwrap();
        assert_eq!(u32::from(value.minutes()), minutes);
    }
    for minutes in [0, 1441, u32::from(u16::MAX), u32::from(u16::MAX) + 1, u32::MAX] {
        assert_eq!(Interval::new(minutes), None, "{minutes}");
    }
}

const SAMPLE_V1: &[u8] = include_bytes!("samples/config-v1.json");

/// config-v1.json as version 2 writes it: the same settings, each theme's default spread and no
/// display settings.
const MIGRATED_V1_JSON: &str = r##"{
  "version": 2,
  "startWithWindows": true,
  "schedule": {
    "lightStart": "08:00",
    "darkStart": "17:00"
  },
  "light": {
    "background": {
      "source": "picture",
      "mode": "slideshow",
      "picture": {
        "path": null,
        "fit": "fill",
        "fill": "#FFFFFF"
      },
      "pictureSlideshow": {
        "folder": "C:\\Users\\<you>\\Pictures\\Day",
        "includeSubfolders": false,
        "intervalMinutes": 1,
        "shuffle": false,
        "fit": "fill",
        "fill": "#FFFFFF"
      },
      "color": {
        "value": "#FFFFFF"
      },
      "colorSlideshow": {
        "colors": [],
        "intervalMinutes": 5,
        "shuffle": false
      }
    },
    "spread": {
      "pictureSlideshow": "different",
      "colorSlideshow": "same"
    }
  },
  "dark": {
    "background": {
      "source": "color",
      "mode": "slideshow",
      "picture": {
        "path": null,
        "fit": "fill",
        "fill": "#000000"
      },
      "pictureSlideshow": {
        "folder": null,
        "includeSubfolders": false,
        "intervalMinutes": 5,
        "shuffle": false,
        "fit": "fill",
        "fill": "#000000"
      },
      "color": {
        "value": "#000000"
      },
      "colorSlideshow": {
        "colors": [
          "#1E3A8A",
          "#4C4A48",
          "#000000",
          "#5C4033"
        ],
        "intervalMinutes": 2,
        "shuffle": false
      }
    },
    "spread": {
      "pictureSlideshow": "different",
      "colorSlideshow": "same"
    }
  },
  "displays": {},
  "recentColors": []
}
"##;

#[test]
fn sample_v1_migrates_to_v2() {
    use yaw_core::config::Config;

    let loaded = Config::load(Some(SAMPLE_V1));
    assert_loaded(&loaded, &sample_config(), &[], "sample v1");
    let rewritten = loaded.config.to_json().unwrap();
    assert_eq!(rewritten, MIGRATED_V1_JSON);
    assert_eq!(sample_config().to_json().unwrap(), MIGRATED_V1_JSON);
    assert_loaded(
        &Config::load(Some(rewritten.as_bytes())),
        &sample_config(),
        &[],
        "sample v1 rewritten",
    );
}

#[test]
fn writer_rejects_non_unicode_paths() {
    use std::ffi::OsString;
    use std::path::PathBuf;
    use yaw_core::config::Config;

    #[cfg(windows)]
    let raw = {
        use std::os::windows::ffi::OsStringExt;
        // An unpaired UTF-16 surrogate between two letters.
        OsString::from_wide(&[u16::from(b'a'), 0xD800, u16::from(b'b')])
    };
    #[cfg(unix)]
    let raw = {
        use std::os::unix::ffi::OsStringExt;
        // A byte that is not valid UTF-8 between two letters.
        OsString::from_vec(vec![b'a', 0xFF, b'b'])
    };
    let path = PathBuf::from(raw);
    assert_eq!(path.to_str(), None);

    let mut config = Config::default();
    config.light.background.picture.path = Some(path.clone());
    assert!(config.to_json().is_err());

    let mut config = Config::default();
    config.dark.background.picture_slideshow.folder = Some(path);
    assert!(config.to_json().is_err());
}

// ---------------------------------------------------------------------------------------------
// File outcomes
// ---------------------------------------------------------------------------------------------

#[test]
fn missing_file_is_first_run() {
    use yaw_core::config::{Config, LoadOutcome};

    assert_outcome(&Config::load(None), &LoadOutcome::FirstRun, "no file");
}

#[test]
fn malformed_files_are_set_aside_unreadable() {
    use yaw_core::config::{Config, LoadOutcome, SetAsideReason};

    let unreadable = LoadOutcome::SetAside(SetAsideReason::Unreadable);
    let files: [&[u8]; 17] = [
        b"",
        b"   \n",
        b"{",
        b"{\"version\": 1,}",
        b"{\"version\": 1} x",
        b"{\"version\": 1}{}",
        b"{\"version\": 1, \"startWithWindows\": false",
        // Invalid UTF-8 inside a string and before the object.
        b"{\"version\": 1, \"note\": \"\xFF\"}",
        b"\xFF{\"version\": 1}",
        // UTF-16 with its byte order mark.
        b"\xFF\xFE{\x00}\x00",
        b"null",
        b"true",
        b"1",
        b"\"config\"",
        b"[]",
        b"[{\"version\": 1}]",
        b"{version: 1}",
    ];
    for file in files {
        let context = format!("{:?}", String::from_utf8_lossy(file));
        assert_outcome(&Config::load(Some(file)), &unreadable, &context);
    }
}

#[test]
fn invalid_versions_are_set_aside_unreadable() {
    use yaw_core::config::{LoadOutcome, SetAsideReason};

    let unreadable = LoadOutcome::SetAside(SetAsideReason::Unreadable);
    assert_outcome(
        &load_text(r#"{"startWithWindows": false}"#),
        &unreadable,
        "no version",
    );
    assert_outcome(&load_text("{}"), &unreadable, "empty object");

    let versions = [
        "0",
        "-1",
        "\"1\"",
        "1.0",
        "1e0",
        "1.5",
        "true",
        "null",
        "[]",
        "[1]",
        "{}",
        "18446744073709551616",
    ];
    for version in versions {
        let text = format!(r#"{{"startWithWindows": false, "version": {version}}}"#);
        assert_outcome(&load_text(&text), &unreadable, &text);
    }
}

#[test]
fn newer_versions_are_set_aside_before_field_validation() {
    use yaw_core::config::{LoadOutcome, SetAsideReason};

    for (text, version) in [("3", 3), ("4", 4), ("18446744073709551615", u64::MAX)] {
        let newer = LoadOutcome::SetAside(SetAsideReason::Newer { version });
        // Settings that would be problems in a version 1 or 2 file.
        let invalid = format!(
            r#"{{"version": {text}, "startWithWindows": "x", "schedule": 5,
                "light": {{"background": {{"source": "video"}}}}, "recentColors": [1]}}"#
        );
        assert_outcome(&load_text(&invalid), &newer, &invalid);
        // A valid but changed configuration is still set aside, not loaded.
        let valid = format!(r#"{{"version": {text}, "startWithWindows": false}}"#);
        assert_outcome(&load_text(&valid), &newer, &valid);
    }
}

#[test]
fn version_one_allows_missing_settings() {
    assert_loaded(
        &load_text(r#"{"version":1}"#),
        &literal_defaults(),
        &[],
        "version only",
    );
    assert_loaded(
        &load_text("{\"version\": 1}\n"),
        &literal_defaults(),
        &[],
        "version only, LF",
    );
}

#[test]
fn version_two_allows_missing_settings() {
    assert_loaded(
        &load_text(r#"{ "version": 2 }"#),
        &literal_defaults(),
        &[],
        "version 2 only",
    );
}

#[test]
fn one_leading_utf8_bom_is_accepted() {
    use yaw_core::config::{Config, LoadOutcome, SetAsideReason};

    const BOM: &[u8] = b"\xEF\xBB\xBF";
    let unreadable = LoadOutcome::SetAside(SetAsideReason::Unreadable);

    let with_bom = [BOM, SAMPLE_V1].concat();
    assert_loaded(&Config::load(Some(&with_bom)), &sample_config(), &[], "one BOM");

    let double_bom = [BOM, BOM, SAMPLE_V1].concat();
    assert_outcome(&Config::load(Some(&double_bom)), &unreadable, "two BOMs");

    let bom_malformed = [BOM, b"{\"version\": 1".as_slice()].concat();
    assert_outcome(
        &Config::load(Some(&bom_malformed)),
        &unreadable,
        "BOM and malformed JSON",
    );

    assert_outcome(&Config::load(Some(BOM)), &unreadable, "BOM only");
}

// ---------------------------------------------------------------------------------------------
// Per-value reading
// ---------------------------------------------------------------------------------------------

#[test]
fn missing_keys_quietly_use_contextual_defaults() {
    use serde_json::json;
    use yaw_core::config::Config;

    let rich = rich_config();
    let check_removed = |pointer: &str, reset: &dyn Fn(&mut Config)| {
        let mut input = to_value(&rich);
        remove(&mut input, pointer);
        let mut expected = rich.clone();
        reset(&mut expected);
        assert_ne!(expected, rich, "{pointer}: the base must differ from the default");
        assert_loaded(&load_value(&input), &expected, &[], &format!("without {pointer}"));
    };

    // Root and schedule leaves. The remaining time differs from the restored default, so no
    // equal-times repair happens.
    check_removed("/startWithWindows", &|c| c.start_with_windows = true);
    check_removed("/schedule/lightStart", &|c| c.schedule.light_start = time(7, 0));
    check_removed("/schedule/darkStart", &|c| c.schedule.dark_start = time(19, 0));
    check_removed("/recentColors", &|c| c.recent_colors = vec![]);

    // Every leaf of both backgrounds.
    for theme in THEMES {
        for (suffix, reset) in background_leaf_defaults() {
            let pointer = format!("{}{suffix}", prefix(theme));
            check_removed(&pointer, &|c| reset(background(c, theme), theme));
        }
    }

    // Missing and empty containers: their whole subtree takes the contextual default.
    for (pointer, reset) in container_defaults() {
        check_removed(&pointer, reset.as_ref());

        let mut input = to_value(&rich);
        set(&mut input, &pointer, json!({}));
        let mut expected = rich.clone();
        reset(&mut expected);
        assert_loaded(&load_value(&input), &expected, &[], &format!("{pointer} = {{}}"));
    }
}

#[test]
fn unknown_keys_are_ignored_at_every_depth() {
    use serde_json::json;

    let rich = rich_config();
    let mut input = to_value(&rich);
    let corrupt = json!({
        "version": "x",
        "startWithWindows": "nope",
        "lightStart": "99:99",
        "source": 7,
        "fill": 12,
        "colors": [1, "#zz"],
        "intervalMinutes": 0,
        "background": null
    });

    let mut parents = vec![
        "".to_owned(),
        "/schedule".to_owned(),
        "/light".to_owned(),
        "/dark".to_owned(),
    ];
    for theme in THEMES {
        let p = prefix(theme);
        parents.push(p.to_owned());
        for child in ["picture", "pictureSlideshow", "color", "colorSlideshow"] {
            parents.push(format!("{p}/{child}"));
        }
    }
    for (index, parent) in parents.iter().enumerate() {
        insert_unknown(&mut input, parent, "futureSetting", json!(index));
        insert_unknown(&mut input, parent, "futureObject", corrupt.clone());
    }

    // Known names at the wrong depth are unknown there.
    insert_unknown(&mut input, "", "background", json!("broken"));
    insert_unknown(&mut input, "", "slideshows", json!([{ "background": "broken" }]));
    insert_unknown(&mut input, "/schedule", "background", json!(1));
    insert_unknown(&mut input, "/light", "source", json!(7));
    insert_unknown(&mut input, "/dark/background", "lightStart", json!("x"));
    insert_unknown(
        &mut input,
        "/light/background/picture",
        "intervalMinutes",
        json!(0),
    );
    insert_unknown(
        &mut input,
        "/dark/background/pictureSlideshow",
        "value",
        json!(null),
    );
    insert_unknown(&mut input, "/light/background/color", "colors", json!("bad"));
    insert_unknown(&mut input, "/dark/background/colorSlideshow", "fill", json!(5));

    assert_loaded(&load_value(&input), &rich, &[], "unknown keys");
}

#[test]
fn invalid_booleans_fall_back_individually() {
    use serde_json::json;

    let rich = rich_config();
    let bad = [
        json!(null),
        json!(0),
        json!(1),
        json!("true"),
        json!("false"),
        json!([]),
        json!({}),
        json!([true]),
    ];

    assert_each_falls_back(&rich, "/startWithWindows", &bad, &|c| c.start_with_windows = true);
    for theme in THEMES {
        let p = prefix(theme);
        assert_each_falls_back(
            &rich,
            &format!("{p}/pictureSlideshow/includeSubfolders"),
            &bad,
            &|c| {
                background(c, theme).picture_slideshow.include_subfolders = false;
            },
        );
        assert_each_falls_back(&rich, &format!("{p}/pictureSlideshow/shuffle"), &bad, &|c| {
            background(c, theme).picture_slideshow.shuffle = false;
        });
        assert_each_falls_back(&rich, &format!("{p}/colorSlideshow/shuffle"), &bad, &|c| {
            background(c, theme).color_slideshow.shuffle = false;
        });
    }
}

#[test]
fn invalid_times_fall_back_individually() {
    use serde_json::json;

    // The other time (06:30 or 20:15) never equals the restored default.
    let rich = rich_config();
    let bad = [
        json!("7:00"),
        json!("24:00"),
        json!("12:60"),
        json!("07:00:00"),
        json!(" 07:00"),
        json!("0700"),
        json!("07-00"),
        json!(""),
        json!(700),
        json!(7.5),
        json!(null),
        json!(true),
        json!([]),
        json!({ "hour": 7, "minute": 0 }),
    ];
    assert_each_falls_back(&rich, "/schedule/lightStart", &bad, &|c| {
        c.schedule.light_start = time(7, 0)
    });
    assert_each_falls_back(&rich, "/schedule/darkStart", &bad, &|c| {
        c.schedule.dark_start = time(19, 0)
    });
}

#[test]
fn unknown_enums_fall_back_individually() {
    use serde_json::{Value, json};
    use yaw_core::appearance::Fit;
    use yaw_core::config::{Mode, Source};

    let rich = rich_config();
    let wrong_types = [
        json!(0),
        json!(null),
        json!(true),
        json!([]),
        json!({}),
        json!(["picture"]),
    ];
    let with_wrong_types = |names: &[&str]| -> Vec<Value> {
        names
            .iter()
            .map(|n| json!(n))
            .chain(wrong_types.iter().cloned())
            .collect()
    };
    let bad_sources = with_wrong_types(&["Picture", "COLOR", "None", "image", "", " color"]);
    let bad_modes = with_wrong_types(&["Slideshow", "SINGLE", "slide-show", ""]);
    let bad_fits = with_wrong_types(&["Center", "FILL", "cover", "fill ", ""]);

    for theme in THEMES {
        let p = prefix(theme);
        assert_each_falls_back(&rich, &format!("{p}/source"), &bad_sources, &|c| {
            background(c, theme).source = Source::None;
        });
        assert_each_falls_back(&rich, &format!("{p}/mode"), &bad_modes, &|c| {
            background(c, theme).mode = Mode::Single;
        });
        assert_each_falls_back(&rich, &format!("{p}/picture/fit"), &bad_fits, &|c| {
            background(c, theme).picture.fit = Fit::Fill;
        });
        assert_each_falls_back(&rich, &format!("{p}/pictureSlideshow/fit"), &bad_fits, &|c| {
            background(c, theme).picture_slideshow.fit = Fit::Fill;
        });
    }
}

#[test]
fn invalid_colors_use_their_theme_default() {
    use serde_json::json;
    use yaw_core::appearance::Color;

    let rich = rich_config();
    let bad = [
        json!("#FFF"),
        json!("FFFFFF"),
        json!("#GGGGGG"),
        json!(""),
        json!(" #123456"),
        json!("#1234567"),
        json!("red"),
        json!(16_777_215),
        json!(null),
        json!(true),
        json!([255, 255, 255]),
        json!({ "r": 1, "g": 2, "b": 3 }),
    ];

    for theme in THEMES {
        let p = prefix(theme);
        assert_each_falls_back(&rich, &format!("{p}/picture/fill"), &bad, &|c| {
            background(c, theme).picture.fill = bw(theme);
        });
        assert_each_falls_back(&rich, &format!("{p}/pictureSlideshow/fill"), &bad, &|c| {
            background(c, theme).picture_slideshow.fill = bw(theme);
        });
        assert_each_falls_back(&rich, &format!("{p}/color/value"), &bad, &|c| {
            background(c, theme).color.value = bw(theme);
        });

        // Valid colors in lower or mixed case load without a problem.
        let lower = Color::rgb(0xAB, 0xCD, 0xEF);
        let mixed = Color::rgb(0xA1, 0xB2, 0xC3);
        assert_loads_as(&rich, &format!("{p}/picture/fill"), json!("#abcdef"), &|c| {
            background(c, theme).picture.fill = lower;
        });
        assert_loads_as(
            &rich,
            &format!("{p}/pictureSlideshow/fill"),
            json!("#a1B2c3"),
            &|c| {
                background(c, theme).picture_slideshow.fill = mixed;
            },
        );
        assert_loads_as(&rich, &format!("{p}/color/value"), json!("#abcdef"), &|c| {
            background(c, theme).color.value = lower;
        });
    }
}

#[test]
fn invalid_intervals_fall_back_individually() {
    use serde_json::json;

    let rich = rich_config();
    let bad = [
        json!(0),
        json!(1441),
        json!(-1),
        json!(1.0),
        json!(1.5),
        json!(u64::from(u32::MAX) + 1),
        json!(u64::MAX),
        // 65 537 would narrow to 1 as a u16.
        json!(65_537),
        json!(null),
        json!("5"),
        json!("10"),
        json!(true),
        json!([]),
        json!({}),
    ];

    for theme in THEMES {
        let p = prefix(theme);
        let picture = format!("{p}/pictureSlideshow/intervalMinutes");
        let color = format!("{p}/colorSlideshow/intervalMinutes");
        assert_each_falls_back(&rich, &picture, &bad, &|c| {
            background(c, theme).picture_slideshow.interval_minutes = interval(5);
        });
        assert_each_falls_back(&rich, &color, &bad, &|c| {
            background(c, theme).color_slideshow.interval_minutes = interval(5);
        });

        for minutes in [1, 1440] {
            assert_loads_as(&rich, &picture, json!(minutes), &|c| {
                background(c, theme).picture_slideshow.interval_minutes = interval(minutes);
            });
            assert_loads_as(&rich, &color, json!(minutes), &|c| {
                background(c, theme).color_slideshow.interval_minutes = interval(minutes);
            });
        }
    }
}

#[test]
fn optional_paths_accept_only_null_or_nonempty_strings() {
    use serde_json::json;
    use std::path::PathBuf;

    let rich = rich_config();
    let bad = [
        json!(""),
        json!(0),
        json!(true),
        json!(false),
        json!([]),
        json!({}),
        json!(["Pictures"]),
    ];
    let unicode = "Bilder/Fotos \u{2013} Tag/\u{65E5}\u{672C}.png";

    for theme in THEMES {
        let p = prefix(theme);
        let path = format!("{p}/picture/path");
        let folder = format!("{p}/pictureSlideshow/folder");

        assert_each_falls_back(&rich, &path, &bad, &|c| background(c, theme).picture.path = None);
        assert_each_falls_back(&rich, &folder, &bad, &|c| {
            background(c, theme).picture_slideshow.folder = None;
        });

        assert_loads_as(&rich, &path, json!(null), &|c| {
            background(c, theme).picture.path = None
        });
        assert_loads_as(&rich, &folder, json!(null), &|c| {
            background(c, theme).picture_slideshow.folder = None;
        });
        // Nonempty strings are kept as written: no trimming, no existence or absolute-path check.
        for text in [unicode, " ", "does/not/exist"] {
            assert_loads_as(&rich, &path, json!(text), &|c| {
                background(c, theme).picture.path = Some(PathBuf::from(text));
            });
            assert_loads_as(&rich, &folder, json!(text), &|c| {
                background(c, theme).picture_slideshow.folder = Some(PathBuf::from(text));
            });
        }
    }
}

#[test]
fn invalid_containers_replace_only_their_subtree() {
    use serde_json::json;

    let rich = rich_config();
    let bad = [
        json!(null),
        json!([]),
        json!(["a"]),
        json!("x"),
        json!(0),
        json!(1.5),
        json!(true),
    ];
    for (pointer, reset) in container_defaults() {
        assert_each_falls_back(&rich, &pointer, &bad, reset.as_ref());
    }
}

#[test]
fn invalid_color_lists_fall_back_as_lists() {
    use serde_json::json;

    let rich = rich_config();
    let bad = [
        json!(null),
        json!("#FFFFFF"),
        json!(0),
        json!(true),
        json!({}),
        json!({ "0": "#FFFFFF" }),
    ];

    assert_each_falls_back(&rich, "/recentColors", &bad, &|c| c.recent_colors = vec![]);
    for theme in THEMES {
        let pointer = format!("{}/colorSlideshow/colors", prefix(theme));
        assert_each_falls_back(&rich, &pointer, &bad, &|c| {
            background(c, theme).color_slideshow.colors = vec![]
        });
    }
}

#[test]
fn invalid_color_items_are_dropped_in_place() {
    use serde_json::json;
    use yaw_core::appearance::{Color, Theme};
    use yaw_core::config::Config;

    fn list(config: &mut Config, which: usize) -> &mut Vec<Color> {
        match which {
            0 => &mut config.recent_colors,
            1 => &mut background(config, Theme::Light).color_slideshow.colors,
            _ => &mut background(config, Theme::Dark).color_slideshow.colors,
        }
    }
    let pointers = [
        "/recentColors",
        "/light/background/colorSlideshow/colors",
        "/dark/background/colorSlideshow/colors",
    ];

    let rich = rich_config();
    let a = Color::rgb(0xA1, 0xB2, 0xC3);
    let b = Color::rgb(0x0F, 0x0F, 0x0F);
    let bad_pairs = [
        (json!("#12345"), json!(7)),
        (json!(null), json!("#gggggg")),
        (json!([]), json!({})),
        (json!(true), json!("")),
        (json!("A1B2C3"), json!(["#A1B2C3"])),
    ];

    for (which, pointer) in pointers.iter().enumerate() {
        for (bad1, bad3) in &bad_pairs {
            let mut input = to_value(&rich);
            set(
                &mut input,
                pointer,
                json!(["#a1b2c3", bad1, "#0F0F0F", bad3, "#A1B2C3"]),
            );
            let mut expected = rich.clone();
            *list(&mut expected, which) = vec![a, b, a];
            let problems = [invalid(&format!("{pointer}/1")), invalid(&format!("{pointer}/3"))];
            assert_loaded(
                &load_value(&input),
                &expected,
                &problems,
                &format!("{pointer}: {bad1}, {bad3}"),
            );
        }

        // Empty lists and duplicates are valid.
        for (items, colors) in [
            (json!([]), vec![]),
            (json!(["#0F0F0F", "#0f0f0f", "#A1B2C3"]), vec![b, b, a]),
        ] {
            let mut input = to_value(&rich);
            set(&mut input, pointer, items.clone());
            let mut expected = rich.clone();
            *list(&mut expected, which) = colors;
            assert_loaded(
                &load_value(&input),
                &expected,
                &[],
                &format!("{pointer} = {items}"),
            );
        }
    }
}

#[test]
fn inactive_background_choices_are_retained_and_validated() {
    use serde_json::json;
    use yaw_core::appearance::Fit;
    use yaw_core::config::{Mode, Source};

    // No background change in either theme, yet every stored choice differs from its default.
    let mut base = rich_config();
    base.light.background.source = Source::None;
    base.light.background.mode = Mode::Slideshow;
    base.dark.background.source = Source::None;
    base.dark.background.mode = Mode::Single;
    assert_loaded(&load_value(&to_value(&base)), &base, &[], "inactive choices");

    // An invalid inactive setting falls back alone; the other inactive choices stay.
    assert_each_falls_back(
        &base,
        "/light/background/pictureSlideshow/fit",
        &[json!("zoom")],
        &|c| {
            c.light.background.picture_slideshow.fit = Fit::Fill;
        },
    );
    assert_each_falls_back(
        &base,
        "/dark/background/colorSlideshow/intervalMinutes",
        &[json!(0)],
        &|c| {
            c.dark.background.color_slideshow.interval_minutes = interval(5);
        },
    );

    // With a color slideshow active, the single color is inactive but still validated.
    let rich = rich_config();
    assert_eq!(rich.dark.background.source, Source::Color);
    assert_eq!(rich.dark.background.mode, Mode::Slideshow);
    assert_each_falls_back(&rich, "/dark/background/color/value", &[json!("#00000")], &|c| {
        c.dark.background.color.value = bw(yaw_core::appearance::Theme::Dark);
    });
}

#[test]
fn equal_start_times_restore_both_defaults() {
    use serde_json::json;

    let rich = rich_config();
    let mut expected = rich.clone();
    expected.schedule.light_start = time(7, 0);
    expected.schedule.dark_start = time(19, 0);

    for text in ["00:00", "07:00", "19:00", "23:59"] {
        let mut input = to_value(&rich);
        set(&mut input, "/schedule/lightStart", json!(text));
        set(&mut input, "/schedule/darkStart", json!(text));
        assert_loaded(&load_value(&input), &expected, &[same_start_times()], text);
    }
}

#[test]
fn time_fallback_that_creates_equality_reports_both_repairs() {
    use serde_json::json;

    let rich = rich_config();
    let mut expected = rich.clone();
    expected.schedule.light_start = time(7, 0);
    expected.schedule.dark_start = time(19, 0);

    // The invalid light start falls back to 07:00, which equals the dark start.
    let mut input = to_value(&rich);
    set(&mut input, "/schedule/lightStart", json!("nope"));
    set(&mut input, "/schedule/darkStart", json!("07:00"));
    let problems = [invalid("/schedule/lightStart"), same_start_times()];
    assert_loaded(&load_value(&input), &expected, &problems, "invalid light start");

    // The invalid dark start falls back to 19:00, which equals the light start.
    let mut input = to_value(&rich);
    set(&mut input, "/schedule/lightStart", json!("19:00"));
    set(&mut input, "/schedule/darkStart", json!(1900));
    let problems = [invalid("/schedule/darkStart"), same_start_times()];
    assert_loaded(&load_value(&input), &expected, &problems, "invalid dark start");
}

#[test]
fn problems_follow_schema_order_and_original_list_indices() {
    use yaw_core::appearance::Color;
    use yaw_core::config::{Mode, Source};

    // Keys in reverse order at the root and in the schedule.
    let text = r##"{
  "recentColors": ["#010203", "#nothex", "#a0b0c0", 5, "#010203"],
  "dark": {
    "background": {
      "pictureSlideshow": ["#bad", { "intervalMinutes": 0, "fit": "zoom" }],
      "source": "color"
    }
  },
  "light": {
    "background": {
      "picture": { "fill": "#123456", "fit": "zoom" },
      "mode": "slideshow"
    }
  },
  "schedule": { "darkStart": "07:00", "lightStart": "nope" },
  "startWithWindows": "yes",
  "version": 1
}
"##;

    let mut expected = literal_defaults();
    expected.light.background.mode = Mode::Slideshow;
    expected.light.background.picture.fill = Color::rgb(0x12, 0x34, 0x56);
    expected.dark.background.source = Source::Color;
    expected.recent_colors = vec![
        Color::rgb(0x01, 0x02, 0x03),
        Color::rgb(0xA0, 0xB0, 0xC0),
        Color::rgb(0x01, 0x02, 0x03),
    ];

    let problems = [
        invalid("/startWithWindows"),
        invalid("/schedule/lightStart"),
        same_start_times(),
        invalid("/light/background/picture/fit"),
        invalid("/dark/background/pictureSlideshow"),
        invalid("/recentColors/1"),
        invalid("/recentColors/3"),
    ];
    assert_loaded(&load_text(text), &expected, &problems, "problem order");
}
