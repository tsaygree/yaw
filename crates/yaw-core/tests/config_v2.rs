#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! Configuration version 2 (DESIGN.md §6.7, §7): each theme's spread, the displays' own settings
//! keyed by display key, the version 2 sample, the migration of version 1 files and the lenient
//! reading of every new value.
//!
//! Expected configurations are always built here, independently of the loader. Inputs are made by
//! writing a valid configuration and changing values that are known to exist. The version 2 types
//! are named only inside functions. All data is synthetic: placeholder paths that are never
//! touched, made-up display keys and names.

use serde_json::{Value, json};
use yaw_core::appearance::{Color, Fit, Theme};
use yaw_core::config::{Background, Config, ConfigProblem, LoadedConfig};
use yaw_core::state::DisplayKey;

// ---------------------------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------------------------

const SAMPLE_V1: &[u8] = include_bytes!("samples/config-v1.json");
const SAMPLE_V2: &[u8] = include_bytes!("samples/config-v2.json");

/// The display keys of the samples (made-up monitor paths, hashed), and short keys of the tests.
const KEY_A: &str = "2a1dd6d28adb6963";
const KEY_B: &str = "4836e6590b867877";
const KEY_C: &str = "c";

const THEMES: [Theme; 2] = [Theme::Light, Theme::Dark];

fn time(hour: u8, minute: u8) -> yaw_core::config::TimeOfDay {
    yaw_core::config::TimeOfDay::new(hour, minute).unwrap()
}

fn interval(minutes: u32) -> yaw_core::config::Interval {
    yaw_core::config::Interval::new(minutes).unwrap()
}

fn key(name: &str) -> DisplayKey {
    DisplayKey(name.to_string())
}

/// The theme's own default color: white for Light, black for Dark.
fn bw(theme: Theme) -> Color {
    match theme {
        Theme::Light => Color::WHITE,
        Theme::Dark => Color::BLACK,
    }
}

fn theme_name(theme: Theme) -> &'static str {
    match theme {
        Theme::Light => "light",
        Theme::Dark => "dark",
    }
}

