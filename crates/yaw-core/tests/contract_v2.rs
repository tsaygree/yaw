#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! The window's commands and configuration version 2 (DESIGN.md §4.3, §6.4, §6.7): settings
//! commands and chosen paths change only their own fields, so each theme's spread and every
//! display's own settings pass through; Reset all (F10) resets both spreads and removes every
//! display's own settings, and keeps start with Windows and the recent colors.
//!
//! The version 2 settings and the contract are imported inside the functions. All data is
//! synthetic: placeholder paths that are never touched, made-up display keys and names.

mod engine_support;

use std::path::PathBuf;

use engine_support::*;
use yaw_core::appearance::{Color, Fit, Theme};
use yaw_core::config::{Background, Config, Interval, Mode, Source, TimeOfDay};
use yaw_core::engine::Message;

fn time(text: &str) -> TimeOfDay {
    text.parse().unwrap()
}

fn minutes(value: u32) -> Interval {
    Interval::new(value).unwrap()
}

const LIGHT_PICTURE: &str = "C:/Synthetic/Light/sun.jpg";
const LIGHT_FOLDER: &str = "C:/Synthetic/Light";
const DARK_PICTURE: &str = "C:/Synthetic/Dark/moon.png";
const DARK_FOLDER: &str = "C:/Synthetic/Dark";
const OWN_PICTURE: &str = "C:/Synthetic/Own/display.jpg";
const OWN_FOLDER: &str = "C:/Synthetic/Own";

fn theme_background(config: &mut Config, theme: Theme) -> &mut Background {
    match theme {
        Theme::Light => &mut config.light.background,
        Theme::Dark => &mut config.dark.background,
    }
}

/// A display's own background: a picture slideshow with both paths remembered.
fn own_slides() -> Background {
    let mut background = Background::defaults(Theme::Dark);
    background.source = Source::Picture;
    background.mode = Mode::Slideshow;
    background.picture.path = Some(PathBuf::from(OWN_PICTURE));
    background.picture_slideshow.folder = Some(PathBuf::from(OWN_FOLDER));
    background.picture_slideshow.interval_minutes = minutes(3);
    background
}

/// A configuration whose every setting differs from its default: both spreads the opposite of the
/// defaults, inactive remembered paths in both themes, and displays with own and shared themes.
fn v2_config() -> Config {
    use std::collections::BTreeMap;
    use yaw_core::config::{DisplaySettings, DisplayTheme, Schedule, SlideshowSpread, Spread};

    let mut config = Config {
        start_with_windows: false,
        schedule: Schedule {
            light_start: time("06:30"),
            dark_start: time("18:45"),
        },
        recent_colors: vec![C_NEW, C_OTHER],
        ..Config::default()
    };
    config.light.background = color_bg(C_LIGHT);
    config.light.background.picture.path = Some(PathBuf::from(LIGHT_PICTURE));
    config.light.background.picture_slideshow.folder = Some(PathBuf::from(LIGHT_FOLDER));
    config.dark.background = color_slides_bg(&[C_DARK, C_NEW]);
    config.dark.background.picture.path = Some(PathBuf::from(DARK_PICTURE));
    config.dark.background.picture_slideshow.folder = Some(PathBuf::from(DARK_FOLDER));
    for theme in [&mut config.light, &mut config.dark] {
        theme.spread = SlideshowSpread {
            picture_slideshow: Spread::Same,
            color_slideshow: Spread::Different,
        };
    }
    config.displays = BTreeMap::from([
        (
            key("a"),
            DisplaySettings {
                name: Some("Synthetic A".to_string()),
                light: Some(DisplayTheme {
                    background: color_bg(C_OTHER),
                }),
                dark: None,
            },
        ),
        (
            key("b"),
            DisplaySettings {
                name: None,
                light: None,
                dark: Some(DisplayTheme {
                    background: own_slides(),
                }),
            },
        ),
        (
            key("c"),
            DisplaySettings {
                name: Some("Synthetic C".to_string()),
                light: Some(DisplayTheme {
                    background: own_slides(),
                }),
                dark: Some(DisplayTheme {
                    background: Background::defaults(Theme::Dark),
                }),
            },
        ),
    ]);
    config
}

