#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! Properties of the configuration model (DESIGN.md §7): every valid configuration survives a round
//! trip through its file, and every invalid setting falls back alone, to its own default.
//!
//! Generated configurations are built directly from typed values, independently of the loader.
//! Failure persistence is off, so nothing is written next to the sources; a failure message carries
//! the minimal failing input.

// ---------------------------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------------------------

fn time(hour: u8, minute: u8) -> yaw_core::config::TimeOfDay {
    yaw_core::config::TimeOfDay::new(hour, minute).unwrap()
}

/// The time `minutes` after midnight (below 1440).
fn time_at(minutes: u16) -> yaw_core::config::TimeOfDay {
    time(
        u8::try_from(minutes / 60).unwrap(),
        u8::try_from(minutes % 60).unwrap(),
    )
}

fn interval(minutes: u32) -> yaw_core::config::Interval {
    yaw_core::config::Interval::new(minutes).unwrap()
}

const THEMES: [yaw_core::appearance::Theme; 2] = [
    yaw_core::appearance::Theme::Light,
    yaw_core::appearance::Theme::Dark,
];

fn bw(theme: yaw_core::appearance::Theme) -> yaw_core::appearance::Color {
    use yaw_core::appearance::{Color, Theme};
    match theme {
        Theme::Light => Color::WHITE,
        Theme::Dark => Color::BLACK,
    }
}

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

/// At least 128 cases (more if PROPTEST_CASES asks for it); no failure files.
fn runner() -> proptest::test_runner::TestRunner {
    use proptest::test_runner::{Config, TestRunner};
    let defaults = Config::default();
    let cases = defaults.cases.max(128);
    TestRunner::new(Config {
        cases,
        failure_persistence: None,
        ..defaults
    })
}

// ---------------------------------------------------------------------------------------------
// Strategies for valid configurations
// ---------------------------------------------------------------------------------------------

fn color_strategy() -> proptest::strategy::BoxedStrategy<yaw_core::appearance::Color> {
    use proptest::prelude::*;
    use yaw_core::appearance::Color;
    (any::<u8>(), any::<u8>(), any::<u8>())
        .prop_map(|(r, g, b)| Color::rgb(r, g, b))
        .boxed()
}

/// Color lists of `min..=6` items: arbitrary colors, or a few distinct ones so duplicates are common.
fn colors_strategy(min: usize) -> proptest::strategy::BoxedStrategy<Vec<yaw_core::appearance::Color>> {
    use proptest::collection::vec;
    use proptest::prelude::*;
    use proptest::sample::select;
    use yaw_core::appearance::Color;
    let few = vec![Color::WHITE, Color::BLACK, Color::rgb(0x1E, 0x3A, 0x8A)];
    prop_oneof![vec(color_strategy(), min..=6), vec(select(few), min..=6)].boxed()
}

/// Optional nonempty synthetic paths, some with non-ASCII text.
fn path_strategy() -> proptest::strategy::BoxedStrategy<Option<std::path::PathBuf>> {
    use proptest::prelude::*;
    use proptest::sample::select;
    use std::path::PathBuf;
    let fixed = select(vec![
        "Pictures/Day",
        "C:\\Users\\<you>\\Pictures\\Night",
        "Bilder/Fotos \u{2013} Tag",
        "\u{65E5}\u{672C}/\u{5199}\u{771F}.png",
        " ",
        "a",
    ])
    .prop_map(PathBuf::from);
    let generated = "\\PC{1,16}".prop_map(PathBuf::from);
    proptest::option::of(prop_oneof![fixed, generated]).boxed()
}

fn fit_strategy() -> proptest::strategy::BoxedStrategy<yaw_core::appearance::Fit> {
    use proptest::prelude::*;
    use proptest::sample::select;
    use yaw_core::appearance::Fit;
    select(vec![
        Fit::Fill,
        Fit::Fit,
        Fit::Stretch,
        Fit::Tile,
        Fit::Center,
        Fit::Span,
    ])
    .boxed()
}