/// The first-run background of a theme, written out here (DESIGN.md §7 first-run defaults).
fn literal_background(theme: Theme) -> Background {
    use yaw_core::config::{ColorSlideshow, Mode, Picture, PictureSlideshow, SingleColor, Source};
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

/// The default spread: different pictures, the same color (§6.7).
fn default_spread() -> yaw_core::config::SlideshowSpread {
    use yaw_core::config::{SlideshowSpread, Spread};
    SlideshowSpread {
        picture_slideshow: Spread::Different,
        color_slideshow: Spread::Same,
    }
}

/// The opposite of the default in both values.
fn other_spread() -> yaw_core::config::SlideshowSpread {
    use yaw_core::config::{SlideshowSpread, Spread};
    SlideshowSpread {
        picture_slideshow: Spread::Same,
        color_slideshow: Spread::Different,
    }
}

/// The first-run configuration, every field written out here.
fn literal_defaults() -> Config {
    use std::collections::BTreeMap;
    use yaw_core::config::{Schedule, ThemeSettings};
    Config {
        start_with_windows: true,
        schedule: Schedule {
            light_start: time(7, 0),
            dark_start: time(19, 0),
        },
        light: ThemeSettings {
            background: literal_background(Theme::Light),
            spread: default_spread(),
        },
        dark: ThemeSettings {
            background: literal_background(Theme::Dark),
            spread: default_spread(),
        },
        displays: BTreeMap::new(),
        recent_colors: vec![],
    }
}

/// The shared backgrounds of tests/samples/config-v1.json and config-v2.json.
fn sample_background(theme: Theme) -> Background {
    use std::path::PathBuf;
    use yaw_core::config::{ColorSlideshow, Mode, Picture, PictureSlideshow, SingleColor, Source};
    match theme {
        Theme::Light => Background {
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
        },
        Theme::Dark => Background {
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
        },
    }
}

/// The configuration of tests/samples/config-v1.json as version 2 reads it: the default spreads and
/// no display settings.
fn sample_v1_model() -> Config {
    use std::collections::BTreeMap;
    use yaw_core::config::{Schedule, ThemeSettings};
    Config {
        start_with_windows: true,
        schedule: Schedule {
            light_start: time(8, 0),
            dark_start: time(17, 0),
        },
        light: ThemeSettings {
            background: sample_background(Theme::Light),
            spread: default_spread(),
        },
        dark: ThemeSettings {
            background: sample_background(Theme::Dark),
            spread: default_spread(),
        },
        displays: BTreeMap::new(),
        recent_colors: vec![],
    }
}

/// The configuration of tests/samples/config-v2.json, written out here.
fn sample_v2_model() -> Config {
    use std::collections::BTreeMap;
    use std::path::PathBuf;
    use yaw_core::config::{
        ColorSlideshow, DisplaySettings, DisplayTheme, Mode, Picture, PictureSlideshow, Schedule,
        SingleColor, SlideshowSpread, Source, Spread, ThemeSettings,
    };
    let own_light = Background {
        source: Source::Picture,
        mode: Mode::Slideshow,
        picture: Picture {
            path: None,
            fit: Fit::Fill,
            fill: Color::WHITE,
        },
        picture_slideshow: PictureSlideshow {
            folder: Some(PathBuf::from("C:\\Users\\<you>\\Pictures\\HDR")),
            include_subfolders: false,
            interval_minutes: interval(1),
            shuffle: true,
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
    let own_dark = Background {
        source: Source::Color,
        mode: Mode::Single,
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
        color: SingleColor {
            value: Color::rgb(0x10, 0x20, 0x30),
        },
        color_slideshow: ColorSlideshow {
            colors: vec![],
            interval_minutes: interval(5),
            shuffle: false,
        },
    };
    Config {
        start_with_windows: true,
        schedule: Schedule {
            light_start: time(8, 0),
            dark_start: time(17, 0),
        },
        light: ThemeSettings {
            background: sample_background(Theme::Light),
            spread: SlideshowSpread {
                picture_slideshow: Spread::Same,
                color_slideshow: Spread::Same,
            },
        },
        dark: ThemeSettings {
            background: sample_background(Theme::Dark),
            spread: SlideshowSpread {
                picture_slideshow: Spread::Different,
                color_slideshow: Spread::Same,
            },
        },
        displays: BTreeMap::from([
            (
                key(KEY_A),
                DisplaySettings {
                    name: Some("OLED 27\u{2033}".to_string()),
                    light: Some(DisplayTheme {
                        background: own_light,
                    }),
                    dark: None,
                },
            ),
            (
                key(KEY_B),
                DisplaySettings {
                    name: None,
                    light: None,
                    dark: Some(DisplayTheme { background: own_dark }),
                },
            ),
        ]),
        recent_colors: vec![],
    }
}

/// A background in which every setting differs from both themes' defaults; `shade` varies it.
fn rich_background(shade: u8) -> Background {
    use std::path::PathBuf;
    use yaw_core::config::{ColorSlideshow, Mode, Picture, PictureSlideshow, SingleColor, Source};
    Background {
        source: Source::Color,
        mode: Mode::Slideshow,
        picture: Picture {
            path: Some(PathBuf::from(format!("Synthetic/Own{shade}/picture.png"))),
            fit: Fit::Span,
            fill: Color::rgb(0x0A, 0x0B, shade),
        },
        picture_slideshow: PictureSlideshow {
            folder: Some(PathBuf::from(format!("Synthetic/Own{shade}"))),
            include_subfolders: true,
            interval_minutes: interval(7),
            shuffle: true,
            fit: Fit::Stretch,
            fill: Color::rgb(0x1E, 0x3A, shade),
        },
        color: SingleColor {
            value: Color::rgb(0x4C, 0x4A, shade),
        },
        color_slideshow: ColorSlideshow {
            colors: vec![
                Color::rgb(0x11, 0x11, shade),
                Color::rgb(0x22, 0x22, shade),
                Color::rgb(0x11, 0x11, shade),
            ],
            interval_minutes: interval(3),
            shuffle: true,
        },
    }
}

/// A valid configuration in which every setting differs from its default: both spreads opposite to
/// the defaults and three displays, A with a name and its own Light, B without a name and its own
/// Dark, C with a name and both own themes.
fn rich_v2() -> Config {
    use std::collections::BTreeMap;
    use yaw_core::config::{DisplaySettings, DisplayTheme, Schedule, ThemeSettings};
    Config {
        start_with_windows: false,
        schedule: Schedule {
            light_start: time(6, 30),
            dark_start: time(20, 15),
        },
        light: ThemeSettings {
            background: rich_background(0x01),
            spread: other_spread(),
        },
        dark: ThemeSettings {
            background: rich_background(0x02),
            spread: other_spread(),
        },
        displays: BTreeMap::from([
            (
                key(KEY_A),
                DisplaySettings {
                    name: Some("Synthetic 27\u{2033}".to_string()),
                    light: Some(DisplayTheme {
                        background: rich_background(0x03),
                    }),
                    dark: None,
                },
            ),
            (
                key(KEY_B),
                DisplaySettings {
                    name: None,
                    light: None,
                    dark: Some(DisplayTheme {
                        background: rich_background(0x04),
                    }),
                },
            ),
            (
                key(KEY_C),
                DisplaySettings {
                    name: Some("Synthetic C".to_string()),
                    light: Some(DisplayTheme {
                        background: rich_background(0x05),
                    }),
                    dark: Some(DisplayTheme {
                        background: rich_background(0x06),
                    }),
                },
            ),
        ]),
        recent_colors: vec![Color::rgb(0x01, 0x02, 0x03), Color::rgb(0xA0, 0xB0, 0xC0)],
    }
}

fn display<'a>(config: &'a mut Config, name: &str) -> &'a mut yaw_core::config::DisplaySettings {
    config
        .displays
        .get_mut(&key(name))
        .unwrap_or_else(|| panic!("display {name}"))
}

fn own_theme<'a>(
    config: &'a mut Config,
    name: &str,
    theme: Theme,
) -> &'a mut Option<yaw_core::config::DisplayTheme> {
    let settings = display(config, name);
    match theme {
        Theme::Light => &mut settings.light,
        Theme::Dark => &mut settings.dark,
    }
}