/// The new settings a request or a chosen path gives the engine.
fn settings_of(request: yaw_core::contract::Request, context: &str) -> Config {
    use yaw_core::contract::Request;
    match request {
        Request::Engine(Message::Settings(config)) => config,
        other => panic!("{context}: expected new settings, got {other:?}"),
    }
}

/// `result` is `expected`, and both keep the spreads and display settings of `original`.
fn assert_passed_through(result: &Config, expected: &Config, original: &Config, context: &str) {
    assert_eq!(result.displays, original.displays, "{context}: display settings");
    assert_eq!(
        result.light.spread, original.light.spread,
        "{context}: Light spread"
    );
    assert_eq!(result.dark.spread, original.dark.spread, "{context}: Dark spread");
    assert_eq!(result, expected, "{context}");
}

#[test]
fn settings_commands_and_chosen_preserve_display_settings() {
    use yaw_core::config::{ColorSlideshow, Schedule, SingleColor};
    use yaw_core::contract::{
        BackgroundSettings, Chosen, Command, PictureSettings, PictureSlideshowSettings, Request, Target,
        chosen, request,
    };

    let config = v2_config();
    let original = config.clone();
    assert!(!config.displays.is_empty());

    // The schedule.
    let mut expected = config.clone();
    expected.schedule = Schedule {
        light_start: time("07:15"),
        dark_start: time("20:00"),
    };
    let command = Command::SetSchedule {
        light_start: time("07:15"),
        dark_start: time("20:00"),
    };
    let result = settings_of(request(command, &config), "setSchedule");
    assert_passed_through(&result, &expected, &original, "setSchedule");

    // Start with Windows.
    let mut expected = config.clone();
    expected.start_with_windows = true;
    let result = settings_of(
        request(Command::SetStartWithWindows { on: true }, &config),
        "setStartWithWindows",
    );
    assert_passed_through(&result, &expected, &original, "setStartWithWindows");

    // A recent color.
    let mut expected = config.clone();
    expected.recent_colors = vec![C_LIGHT, C_NEW, C_OTHER];
    let result = settings_of(
        request(Command::AddRecentColor { color: C_LIGHT }, &config),
        "addRecentColor",
    );
    assert_passed_through(&result, &expected, &original, "addRecentColor");

    // Each theme's shared background: the settings change, the remembered paths stay.
    let fill = Color::rgb(0x10, 0x20, 0x30);
    let colors = vec![Color::rgb(0xA0, 0xB0, 0xC0), Color::rgb(0x0A, 0x0B, 0x0C)];
    for theme in [Theme::Light, Theme::Dark] {
        let settings = BackgroundSettings {
            source: Source::Picture,
            mode: Mode::Slideshow,
            picture: PictureSettings {
                fit: Fit::Center,
                fill,
            },
            picture_slideshow: PictureSlideshowSettings {
                include_subfolders: true,
                interval_minutes: minutes(42),
                shuffle: true,
                fit: Fit::Tile,
                fill,
            },
            color: SingleColor { value: fill },
            color_slideshow: ColorSlideshow {
                colors: colors.clone(),
                interval_minutes: minutes(9),
                shuffle: true,
            },
        };
        let mut expected = config.clone();
        let background = theme_background(&mut expected, theme);
        background.source = Source::Picture;
        background.mode = Mode::Slideshow;
        background.picture.fit = Fit::Center;
        background.picture.fill = fill;
        background.picture_slideshow.include_subfolders = true;
        background.picture_slideshow.interval_minutes = minutes(42);
        background.picture_slideshow.shuffle = true;
        background.picture_slideshow.fit = Fit::Tile;
        background.picture_slideshow.fill = fill;
        background.color.value = fill;
        background.color_slideshow = ColorSlideshow {
            colors: colors.clone(),
            interval_minutes: minutes(9),
            shuffle: true,
        };
        assert!(background.picture.path.is_some() && background.picture_slideshow.folder.is_some());
        let command = Command::SetBackground {
            target: Target::Shared,
            theme,
            settings,
        };
        let context = format!("setBackground {theme:?}");
        let result = settings_of(request(command, &config), &context);
        assert_passed_through(&result, &expected, &original, &context);
    }

    // Chosen paths, for each theme.
    let picture = PathBuf::from("C:/Synthetic/Chosen/new.jpg");
    let folder = PathBuf::from("C:/Synthetic/Chosen");
    for theme in [Theme::Light, Theme::Dark] {
        let mut expected = config.clone();
        theme_background(&mut expected, theme).picture.path = Some(picture.clone());
        let context = format!("chosen picture {theme:?}");
        let result = settings_of(
            Request::Engine(chosen(&config, theme, Chosen::Picture(picture.clone()))),
            &context,
        );
        assert_passed_through(&result, &expected, &original, &context);

        let mut expected = config.clone();
        theme_background(&mut expected, theme).picture_slideshow.folder = Some(folder.clone());
        let context = format!("chosen folder {theme:?}");
        let result = settings_of(
            Request::Engine(chosen(&config, theme, Chosen::Folder(folder.clone()))),
            &context,
        );
        assert_passed_through(&result, &expected, &original, &context);
    }

    // An invalid schedule still asks only for a snapshot.
    let command = Command::SetSchedule {
        light_start: time("20:00"),
        dark_start: time("08:00"),
    };
    assert_eq!(request(command, &config), Request::Snapshot);
    assert_eq!(config, original, "the input is unchanged");
}