fn interval_strategy() -> proptest::strategy::BoxedStrategy<yaw_core::config::Interval> {
    use proptest::prelude::*;
    prop_oneof![1u32..=1440, Just(1u32), Just(5u32), Just(1440u32)]
        .prop_map(interval)
        .boxed()
}

fn background_strategy() -> proptest::strategy::BoxedStrategy<yaw_core::config::Background> {
    use proptest::prelude::*;
    use proptest::sample::select;
    use yaw_core::config::{
        Background, ColorSlideshow, Mode, Picture, PictureSlideshow, SingleColor, Source,
    };
    let picture = (path_strategy(), fit_strategy(), color_strategy()).prop_map(|(path, fit, fill)| Picture {
        path,
        fit,
        fill,
    });
    let picture_slideshow = (
        path_strategy(),
        any::<bool>(),
        interval_strategy(),
        any::<bool>(),
        fit_strategy(),
        color_strategy(),
    )
        .prop_map(
            |(folder, include_subfolders, interval_minutes, shuffle, fit, fill)| PictureSlideshow {
                folder,
                include_subfolders,
                interval_minutes,
                shuffle,
                fit,
                fill,
            },
        );
    let color = color_strategy().prop_map(|value| SingleColor { value });
    let color_slideshow = (colors_strategy(0), interval_strategy(), any::<bool>()).prop_map(
        |(colors, interval_minutes, shuffle)| ColorSlideshow {
            colors,
            interval_minutes,
            shuffle,
        },
    );
    (
        select(vec![Source::None, Source::Picture, Source::Color]),
        select(vec![Mode::Single, Mode::Slideshow]),
        picture,
        picture_slideshow,
        color,
        color_slideshow,
    )
        .prop_map(
            |(source, mode, picture, picture_slideshow, color, color_slideshow)| Background {
                source,
                mode,
                picture,
                picture_slideshow,
                color,
                color_slideshow,
            },
        )
        .boxed()
}

/// Valid configurations. Light starts before Dark, so the two start times always differ.
fn config_strategy() -> proptest::strategy::BoxedStrategy<yaw_core::config::Config> {
    use proptest::prelude::*;
    use yaw_core::config::{Config, Schedule, ThemeSettings};
    let schedule = (0u16..1439)
        .prop_flat_map(|light| (Just(light), light + 1..1440))
        .prop_map(|(light, dark)| Schedule {
            light_start: time_at(light),
            dark_start: time_at(dark),
        });
    (
        any::<bool>(),
        schedule,
        background_strategy(),
        background_strategy(),
        colors_strategy(0),
    )
        .prop_map(
            |(start_with_windows, schedule, light, dark, recent_colors)| Config {
                start_with_windows,
                schedule,
                light: ThemeSettings { background: light },
                dark: ThemeSettings { background: dark },
                recent_colors,
            },
        )
        .boxed()
}

// ---------------------------------------------------------------------------------------------
// Invalid values
// ---------------------------------------------------------------------------------------------

/// The kind of a setting, which decides what is invalid for it.
#[derive(Clone, Copy, Debug)]
enum Kind {
    Bool,
    Time,
    Enum(&'static [&'static str]),
    Color,
    Interval,
    Path,
    Container,
    List,
}

const SOURCES: &[&str] = &["none", "picture", "color"];
const MODES: &[&str] = &["single", "slideshow"];
const FITS: &[&str] = &["fill", "fit", "stretch", "tile", "center", "span"];

/// Generated parts of invalid values.
#[derive(Clone, Debug)]
struct Bad {
    /// One selector per catalog entry: which invalid class that entry gets.
    selectors: Vec<proptest::sample::Index>,
    /// Out-of-range interval minutes.
    big_minutes: u64,
    negative: i64,
    bad_hour: u8,
    bad_minute: u8,
    fraction: f64,
}