/// A display's own background of `theme`, which must exist.
fn own_background<'a>(config: &'a mut Config, name: &str, theme: Theme) -> &'a mut Background {
    &mut own_theme(config, name, theme)
        .as_mut()
        .unwrap_or_else(|| panic!("{name} has its own {theme:?}"))
        .background
}

fn spread(config: &mut Config, theme: Theme) -> &mut yaw_core::config::SlideshowSpread {
    match theme {
        Theme::Light => &mut config.light.spread,
        Theme::Dark => &mut config.dark.spread,
    }
}

/// The written form of a valid configuration, as a JSON value to change.
fn to_value(config: &Config) -> Value {
    serde_json::from_str(&config.to_json().unwrap()).unwrap()
}

/// Replaces the value at `pointer`, which must already exist.
fn set(value: &mut Value, pointer: &str, new: Value) {
    let slot = value
        .pointer_mut(pointer)
        .unwrap_or_else(|| panic!("no value at {pointer}"));
    *slot = new;
}

/// Removes the key at `pointer`, which must already exist (no escaped segments).
fn remove(value: &mut Value, pointer: &str) {
    let (parent, key) = pointer.rsplit_once('/').unwrap();
    let object = value
        .pointer_mut(parent)
        .and_then(Value::as_object_mut)
        .unwrap_or_else(|| panic!("no object at {parent:?}"));
    assert!(object.remove(key).is_some(), "no key at {pointer}");
}

/// Adds a key the object at `parent` does not have.
fn insert(value: &mut Value, parent: &str, key: &str, new: Value) {
    let object = value
        .pointer_mut(parent)
        .and_then(Value::as_object_mut)
        .unwrap_or_else(|| panic!("no object at {parent:?}"));
    assert!(
        object.insert(key.to_owned(), new).is_none(),
        "{parent}/{key} already exists"
    );
}

fn load_value(value: &Value) -> LoadedConfig {
    let bytes = serde_json::to_vec(value).unwrap();
    Config::load(Some(&bytes))
}

fn load_text(text: &str) -> LoadedConfig {
    Config::load(Some(text.as_bytes()))
}

fn invalid(pointer: &str) -> ConfigProblem {
    ConfigProblem {
        pointer: pointer.to_owned(),
        kind: yaw_core::config::ConfigProblemKind::Invalid,
    }
}

fn assert_loaded(loaded: &LoadedConfig, config: &Config, problems: &[ConfigProblem], context: &str) {
    assert_eq!(loaded.outcome, yaw_core::config::LoadOutcome::Loaded, "{context}");
    assert_eq!(loaded.config, *config, "{context}");
    assert_eq!(loaded.problems, problems, "{context}");
}

/// Sets `new` at `pointer` in the written `base` and checks the result: `change` applied to `base`,
/// with `problems`.
fn assert_set(
    base: &Config,
    pointer: &str,
    new: Value,
    change: &dyn Fn(&mut Config),
    problems: &[ConfigProblem],
) {
    let mut expected = base.clone();
    change(&mut expected);
    let mut input = to_value(base);
    set(&mut input, pointer, new.clone());
    assert_loaded(
        &load_value(&input),
        &expected,
        problems,
        &format!("{pointer} = {new}"),
    );
}

/// Sets each bad value at `pointer` and checks that only that setting falls back (`reset` applied
/// to `base`, which must change it), with one Invalid problem at `pointer`.
fn assert_each_falls_back(base: &Config, pointer: &str, bad_values: &[Value], reset: &dyn Fn(&mut Config)) {
    let mut expected = base.clone();
    reset(&mut expected);
    assert_ne!(
        expected, *base,
        "{pointer}: the base must differ from the fallback"
    );
    for bad in bad_values {
        assert_set(base, pointer, bad.clone(), reset, &[invalid(pointer)]);
    }
}

/// Values of every JSON type except an object, for containers.
fn not_objects() -> Vec<Value> {
    vec![
        json!(null),
        json!(true),
        json!(false),
        json!(0),
        json!(1.5),
        json!(""),
        json!("x"),
        json!([]),
        json!([{}]),
    ]
}

// ---------------------------------------------------------------------------------------------
// Defaults and the samples
// ---------------------------------------------------------------------------------------------

#[test]
fn literal_v2_defaults_are_exact() {
    use yaw_core::config::{SlideshowSpread, Spread, ThemeSettings};

    let literal = literal_defaults();
    assert_eq!(Config::default(), literal);
    assert_eq!(ThemeSettings::defaults(Theme::Light), literal.light);
    assert_eq!(ThemeSettings::defaults(Theme::Dark), literal.dark);
    let expected_spread = SlideshowSpread {
        picture_slideshow: Spread::Different,
        color_slideshow: Spread::Same,
    };
    for theme in THEMES {
        assert_eq!(
            ThemeSettings::defaults(theme).spread,
            expected_spread,
            "{theme:?}"
        );
        assert_eq!(
            ThemeSettings::defaults(theme).background,
            literal_background(theme),
            "{theme:?}"
        );
    }
    assert_eq!(Config::default().light.spread, expected_spread);
    assert_eq!(Config::default().dark.spread, expected_spread);
    assert!(Config::default().displays.is_empty());
    assert_ne!(Spread::Same, Spread::Different);
}

