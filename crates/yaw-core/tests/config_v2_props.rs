#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! Properties of configuration version 2 (DESIGN.md §6.7, §7): every valid version 2 configuration
//! survives a round trip through its file, every version 1 file loads with only the version 2
//! defaults added, and every invalid spread or display value falls back alone.
//!
//! Generated configurations are built directly from typed values, independently of the loader.
//! The version 2 types are named only inside functions. Failure persistence is off, so nothing is
//! written next to the sources; a failure message carries the minimal failing input. All data is
//! synthetic.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use yaw_core::appearance::{Color, Fit, Theme};
use yaw_core::config::{Background, Config};
use yaw_core::state::DisplayKey;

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

/// The default spread, written out here: different pictures, the same color (§6.7).
fn default_spread() -> yaw_core::config::SlideshowSpread {
    use yaw_core::config::{SlideshowSpread, Spread};
    SlideshowSpread {
        picture_slideshow: Spread::Different,
        color_slideshow: Spread::Same,
    }
}

/// A display key as one JSON pointer segment (RFC 6901).
fn escaped(key: &DisplayKey) -> String {
    key.0.replace('~', "~0").replace('/', "~1")
}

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

fn color_strategy() -> proptest::strategy::BoxedStrategy<Color> {
    use proptest::prelude::*;
    (any::<u8>(), any::<u8>(), any::<u8>())
        .prop_map(|(r, g, b)| Color::rgb(r, g, b))
        .boxed()
}

/// Color lists of `min..=6` items: arbitrary colors, or a few distinct ones so duplicates are common.
fn colors_strategy(min: usize) -> proptest::strategy::BoxedStrategy<Vec<Color>> {
    use proptest::collection::vec;
    use proptest::prelude::*;
    use proptest::sample::select;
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
        "C:\\Users\\<you>\\Pictures\\HDR",
        "Bilder/Fotos \u{2013} Tag",
        "\u{65E5}\u{672C}/\u{5199}\u{771F}.png",
        " ",
        "a",
    ])
    .prop_map(PathBuf::from);
    let generated = "\\PC{1,16}".prop_map(PathBuf::from);
    proptest::option::of(prop_oneof![fixed, generated]).boxed()
}