fn bad_strategy() -> proptest::strategy::BoxedStrategy<Bad> {
    use proptest::prelude::*;
    (
        proptest::collection::vec(any::<proptest::sample::Index>(), 64),
        1441u64..=u64::from(u32::MAX),
        -1_000_000i64..=-1,
        24u8..=99,
        60u8..=99,
        0.01f64..1440.0,
    )
        .prop_map(
            |(selectors, big_minutes, negative, bad_hour, bad_minute, fraction)| Bad {
                selectors,
                big_minutes,
                negative,
                bad_hour,
                bad_minute,
                fraction,
            },
        )
        .boxed()
}

/// The invalid values a setting of `kind` can get.
fn invalid_values(kind: Kind, bad: &Bad) -> Vec<serde_json::Value> {
    use serde_json::json;
    let wrong_types = [json!(null), json!(true), json!([]), json!({})];
    let colors = [
        json!("#FFF"),
        json!("FFFFFF"),
        json!("#GGGGGG"),
        json!(""),
        json!("#1234567"),
        json!(" #123456"),
        json!("red"),
        json!(16_777_215),
    ];
    let mut values = match kind {
        Kind::Bool => vec![json!(0), json!(1), json!("true"), json!("false"), json!("yes")],
        Kind::Time => vec![
            json!(format!("{:02}:00", bad.bad_hour)),
            json!(format!("12:{:02}", bad.bad_minute)),
            json!(format!("{:02}:{:02}", bad.bad_hour, bad.bad_minute)),
            json!("7:00"),
            json!("07:00:00"),
            json!(""),
            json!(" 07:00"),
            json!("0700"),
            json!(700),
        ],
        Kind::Enum(names) => {
            let mut values: Vec<_> = names
                .iter()
                .flat_map(|&name| {
                    let mut capitalized = name.to_owned();
                    if let Some(first) = capitalized.get_mut(0..1) {
                        first.make_ascii_uppercase();
                    }
                    [json!(capitalized), json!(name.to_ascii_uppercase())]
                })
                .collect();
            values.extend([json!("bogus"), json!(""), json!(0)]);
            values
        }
        Kind::Color => colors.to_vec(),
        Kind::Interval => vec![
            json!(0),
            json!(bad.big_minutes),
            json!(u64::MAX),
            json!(bad.negative),
            json!(bad.fraction + 0.5),
            json!(2.0),
            json!("5"),
        ],
        Kind::Path => vec![json!(""), json!(0), json!(1.5), json!(false), json!(["Pictures"])],
        Kind::Container => vec![json!("x"), json!(0), json!(1.5), json!(["a"])],
        Kind::List => vec![json!("#FFFFFF"), json!(0), json!({ "0": "#FFFFFF" })],
    };
    match kind {
        // null is valid for a path, an object for a container and an array for a list.
        Kind::Path => values.extend([json!(true), json!([]), json!({})]),
        Kind::Container => values.extend([json!(null), json!(true), json!([])]),
        Kind::List => values.extend([json!(null), json!(true), json!({})]),
        // Booleans are valid for a boolean.
        Kind::Bool => values.extend([json!(null), json!([]), json!({})]),
        _ => values.extend(wrong_types),
    }
    values
}

/// Picks one invalid value for catalog entry `entry`, using its generated selector.
fn pick_invalid(kind: Kind, bad: &Bad, entry: usize) -> serde_json::Value {
    let values = invalid_values(kind, bad);
    let selector = &bad.selectors[entry % bad.selectors.len()];
    values[selector.index(values.len())].clone()
}

type Reset = Box<dyn Fn(&mut yaw_core::config::Config)>;