#[test]
fn sample_v2_loads_and_rewrites_identically() {
    let loaded = Config::load(Some(SAMPLE_V2));
    assert_loaded(&loaded, &sample_v2_model(), &[], "sample v2");
    let written = loaded.config.to_json().unwrap();
    assert_eq!(written.as_bytes(), SAMPLE_V2);
    assert_eq!(sample_v2_model().to_json().unwrap().as_bytes(), SAMPLE_V2);
    assert_loaded(
        &Config::load(Some(written.as_bytes())),
        &sample_v2_model(),
        &[],
        "sample v2 rewritten",
    );
}

// ---------------------------------------------------------------------------------------------
// Versions
// ---------------------------------------------------------------------------------------------

#[test]
fn v1_ignores_v2_only_fields() {
    use yaw_core::config::Source;

    let sample: Value = serde_json::from_slice(SAMPLE_V1).unwrap();
    assert_eq!(sample["version"], json!(1));
    assert_loaded(
        &Config::load(Some(SAMPLE_V1)),
        &sample_v1_model(),
        &[],
        "sample v1",
    );

    let valid_entry = json!({
        "name": "Synthetic 27\u{2033}",
        "light": { "background": { "source": "color", "color": { "value": "#102030" } } },
        "dark": null
    });
    let cases = [
        (
            json!({ "pictureSlideshow": "same", "colorSlideshow": "different" }),
            json!({ "pictureSlideshow": "same", "colorSlideshow": "different" }),
            json!({ KEY_A: valid_entry }),
        ),
        (json!(null), json!([]), json!(null)),
        (json!([]), json!(null), json!([])),
        (
            json!({ "pictureSlideshow": 5, "colorSlideshow": "SAME" }),
            json!("same"),
            json!({ "": 5, KEY_B: { "name": 5, "light": 7, "dark": { "background": 3 } } }),
        ),
    ];
    for (light, dark, displays) in cases {
        let context = format!("v1 with {light}, {dark}, {displays}");
        let mut input = sample.clone();
        insert(&mut input, "/light", "spread", light.clone());
        insert(&mut input, "/dark", "spread", dark.clone());
        insert(&mut input, "", "displays", displays.clone());
        assert_loaded(&load_value(&input), &sample_v1_model(), &[], &context);

        // An invalid version 1 setting beside them keeps only its own problem.
        set(&mut input, "/light/background/source", json!("video"));
        let mut expected = sample_v1_model();
        expected.light.background.source = Source::None;
        assert_loaded(
            &load_value(&input),
            &expected,
            &[invalid("/light/background/source")],
            &format!("{context}, invalid source"),
        );
    }
}