fn fit_strategy() -> proptest::strategy::BoxedStrategy<Fit> {
    use proptest::prelude::*;
    use proptest::sample::select;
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

/// Backgrounds with `colors_min..=6` slideshow colors.
fn background_strategy(colors_min: usize) -> proptest::strategy::BoxedStrategy<Background> {
    use proptest::prelude::*;
    use proptest::sample::select;
    use yaw_core::config::{ColorSlideshow, Mode, Picture, PictureSlideshow, SingleColor, Source};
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
    let color_slideshow = (colors_strategy(colors_min), interval_strategy(), any::<bool>()).prop_map(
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

fn spread_strategy() -> proptest::strategy::BoxedStrategy<yaw_core::config::SlideshowSpread> {
    use proptest::prelude::*;
    use proptest::sample::select;
    use yaw_core::config::{SlideshowSpread, Spread};
    let value = || select(vec![Spread::Same, Spread::Different]);
    (value(), value())
        .prop_map(|(picture_slideshow, color_slideshow)| SlideshowSpread {
            picture_slideshow,
            color_slideshow,
        })
        .boxed()
}

/// Nonempty display keys: a hash like the real ones, short names, `/` and `~`, Unicode, generated.
fn key_strategy() -> proptest::strategy::BoxedStrategy<DisplayKey> {
    use proptest::prelude::*;
    use proptest::sample::select;
    let fixed = select(vec![
        "a",
        "a~/b",
        "~",
        "/",
        "~1",
        "2a1dd6d28adb6963",
        "\u{65E5}\u{672C}",
    ])
    .prop_map(str::to_string);
    prop_oneof![fixed, "\\PC{1,12}"].prop_map(DisplayKey).boxed()
}

/// Nonempty names, kept as written.
fn name_strategy() -> proptest::strategy::BoxedStrategy<String> {
    use proptest::prelude::*;
    use proptest::sample::select;
    let fixed = select(vec!["Synthetic 27\u{2033}", "OLED", " ", "  padded  "]).prop_map(str::to_string);
    prop_oneof![fixed, "\\PC{1,16}"].boxed()
}

fn own_theme_strategy(
    colors_min: usize,
) -> proptest::strategy::BoxedStrategy<yaw_core::config::DisplayTheme> {
    use proptest::prelude::*;
    use yaw_core::config::DisplayTheme;
    background_strategy(colors_min)
        .prop_map(|background| DisplayTheme { background })
        .boxed()
}

fn display_strategy() -> proptest::strategy::BoxedStrategy<yaw_core::config::DisplaySettings> {
    use proptest::option::of;
    use proptest::prelude::*;
    use yaw_core::config::DisplaySettings;
    let themes = prop_oneof![
        Just((None, None)),
        (own_theme_strategy(0), own_theme_strategy(0)).prop_map(|(light, dark)| (Some(light), Some(dark))),
        (of(own_theme_strategy(0)), of(own_theme_strategy(0))),
    ];
    (of(name_strategy()), themes)
        .prop_map(|(name, (light, dark))| DisplaySettings { name, light, dark })
        .boxed()
}

fn displays_strategy()
-> proptest::strategy::BoxedStrategy<BTreeMap<DisplayKey, yaw_core::config::DisplaySettings>> {
    use proptest::collection::btree_map;
    use proptest::prelude::*;
    prop_oneof![
        Just(BTreeMap::new()),
        btree_map(key_strategy(), display_strategy(), 0..=4),
    ]
    .boxed()
}

/// The settings that version 1 files have too. Light starts before Dark.
#[derive(Clone, Debug)]
struct OldFields {
    start_with_windows: bool,
    schedule: yaw_core::config::Schedule,
    light: Background,
    dark: Background,
    recent_colors: Vec<Color>,
}

fn old_fields_strategy() -> proptest::strategy::BoxedStrategy<OldFields> {
    use proptest::prelude::*;
    use yaw_core::config::Schedule;
    let schedule = (0u16..1439)
        .prop_flat_map(|light| (Just(light), light + 1..1440))
        .prop_map(|(light, dark)| Schedule {
            light_start: time_at(light),
            dark_start: time_at(dark),
        });
    (
        any::<bool>(),
        schedule,
        background_strategy(0),
        background_strategy(0),
        colors_strategy(0),
    )
        .prop_map(
            |(start_with_windows, schedule, light, dark, recent_colors)| OldFields {
                start_with_windows,
                schedule,
                light,
                dark,
                recent_colors,
            },
        )
        .boxed()
}

/// A configuration from its parts, every field named.
fn assemble(
    old: OldFields,
    light_spread: yaw_core::config::SlideshowSpread,
    dark_spread: yaw_core::config::SlideshowSpread,
    displays: BTreeMap<DisplayKey, yaw_core::config::DisplaySettings>,
) -> Config {
    use yaw_core::config::ThemeSettings;
    Config {
        start_with_windows: old.start_with_windows,
        schedule: old.schedule,
        light: ThemeSettings {
            background: old.light,
            spread: light_spread,
        },
        dark: ThemeSettings {
            background: old.dark,
            spread: dark_spread,
        },
        displays,
        recent_colors: old.recent_colors,
    }
}

/// Valid version 2 configurations, with the old fields they were made from.
fn v2_strategy() -> proptest::strategy::BoxedStrategy<(OldFields, Config)> {
    use proptest::prelude::*;
    (
        old_fields_strategy(),
        spread_strategy(),
        spread_strategy(),
        displays_strategy(),
    )
        .prop_map(|(old, light_spread, dark_spread, displays)| {
            let config = assemble(old.clone(), light_spread, dark_spread, displays);
            (old, config)
        })
        .boxed()
}

// ---------------------------------------------------------------------------------------------
// Properties
// ---------------------------------------------------------------------------------------------

#[test]
fn v2_configurations_round_trip() {
    use proptest::prelude::*;
    use yaw_core::config::LoadOutcome;

    let result = runner().run(&v2_strategy(), |(_, config)| {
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
fn v1_configurations_migrate_with_only_v2_defaults() {
    use proptest::prelude::*;
    use yaw_core::config::LoadOutcome;

    let result = runner().run(&v2_strategy(), |(old, config)| {
        // The same settings written by version 1: no spreads, no displays.
        let mut input = to_value(&config);
        let root = input.as_object_mut().unwrap();
        root.remove("displays");
        root.insert("version".to_owned(), json!(1));
        for theme in ["light", "dark"] {
            input[theme].as_object_mut().unwrap().remove("spread");
        }

        let expected = assemble(old, default_spread(), default_spread(), BTreeMap::new());
        let loaded = Config::load(Some(&serde_json::to_vec(&input).unwrap()));
        prop_assert_eq!(&loaded.outcome, &LoadOutcome::Loaded);
        prop_assert!(loaded.problems.is_empty(), "problems: {:?}", loaded.problems);
        prop_assert_eq!(&loaded.config, &expected);

        let written = loaded.config.to_json().unwrap();
        let value: Value = serde_json::from_str(&written).unwrap();
        prop_assert_eq!(&value["version"], &json!(2));
        let reloaded = Config::load(Some(written.as_bytes()));
        prop_assert_eq!(&reloaded.outcome, &LoadOutcome::Loaded);
        prop_assert!(reloaded.problems.is_empty(), "problems: {:?}", reloaded.problems);
        prop_assert_eq!(&reloaded.config, &expected);
        Ok(())
    });
    if let Err(error) = result {
        panic!("{error}");
    }
}

type Reset = Box<dyn Fn(&mut Config)>;

fn spread_of(config: &mut Config, theme: Theme) -> &mut yaw_core::config::SlideshowSpread {
    match theme {
        Theme::Light => &mut config.light.spread,
        Theme::Dark => &mut config.dark.spread,
    }
}

/// The display's own settings of `theme`; the display must exist.
fn own_of<'a>(
    config: &'a mut Config,
    key: &DisplayKey,
    theme: Theme,
) -> &'a mut Option<yaw_core::config::DisplayTheme> {
    let settings = config.displays.get_mut(key).unwrap();
    match theme {
        Theme::Light => &mut settings.light,
        Theme::Dark => &mut settings.dark,
    }
}

/// Every version 2 value of the baseline's guaranteed display `key`, the shared spreads and the
/// display list, with invalid values for each and the expected fallback.
fn catalog(key: &DisplayKey) -> Vec<(String, Vec<Value>, Reset)> {
    use yaw_core::config::{Mode, Source, Spread};

    let not_object = || {
        vec![
            json!(null),
            json!(true),
            json!(0),
            json!("x"),
            json!([]),
            json!([{}]),
        ]
    };
    let not_theme = || {
        vec![
            json!(true),
            json!(0),
            json!(1.5),
            json!("x"),
            json!([]),
            json!([{}]),
        ]
    };
    let bad_spread = || {
        vec![
            json!(null),
            json!(true),
            json!(0),
            json!({}),
            json!([]),
            json!(""),
            json!("Same"),
            json!("DIFFERENT"),
            json!("bogus"),
        ]
    };
    let bad_name = || {
        vec![
            json!(""),
            json!(true),
            json!(0),
            json!({}),
            json!([]),
            json!(["a"]),
        ]
    };

    let mut entries: Vec<(String, Vec<Value>, Reset)> = vec![(
        "/displays".to_owned(),
        not_object(),
        Box::new(|c: &mut Config| c.displays = BTreeMap::new()),
    )];
    let display = format!("/displays/{}", escaped(key));
    let name_key = key.clone();
    entries.push((
        format!("{display}/name"),
        bad_name(),
        Box::new(move |c: &mut Config| c.displays.get_mut(&name_key).unwrap().name = None),
    ));

    for theme in [Theme::Light, Theme::Dark] {
        let name = theme_name(theme);
        entries.push((
            format!("/{name}/spread"),
            not_object(),
            Box::new(move |c: &mut Config| *spread_of(c, theme) = default_spread()),
        ));
        entries.push((
            format!("/{name}/spread/pictureSlideshow"),
            bad_spread(),
            Box::new(move |c: &mut Config| spread_of(c, theme).picture_slideshow = Spread::Different),
        ));
        entries.push((
            format!("/{name}/spread/colorSlideshow"),
            bad_spread(),
            Box::new(move |c: &mut Config| spread_of(c, theme).color_slideshow = Spread::Same),
        ));

        let theme_pointer = format!("{display}/{name}");
        let own_key = key.clone();
        entries.push((
            theme_pointer.clone(),
            not_theme(),
            Box::new(move |c: &mut Config| *own_of(c, &own_key, theme) = None),
        ));

        let background = format!("{theme_pointer}/background");
        type Leaf = fn(&mut Background, Theme);
        let leaves: [(&str, Vec<Value>, Leaf); 11] = [
            ("", not_object(), |b, t| *b = literal_background(t)),
            (
                "/source",
                vec![json!("video"), json!("Color"), json!(1)],
                |b, _| {
                    b.source = Source::None;
                },
            ),
            ("/mode", vec![json!("slide"), json!(null)], |b, _| {
                b.mode = Mode::Single
            }),
            ("/picture", not_object(), |b, t| {
                b.picture = literal_background(t).picture
            }),
            ("/picture/path", vec![json!(""), json!(0), json!([])], |b, _| {
                b.picture.path = None;
            }),
            ("/picture/fill", vec![json!("#FFF"), json!(16_777_215)], |b, t| {
                b.picture.fill = bw(t);
            }),
            (
                "/pictureSlideshow/intervalMinutes",
                vec![json!(0), json!(1441), json!(-1), json!(2.5), json!("5")],
                |b, _| b.picture_slideshow.interval_minutes = interval(5),
            ),
            (
                "/pictureSlideshow/shuffle",
                vec![json!(0), json!("true")],
                |b, _| {
                    b.picture_slideshow.shuffle = false;
                },
            ),
            (
                "/color/value",
                vec![json!("red"), json!(null), json!("#1234567")],
                |b, t| {
                    b.color.value = bw(t);
                },
            ),
            ("/colorSlideshow", not_object(), |b, t| {
                b.color_slideshow = literal_background(t).color_slideshow;
            }),
            (
                "/colorSlideshow/colors",
                vec![json!("x"), json!({}), json!(null)],
                |b, _| {
                    b.color_slideshow.colors = vec![];
                },
            ),
        ];
        for (suffix, bad, leaf) in leaves {
            let own_key = key.clone();
            entries.push((
                format!("{background}{suffix}"),
                bad,
                Box::new(move |c: &mut Config| {
                    let own = own_of(c, &own_key, theme).as_mut().unwrap();
                    leaf(&mut own.background, theme);
                }),
            ));
        }
    }
    entries
}

#[test]
fn invalid_v2_settings_fall_back_alone() {
    use proptest::prelude::*;
    use yaw_core::config::{
        ConfigProblem, ConfigProblemKind, DisplaySettings, LoadOutcome, SlideshowSpread, Spread,
    };

    // A baseline with nondefault spreads and a display with a name and both own themes, whose Light
    // color slideshow has at least one color.
    let guaranteed = (
        key_strategy(),
        name_strategy(),
        own_theme_strategy(1),
        own_theme_strategy(0),
    );
    let selectors = proptest::collection::vec(any::<proptest::sample::Index>(), 64);
    let strategy = (
        v2_strategy(),
        guaranteed,
        selectors,
        any::<proptest::sample::Index>(),
    );

    let result = runner().run(
        &strategy,
        |((_, base), (key, name, light, dark), selectors, item)| {
            let mut baseline = base;
            let other = SlideshowSpread {
                picture_slideshow: Spread::Same,
                color_slideshow: Spread::Different,
            };
            baseline.light.spread = other.clone();
            baseline.dark.spread = other;
            baseline.displays.insert(
                key.clone(),
                DisplaySettings {
                    name: Some(name),
                    light: Some(light),
                    dark: Some(dark),
                },
            );

            let check = |input: &Value, expected: &Config, pointer: &str| -> Result<(), TestCaseError> {
                let loaded = Config::load(Some(&serde_json::to_vec(input).unwrap()));
                prop_assert_eq!(&loaded.outcome, &LoadOutcome::Loaded, "{}", pointer);
                prop_assert_eq!(&loaded.config, expected, "{}", pointer);
                let problem = ConfigProblem {
                    pointer: pointer.to_owned(),
                    kind: ConfigProblemKind::Invalid,
                };
                prop_assert_eq!(&loaded.problems, &vec![problem], "{}", pointer);
                Ok(())
            };

            // Each value and container on its own.
            for (entry, (pointer, bad, reset)) in catalog(&key).into_iter().enumerate() {
                let value = bad[selectors[entry % selectors.len()].index(bad.len())].clone();
                let mut input = to_value(&baseline);
                prop_assert!(input.pointer(&pointer).is_some(), "{} exists", pointer);
                set(&mut input, &pointer, value);
                let mut expected = baseline.clone();
                reset(&mut expected);
                check(&input, &expected, &pointer)?;
            }

            // One invalid color inside the display's own Light colors: only that item goes.
            let mut expected = baseline.clone();
            let colors = &mut expected
                .displays
                .get_mut(&key)
                .unwrap()
                .light
                .as_mut()
                .unwrap()
                .background
                .color_slideshow
                .colors;
            let at = item.index(colors.len());
            colors.remove(at);
            let pointer = format!(
                "/displays/{}/light/background/colorSlideshow/colors/{at}",
                escaped(&key)
            );
            let mut input = to_value(&baseline);
            set(&mut input, &pointer, json!("#nothex"));
            check(&input, &expected, &pointer)?;
            Ok(())
        },
    );
    if let Err(error) = result {
        panic!("{error}");
    }
}