/// Every single setting and container, with its kind and its explicit default.
fn catalog() -> Vec<(String, Kind, Reset)> {
    use yaw_core::appearance::{Fit, Theme};
    use yaw_core::config::{Config, Mode, Schedule, Source, ThemeSettings};

    let mut entries: Vec<(String, Kind, Reset)> = vec![
        (
            "/startWithWindows".into(),
            Kind::Bool,
            Box::new(|c: &mut Config| c.start_with_windows = true),
        ),
        (
            "/schedule/lightStart".into(),
            Kind::Time,
            Box::new(|c: &mut Config| c.schedule.light_start = time(7, 0)),
        ),
        (
            "/schedule/darkStart".into(),
            Kind::Time,
            Box::new(|c: &mut Config| c.schedule.dark_start = time(19, 0)),
        ),
        (
            "/schedule".into(),
            Kind::Container,
            Box::new(|c: &mut Config| {
                c.schedule = Schedule {
                    light_start: time(7, 0),
                    dark_start: time(19, 0),
                };
            }),
        ),
        (
            "/light".into(),
            Kind::Container,
            Box::new(|c: &mut Config| {
                c.light = ThemeSettings {
                    background: literal_background(Theme::Light),
                }
            }),
        ),
        (
            "/dark".into(),
            Kind::Container,
            Box::new(|c: &mut Config| {
                c.dark = ThemeSettings {
                    background: literal_background(Theme::Dark),
                }
            }),
        ),
        (
            "/recentColors".into(),
            Kind::List,
            Box::new(|c: &mut Config| c.recent_colors = vec![]),
        ),
    ];

    for theme in THEMES {
        let p = prefix(theme);
        let mut add =
            |suffix: &str, kind: Kind, reset: Reset| entries.push((format!("{p}{suffix}"), kind, reset));
        let on = move |f: fn(&mut yaw_core::config::Background, Theme)| -> Reset {
            Box::new(move |c: &mut Config| f(background(c, theme), theme))
        };

        add("/source", Kind::Enum(SOURCES), on(|b, _| b.source = Source::None));
        add("/mode", Kind::Enum(MODES), on(|b, _| b.mode = Mode::Single));
        add("/picture/path", Kind::Path, on(|b, _| b.picture.path = None));
        add(
            "/picture/fit",
            Kind::Enum(FITS),
            on(|b, _| b.picture.fit = Fit::Fill),
        );
        add("/picture/fill", Kind::Color, on(|b, t| b.picture.fill = bw(t)));
        add(
            "/pictureSlideshow/folder",
            Kind::Path,
            on(|b, _| b.picture_slideshow.folder = None),
        );
        add(
            "/pictureSlideshow/includeSubfolders",
            Kind::Bool,
            on(|b, _| b.picture_slideshow.include_subfolders = false),
        );
        add(
            "/pictureSlideshow/intervalMinutes",
            Kind::Interval,
            on(|b, _| b.picture_slideshow.interval_minutes = interval(5)),
        );
        add(
            "/pictureSlideshow/shuffle",
            Kind::Bool,
            on(|b, _| b.picture_slideshow.shuffle = false),
        );
        add(
            "/pictureSlideshow/fit",
            Kind::Enum(FITS),
            on(|b, _| b.picture_slideshow.fit = Fit::Fill),
        );
        add(
            "/pictureSlideshow/fill",
            Kind::Color,
            on(|b, t| b.picture_slideshow.fill = bw(t)),
        );
        add("/color/value", Kind::Color, on(|b, t| b.color.value = bw(t)));
        add(
            "/colorSlideshow/intervalMinutes",
            Kind::Interval,
            on(|b, _| b.color_slideshow.interval_minutes = interval(5)),
        );
        add(
            "/colorSlideshow/shuffle",
            Kind::Bool,
            on(|b, _| b.color_slideshow.shuffle = false),
        );
        add(
            "/colorSlideshow/colors",
            Kind::List,
            on(|b, _| b.color_slideshow.colors = vec![]),
        );

        add("", Kind::Container, on(|b, t| *b = literal_background(t)));
        add(
            "/picture",
            Kind::Container,
            on(|b, t| b.picture = literal_background(t).picture),
        );
        add(
            "/pictureSlideshow",
            Kind::Container,
            on(|b, t| b.picture_slideshow = literal_background(t).picture_slideshow),
        );
        add(
            "/color",
            Kind::Container,
            on(|b, t| b.color = literal_background(t).color),
        );
        add(
            "/colorSlideshow",
            Kind::Container,
            on(|b, t| b.color_slideshow = literal_background(t).color_slideshow),
        );
    }
    entries
}