#[test]
fn missing_v2_fields_use_contextual_defaults() {
    use std::collections::BTreeMap;
    use yaw_core::config::{Spread, ThemeSettings};

    assert_loaded(
        &load_text(r#"{"version":2}"#),
        &literal_defaults(),
        &[],
        "version only",
    );
    assert_loaded(
        &load_text("{\"version\": 2}\n"),
        &literal_defaults(),
        &[],
        "version only, LF",
    );

    let rich = rich_v2();
    let check_removed = |pointer: &str, reset: &dyn Fn(&mut Config)| {
        let mut input = to_value(&rich);
        remove(&mut input, pointer);
        let mut expected = rich.clone();
        reset(&mut expected);
        assert_ne!(expected, rich, "{pointer}: the base must differ from the default");
        assert_loaded(&load_value(&input), &expected, &[], &format!("without {pointer}"));
    };
    let check_empty = |pointer: &str, reset: &dyn Fn(&mut Config)| {
        let mut expected = rich.clone();
        reset(&mut expected);
        assert_ne!(expected, rich, "{pointer}: the base must differ from the default");
        assert_set(&rich, pointer, json!({}), reset, &[]);
    };

    for theme in THEMES {
        let name = theme_name(theme);
        let reset_spread = move |c: &mut Config| *spread(c, theme) = default_spread();
        check_removed(&format!("/{name}/spread"), &reset_spread);
        check_empty(&format!("/{name}/spread"), &reset_spread);
        // A missing value takes its default; the other keeps its own value.
        check_removed(&format!("/{name}/spread/pictureSlideshow"), &|c| {
            spread(c, theme).picture_slideshow = Spread::Different;
        });
        check_removed(&format!("/{name}/spread/colorSlideshow"), &|c| {
            spread(c, theme).color_slideshow = Spread::Same;
        });
        // An empty theme: its background and its spread take the theme's defaults.
        check_empty(&format!("/{name}"), &|c| {
            let defaults = ThemeSettings {
                background: literal_background(theme),
                spread: default_spread(),
            };
            match theme {
                Theme::Light => c.light = defaults,
                Theme::Dark => c.dark = defaults,
            }
        });
    }
    let no_displays = |c: &mut Config| c.displays = BTreeMap::new();
    check_removed("/displays", &no_displays);
    check_empty("/displays", &no_displays);

    // A display entry without any value: no name and the shared settings in both themes.
    let mut input = to_value(&rich);
    set(&mut input, &format!("/displays/{KEY_C}"), json!({}));
    let mut expected = rich.clone();
    let c = display(&mut expected, KEY_C);
    c.name = None;
    c.light = None;
    c.dark = None;
    assert_loaded(&load_value(&input), &expected, &[], "empty display entry");
}

// ---------------------------------------------------------------------------------------------
// Spreads
// ---------------------------------------------------------------------------------------------

#[test]
fn invalid_spread_values_fall_back_alone() {
    use yaw_core::config::{Spread, ThemeSettings};

    let rich = rich_v2();
    let bad_leaves = [
        json!(null),
        json!(true),
        json!(0),
        json!(1),
        json!({}),
        json!([]),
        json!(["same"]),
        json!(""),
        json!("unknown"),
        json!("Same"),
        json!("SAME"),
        json!("Different"),
        json!("DIFFERENT"),
        json!(" same"),
        json!("different "),
    ];

    for theme in THEMES {
        let name = theme_name(theme);

        // The whole spread.
        assert_each_falls_back(&rich, &format!("/{name}/spread"), &not_objects(), &|c| {
            *spread(c, theme) = default_spread();
        });

        // Each value alone; the other keeps its own value.
        assert_each_falls_back(
            &rich,
            &format!("/{name}/spread/pictureSlideshow"),
            &bad_leaves,
            &|c| spread(c, theme).picture_slideshow = Spread::Different,
        );
        assert_each_falls_back(
            &rich,
            &format!("/{name}/spread/colorSlideshow"),
            &bad_leaves,
            &|c| spread(c, theme).color_slideshow = Spread::Same,
        );

        // Both values are accepted for both slideshows.
        for (text, value) in [("same", Spread::Same), ("different", Spread::Different)] {
            assert_set(
                &rich,
                &format!("/{name}/spread/pictureSlideshow"),
                json!(text),
                &|c| spread(c, theme).picture_slideshow = value,
                &[],
            );
            assert_set(
                &rich,
                &format!("/{name}/spread/colorSlideshow"),
                json!(text),
                &|c| spread(c, theme).color_slideshow = value,
                &[],
            );
        }

        // An invalid theme replaces its background and its spread, with one problem.
        assert_each_falls_back(&rich, &format!("/{name}"), &not_objects(), &|c| {
            let defaults = ThemeSettings {
                background: literal_background(theme),
                spread: default_spread(),
            };
            match theme {
                Theme::Light => c.light = defaults,
                Theme::Dark => c.dark = defaults,
            }
        });
    }
}

// ---------------------------------------------------------------------------------------------
// Displays
// ---------------------------------------------------------------------------------------------

#[test]
fn invalid_display_containers_and_entries_are_local() {
    use std::collections::BTreeMap;

    let rich = rich_v2();

    // Missing: quietly none.
    let mut input = to_value(&rich);
    remove(&mut input, "/displays");
    let mut expected = rich.clone();
    expected.displays = BTreeMap::new();
    assert_loaded(&load_value(&input), &expected, &[], "no displays");

    // Not an object: none, with one problem.
    let bad = [
        json!(null),
        json!([]),
        json!([{ KEY_A: {} }]),
        json!(true),
        json!(0),
        json!("x"),
    ];
    assert_each_falls_back(&rich, "/displays", &bad, &|c| c.displays = BTreeMap::new());

    // Bad entries are dropped, each with one problem in key order; the valid entries stay.
    for empty_key_value in [json!({ "name": "Synthetic" }), json!(5)] {
        let mut input = to_value(&rich);
        insert(&mut input, "/displays", "", empty_key_value.clone());
        insert(&mut input, "/displays", "b", json!(5));
        insert(&mut input, "/displays", "d", json!(null));
        insert(&mut input, "/displays", "e", json!([{ "name": "Synthetic" }]));
        insert(&mut input, "/displays", "f", json!("x"));
        insert(&mut input, "/displays", "zz", json!(true));
        let problems = [
            invalid("/displays/"),
            invalid("/displays/b"),
            invalid("/displays/d"),
            invalid("/displays/e"),
            invalid("/displays/f"),
            invalid("/displays/zz"),
        ];
        assert_loaded(
            &load_value(&input),
            &rich,
            &problems,
            &format!("bad entries, empty key = {empty_key_value}"),
        );
    }
}

#[test]
fn names_accept_only_null_or_nonempty_strings() {
    let rich = rich_v2();
    let valid = [
        "Synthetic 27\u{2033}",
        "OLED",
        " ",
        "  padded  ",
        "\u{65E5}\u{672C} \u{30E2}\u{30CB}\u{30BF}\u{30FC}",
    ];
    let bad = [
        json!(""),
        json!(true),
        json!(false),
        json!(0),
        json!(1.5),
        json!({}),
        json!({ "name": "Synthetic" }),
        json!([]),
        json!(["Synthetic"]),
    ];

    for name in [KEY_A, KEY_B, KEY_C] {
        let pointer = format!("/displays/{name}/name");
        let no_name = move |c: &mut Config| display(c, name).name = None;

        let mut input = to_value(&rich);
        remove(&mut input, &pointer);
        let mut expected = rich.clone();
        no_name(&mut expected);
        assert_loaded(&load_value(&input), &expected, &[], &format!("without {pointer}"));

        assert_set(&rich, &pointer, json!(null), &no_name, &[]);
        for text in valid {
            assert_set(
                &rich,
                &pointer,
                json!(text),
                &|c| display(c, name).name = Some(text.to_string()),
                &[],
            );
        }
        for value in &bad {
            assert_set(&rich, &pointer, value.clone(), &no_name, &[invalid(&pointer)]);
        }
    }
}

#[test]
fn display_theme_containers_preserve_null_and_default_distinctions() {
    use yaw_core::config::DisplayTheme;

    // The shared themes are not the defaults, so a display's defaults are not copied from them.
    let rich = rich_v2();
    assert_ne!(rich.light.background, literal_background(Theme::Light));
    assert_ne!(rich.dark.background, literal_background(Theme::Dark));

    let bad_themes = [
        json!(true),
        json!(0),
        json!(1.5),
        json!(""),
        json!("x"),
        json!([]),
        json!([{ "background": {} }]),
    ];
    let bad_backgrounds = [
        json!(null),
        json!(true),
        json!(5),
        json!("x"),
        json!([]),
        json!([{}]),
    ];

    for name in [KEY_A, KEY_B, KEY_C] {
        for theme in THEMES {
            let pointer = format!("/displays/{name}/{}", theme_name(theme));
            let shared = move |c: &mut Config| *own_theme(c, name, theme) = None;
            let defaults = move |c: &mut Config| {
                *own_theme(c, name, theme) = Some(DisplayTheme {
                    background: literal_background(theme),
                });
            };

            // Missing or null: the shared settings.
            let mut input = to_value(&rich);
            remove(&mut input, &pointer);
            let mut expected = rich.clone();
            shared(&mut expected);
            assert_loaded(&load_value(&input), &expected, &[], &format!("without {pointer}"));
            assert_set(&rich, &pointer, json!(null), &shared, &[]);

            // An object without a background: the display's own settings, the theme's defaults.
            for value in [
                json!({}),
                json!({ "futureSetting": 1 }),
                json!({ "background": {} }),
            ] {
                assert_set(&rich, &pointer, value, &defaults, &[]);
            }

            // Not an object: the shared settings, with one problem.
            for value in &bad_themes {
                assert_set(&rich, &pointer, value.clone(), &shared, &[invalid(&pointer)]);
            }

            // An invalid background: own settings with the theme's defaults, one problem there.
            let background = format!("{pointer}/background");
            for value in &bad_backgrounds {
                let mut input = to_value(&rich);
                set(&mut input, &pointer, json!({ "background": value }));
                let mut expected = rich.clone();
                defaults(&mut expected);
                assert_loaded(
                    &load_value(&input),
                    &expected,
                    &[invalid(&background)],
                    &format!("{background} = {value}"),
                );
            }
        }
    }
}

#[test]
fn own_background_leaves_recover_against_their_theme() {
    use yaw_core::config::{Mode, Source};

    type Reset = fn(&mut Background, Theme);
    let cases: [(&str, Vec<Value>, Reset); 20] = [
        (
            "/source",
            vec![json!("video"), json!("Color"), json!(1)],
            |b, _| b.source = Source::None,
        ),
        ("/mode", vec![json!("slide"), json!(null)], |b, _| {
            b.mode = Mode::Single
        }),
        ("/picture", vec![json!(5), json!([])], |b, t| {
            b.picture = literal_background(t).picture
        }),
        ("/picture/path", vec![json!(""), json!(0), json!([])], |b, _| {
            b.picture.path = None
        }),
        ("/picture/fit", vec![json!("zoom"), json!(true)], |b, _| {
            b.picture.fit = Fit::Fill
        }),
        ("/picture/fill", vec![json!("#FFF"), json!(16_777_215)], |b, t| {
            b.picture.fill = bw(t)
        }),
        ("/pictureSlideshow", vec![json!("x"), json!(null)], |b, t| {
            b.picture_slideshow = literal_background(t).picture_slideshow;
        }),
        (
            "/pictureSlideshow/folder",
            vec![json!(""), json!(false)],
            |b, _| {
                b.picture_slideshow.folder = None;
            },
        ),
        (
            "/pictureSlideshow/includeSubfolders",
            vec![json!("yes"), json!(1)],
            |b, _| {
                b.picture_slideshow.include_subfolders = false;
            },
        ),
        (
            "/pictureSlideshow/intervalMinutes",
            vec![json!(0), json!(1441), json!("5")],
            |b, _| {
                b.picture_slideshow.interval_minutes = interval(5);
            },
        ),
        (
            "/pictureSlideshow/shuffle",
            vec![json!(0), json!("true")],
            |b, _| {
                b.picture_slideshow.shuffle = false;
            },
        ),
        (
            "/pictureSlideshow/fit",
            vec![json!("Cover"), json!({})],
            |b, _| {
                b.picture_slideshow.fit = Fit::Fill;
            },
        ),
        ("/pictureSlideshow/fill", vec![json!(7), json!("red")], |b, t| {
            b.picture_slideshow.fill = bw(t);
        }),
        ("/color", vec![json!("x"), json!([{}])], |b, t| {
            b.color = literal_background(t).color
        }),
        ("/color/value", vec![json!("red"), json!(null)], |b, t| {
            b.color.value = bw(t)
        }),
        ("/colorSlideshow", vec![json!(null), json!(1)], |b, t| {
            b.color_slideshow = literal_background(t).color_slideshow;
        }),
        ("/colorSlideshow/colors", vec![json!("x"), json!({})], |b, _| {
            b.color_slideshow.colors = vec![];
        }),
        (
            "/colorSlideshow/intervalMinutes",
            vec![json!(-1), json!(1.5)],
            |b, _| {
                b.color_slideshow.interval_minutes = interval(5);
            },
        ),
        (
            "/colorSlideshow/shuffle",
            vec![json!("true"), json!([])],
            |b, _| {
                b.color_slideshow.shuffle = false;
            },
        ),
        ("", vec![json!(null), json!(5)], |b, t| *b = literal_background(t)),
    ];

    let rich = rich_v2();
    for theme in THEMES {
        let base = format!("/displays/{KEY_C}/{}/background", theme_name(theme));
        for (suffix, bad, reset) in &cases {
            let pointer = format!("{base}{suffix}");
            assert_each_falls_back(&rich, &pointer, bad, &|c| {
                reset(own_background(c, KEY_C, theme), theme);
            });
        }

        // Invalid colors are dropped one by one, in order; the rest of the display stays.
        let a = Color::rgb(0xA1, 0xB2, 0xC3);
        let b = Color::rgb(0x0F, 0x0F, 0x0F);
        let list = format!("{base}/colorSlideshow/colors");
        let mut expected = rich.clone();
        own_background(&mut expected, KEY_C, theme).color_slideshow.colors = vec![a, b, a];
        let mut input = to_value(&rich);
        set(
            &mut input,
            &list,
            json!(["#a1b2c3", 7, "#0F0F0F", "#nothex", "#A1B2C3"]),
        );
        assert_loaded(
            &load_value(&input),
            &expected,
            &[invalid(&format!("{list}/1")), invalid(&format!("{list}/3"))],
            &list,
        );
    }
}

#[test]
fn unknown_v2_keys_are_ignored_at_every_depth() {
    let rich = rich_v2();
    let mut input = to_value(&rich);
    let corrupt = json!({
        "version": "x",
        "name": 5,
        "light": 7,
        "dark": [],
        "background": null,
        "spread": "x",
        "pictureSlideshow": "SAME",
        "displays": 5
    });

    let mut parents = vec!["/light/spread".to_owned(), "/dark/spread".to_owned()];
    for (name, themes) in [
        (KEY_A, vec![Theme::Light]),
        (KEY_B, vec![Theme::Dark]),
        (KEY_C, vec![Theme::Light, Theme::Dark]),
    ] {
        parents.push(format!("/displays/{name}"));
        for theme in themes {
            let own = format!("/displays/{name}/{}", theme_name(theme));
            parents.push(own.clone());
            let background = format!("{own}/background");
            parents.push(background.clone());
            for child in ["picture", "pictureSlideshow", "color", "colorSlideshow"] {
                parents.push(format!("{background}/{child}"));
            }
        }
    }
    for (index, parent) in parents.iter().enumerate() {
        insert(&mut input, parent, "futureSetting", json!(index));
        insert(&mut input, parent, "futureObject", corrupt.clone());
    }

    // A spread means nothing for one display: ignored, valid or not.
    insert(
        &mut input,
        &format!("/displays/{KEY_C}/light"),
        "spread",
        json!({ "pictureSlideshow": "same", "colorSlideshow": "different" }),
    );
    insert(&mut input, &format!("/displays/{KEY_C}/dark"), "spread", json!(5));
    insert(
        &mut input,
        &format!("/displays/{KEY_A}/light"),
        "spread",
        json!({ "pictureSlideshow": 1 }),
    );
    // Known names at the wrong depth are unknown there.
    insert(
        &mut input,
        &format!("/displays/{KEY_B}"),
        "background",
        json!("broken"),
    );
    insert(&mut input, &format!("/displays/{KEY_B}"), "displays", json!([]));
    insert(&mut input, "/light/spread", "background", json!(1));

    let loaded = load_value(&input);
    assert_loaded(&loaded, &rich, &[], "unknown keys");
    assert_eq!(
        loaded.config.to_json().unwrap(),
        rich.to_json().unwrap(),
        "ignored values are not written"
    );
}

#[test]
fn display_key_problem_pointers_escape_one_segment() {
    use std::collections::BTreeMap;
    use yaw_core::config::{DisplaySettings, DisplayTheme};

    let odd = "a~/b";
    let mut config = rich_v2();
    config.displays = BTreeMap::from([(
        key(odd),
        DisplaySettings {
            name: Some("Synthetic".to_string()),
            light: Some(DisplayTheme {
                background: rich_background(0x07),
            }),
            dark: None,
        },
    )]);

    // The valid configuration round-trips with the key as written.
    let written = config.to_json().unwrap();
    let value: Value = serde_json::from_str(&written).unwrap();
    assert!(value["displays"].get(odd).is_some(), "{written}");
    assert_loaded(&load_text(&written), &config, &[], "odd key");

    let mut input = value;
    set(&mut input, "/displays/a~0~1b/name", json!(5));
    set(
        &mut input,
        "/displays/a~0~1b/light/background/colorSlideshow/colors/1",
        json!("#nothex"),
    );
    let mut expected = config.clone();
    display(&mut expected, odd).name = None;
    own_background(&mut expected, odd, Theme::Light)
        .color_slideshow
        .colors
        .remove(1);
    assert_loaded(
        &load_value(&input),
        &expected,
        &[
            invalid("/displays/a~0~1b/name"),
            invalid("/displays/a~0~1b/light/background/colorSlideshow/colors/1"),
        ],
        "escaped pointers",
    );
}

// ---------------------------------------------------------------------------------------------
// Problem order
// ---------------------------------------------------------------------------------------------

#[test]
fn v2_problems_follow_schema_and_key_order() {
    use std::collections::BTreeMap;
    use yaw_core::config::{DisplaySettings, DisplayTheme};

    // Keys in reverse order at every level, displays too.
    let text = r##"{
  "recentColors": ["#010203", 5, "#a0b0c0"],
  "displays": {
    "z": { "dark": 5, "light": { "background": { "source": "video" } }, "name": "" },
    "m": { "dark": { "background": { "mode": "slide" } }, "light": 7, "name": 3 },
    "a": 4
  },
  "dark": {
    "spread": { "colorSlideshow": "SAME", "pictureSlideshow": 1 },
    "background": { "source": 9 }
  },
  "light": {
    "spread": 5,
    "background": { "mode": "x" }
  },
  "schedule": { "darkStart": "x", "lightStart": "08:00" },
  "startWithWindows": "yes",
  "version": 2
}
"##;

    let mut expected = literal_defaults();
    expected.schedule.light_start = time(8, 0);
    expected.displays = BTreeMap::from([
        (
            key("m"),
            DisplaySettings {
                name: None,
                light: None,
                dark: Some(DisplayTheme {
                    background: literal_background(Theme::Dark),
                }),
            },
        ),
        (
            key("z"),
            DisplaySettings {
                name: None,
                light: Some(DisplayTheme {
                    background: literal_background(Theme::Light),
                }),
                dark: None,
            },
        ),
    ]);
    expected.recent_colors = vec![Color::rgb(0x01, 0x02, 0x03), Color::rgb(0xA0, 0xB0, 0xC0)];

    let problems = [
        invalid("/startWithWindows"),
        invalid("/schedule/darkStart"),
        invalid("/light/background/mode"),
        invalid("/light/spread"),
        invalid("/dark/background/source"),
        invalid("/dark/spread/pictureSlideshow"),
        invalid("/dark/spread/colorSlideshow"),
        invalid("/displays/a"),
        invalid("/displays/m/name"),
        invalid("/displays/m/light"),
        invalid("/displays/m/dark/background/mode"),
        invalid("/displays/z/name"),
        invalid("/displays/z/light/background/source"),
        invalid("/displays/z/dark"),
        invalid("/recentColors/1"),
    ];
    assert_loaded(&load_text(text), &expected, &problems, "problem order");

    // An invalid parent gets the only problem: nothing below it is read.
    let text = r#"{
  "version": 2,
  "light": ["spread", { "pictureSlideshow": 1 }],
  "displays": [{ "k": { "name": 5 } }]
}"#;
    let problems = [invalid("/light"), invalid("/displays")];
    assert_loaded(
        &load_text(text),
        &literal_defaults(),
        &problems,
        "invalid parents",
    );

    let text = r#"{
  "version": 2,
  "dark": { "spread": [{ "colorSlideshow": 1 }] },
  "displays": { "k": [{ "name": 5 }], "n": { "dark": ["background"], "light": { "background": 1 } } }
}"#;
    let mut expected = literal_defaults();
    expected.displays = BTreeMap::from([(
        key("n"),
        DisplaySettings {
            name: None,
            light: Some(DisplayTheme {
                background: literal_background(Theme::Light),
            }),
            dark: None,
        },
    )]);
    let problems = [
        invalid("/dark/spread"),
        invalid("/displays/k"),
        invalid("/displays/n/light/background"),
        invalid("/displays/n/dark"),
    ];
    assert_loaded(&load_text(text), &expected, &problems, "invalid children");
}