#[test]
fn reset_all_resets_spreads_and_removes_own_display_settings() {
    use std::collections::BTreeMap;
    use yaw_core::config::{
        ColorSlideshow, Picture, PictureSlideshow, Schedule, SingleColor, SlideshowSpread, Spread,
        ThemeSettings,
    };
    use yaw_core::contract::{Command, request};

    /// The first-run background of a theme, written out here.
    fn literal_background(fill: Color) -> Background {
        Background {
            source: Source::None,
            mode: Mode::Single,
            picture: Picture {
                path: None,
                fit: Fit::Fill,
                fill,
            },
            picture_slideshow: PictureSlideshow {
                folder: None,
                include_subfolders: false,
                interval_minutes: minutes(5),
                shuffle: false,
                fit: Fit::Fill,
                fill,
            },
            color: SingleColor { value: fill },
            color_slideshow: ColorSlideshow {
                colors: vec![],
                interval_minutes: minutes(5),
                shuffle: false,
            },
        }
    }
    let default_spread = || SlideshowSpread {
        picture_slideshow: Spread::Different,
        color_slideshow: Spread::Same,
    };

    let config = v2_config();
    let original = config.clone();
    let expected = Config {
        start_with_windows: false,
        schedule: Schedule {
            light_start: time("07:00"),
            dark_start: time("19:00"),
        },
        light: ThemeSettings {
            background: literal_background(Color::WHITE),
            spread: default_spread(),
        },
        dark: ThemeSettings {
            background: literal_background(Color::BLACK),
            spread: default_spread(),
        },
        displays: BTreeMap::new(),
        recent_colors: vec![C_NEW, C_OTHER],
    };
    let result = settings_of(request(Command::ResetAll, &config), "resetAll");
    assert!(
        result.displays.is_empty(),
        "every display's own settings are removed"
    );
    assert_eq!(result.light.spread, default_spread(), "Light spread");
    assert_eq!(result.dark.spread, default_spread(), "Dark spread");
    assert_eq!(result, expected);
    assert_eq!(config, original, "the input is unchanged");
}