// ---------------------------------------------------------------------------------------------
// Properties
// ---------------------------------------------------------------------------------------------

#[test]
fn valid_configurations_round_trip() {
    use proptest::prelude::*;
    use yaw_core::config::{Config, LoadOutcome};

    let result = runner().run(&config_strategy(), |config| {
        let json = config.to_json().unwrap();
        let loaded = Config::load(Some(json.as_bytes()));
        prop_assert_eq!(&loaded.outcome, &LoadOutcome::Loaded);
        prop_assert!(loaded.problems.is_empty(), "problems: {:?}", loaded.problems);
        prop_assert_eq!(&loaded.config, &config);
        prop_assert_eq!(loaded.config.to_json().unwrap(), json);
        Ok(())
    });
    if let Err(error) = result {
        panic!("{error}");
    }
}

#[test]
fn every_invalid_setting_falls_back_alone() {
    use proptest::prelude::*;
    use yaw_core::config::{Config, ConfigProblem, ConfigProblemKind, LoadOutcome};

    // A schedule leaf that falls back must keep Light first: the equal-times and Dark-first repairs
    // have their own example tests.
    let configs = config_strategy().prop_filter("a fallback start time would not keep Light first", |c| {
        (c.schedule.dark_start.hour(), c.schedule.dark_start.minute()) > (7, 0)
            && (c.schedule.light_start.hour(), c.schedule.light_start.minute()) < (19, 0)
    });
    let lists = (colors_strategy(1), colors_strategy(1), colors_strategy(1));
    let indices = (
        any::<proptest::sample::Index>(),
        any::<proptest::sample::Index>(),
        any::<proptest::sample::Index>(),
    );
    let strategy = (configs, lists, indices, bad_strategy());

    let result = runner().run(&strategy, |(config, lists, indices, bad)| {
        let check =
            |input: &serde_json::Value, expected: &Config, pointer: &str| -> Result<(), TestCaseError> {
                let bytes = serde_json::to_vec(input).unwrap();
                let loaded = Config::load(Some(&bytes));
                prop_assert_eq!(&loaded.outcome, &LoadOutcome::Loaded, "{}", pointer);
                prop_assert_eq!(&loaded.config, expected, "{}", pointer);
                let problem = ConfigProblem {
                    pointer: pointer.to_owned(),
                    kind: ConfigProblemKind::Invalid,
                };
                prop_assert_eq!(&loaded.problems, &vec![problem], "{}", pointer);
                Ok(())
            };

        // Each setting and container on its own.
        let entries = catalog();
        for (entry, (pointer, kind, reset)) in entries.iter().enumerate() {
            let mut input = to_value(&config);
            set(&mut input, pointer, pick_invalid(*kind, &bad, entry));
            let mut expected = config.clone();
            reset(&mut expected);
            check(&input, &expected, pointer)?;
        }

        // One item in each list, on a baseline whose lists are not empty: only that item goes.
        let mut baseline = config.clone();
        baseline.recent_colors = lists.0;
        baseline.light.background.color_slideshow.colors = lists.1;
        baseline.dark.background.color_slideshow.colors = lists.2;
        let list_pointers = [
            "/recentColors",
            "/light/background/colorSlideshow/colors",
            "/dark/background/colorSlideshow/colors",
        ];
        let selected = [indices.0, indices.1, indices.2];
        for (which, (list, index)) in list_pointers.iter().zip(selected).enumerate() {
            let mut expected = baseline.clone();
            let items = match which {
                0 => &mut expected.recent_colors,
                1 => &mut expected.light.background.color_slideshow.colors,
                _ => &mut expected.dark.background.color_slideshow.colors,
            };
            let at = index.index(items.len());
            items.remove(at);
            let pointer = format!("{list}/{at}");
            let mut input = to_value(&baseline);
            set(
                &mut input,
                &pointer,
                pick_invalid(Kind::Color, &bad, entries.len() + which),
            );
            check(&input, &expected, &pointer)?;
        }
        Ok(())
    });
    if let Err(error) = result {
        panic!("{error}");
    }
}
