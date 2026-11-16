#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! A path chosen in a native dialog (DESIGN.md §4.2, §4.3): `Message::Chosen` changes only that
//! theme's picture or slideshow folder, and it is applied to the configuration read at that
//! message, so a hand edit of config.json made while the dialog was open survives. The result is
//! saved like any other settings change.
//!
//! The new message is named inside each test. All data is synthetic: placeholder paths that are
//! never touched, UTC.

#[macro_use]
mod engine_support;

use std::path::PathBuf;

use engine_support::*;
use yaw_core::appearance::{Color, Fit, Theme};
use yaw_core::config::{Config, Interval, Mode, Source, TimeOfDay};
use yaw_core::contract::Chosen;

const NEW_PICTURE: &str = "C:/Users/you/Pictures/Chosen/new.jpg";
const NEW_FOLDER: &str = "C:/Users/you/Pictures/Chosen";

/// Not the defaults anywhere: Light shows a color but remembers a picture and a folder with their
/// own settings; Dark shows a picture slideshow of Night and remembers a single picture.
fn remembering() -> Config {
    let mut config = config();
    config.start_with_windows = false;
    config.recent_colors = vec![C_NEW, C_OTHER];
    let light = &mut config.light.background;
    light.source = Source::Color;
    light.mode = Mode::Single;
    light.color.value = C_LIGHT;
    light.picture.path = Some(path(P));
    light.picture.fit = Fit::Tile;
    light.picture.fill = Color::rgb(0x0A, 0x0B, 0x0C);
    light.picture_slideshow.folder = Some(path(DAY));
    light.picture_slideshow.include_subfolders = true;
    light.picture_slideshow.interval_minutes = Interval::new(9).unwrap();
    let dark = &mut config.dark.background;
    dark.source = Source::Picture;
    dark.mode = Mode::Slideshow;
    dark.picture.path = Some(path(U2));
    dark.picture_slideshow.folder = Some(path(NIGHT));
    dark.picture_slideshow.shuffle = true;
    dark.picture_slideshow.fit = Fit::Span;
    config
}

/// `config` with only `theme`'s chosen path replaced.
fn patched(config: &Config, theme: Theme, chosen: &Chosen) -> Config {
    let mut expected = config.clone();
    let background = match theme {
        Theme::Light => &mut expected.light.background,
        Theme::Dark => &mut expected.dark.background,
    };
    match chosen {
        Chosen::Picture(path) => background.picture.path = Some(path.clone()),
        Chosen::Folder(path) => background.picture_slideshow.folder = Some(path.clone()),
    }
    expected
}

#[test]
fn chosen_picture_and_folder_patch_only_the_target_path() {
    use yaw_core::engine::Message;

    let config = remembering();
    for theme in [Theme::Light, Theme::Dark] {
        for chosen in [
            Chosen::Picture(PathBuf::from(NEW_PICTURE)),
            Chosen::Folder(PathBuf::from(NEW_FOLDER)),
        ] {
            let what = format!("{theme:?} {chosen:?}");
            let world = World::with(&config);
            let now = at("12:00");
            let mut engine = start!(world, now);
            assert_eq!(engine.config(), &config, "{what}: the start");

            engine.handle(Message::Chosen(theme, chosen.clone()), &now);

            let expected = patched(&config, theme, &chosen);
            assert_ne!(expected, config, "{what}: the path changes");
            assert_eq!(engine.config(), &expected, "{what}: only the target path");
            assert_eq!(
                engine.config().light.background.source,
                config.light.background.source,
                "{what}: Light's source"
            );
            assert_eq!(
                engine.config().dark.background.mode,
                config.dark.background.mode,
                "{what}: Dark's mode"
            );
            assert_eq!(world.config_on_disk(), expected, "{what}: config.json");
        }
    }
}

#[test]
fn chosen_path_preserves_a_hand_edit_loaded_by_that_message() {
    use yaw_core::engine::Message;

    let config = remembering();
    let world = World::with(&config);
    let now = at("12:00");
    let mut engine = start!(world, now);

    // A hand edit while the dialog is open: the schedule and the other theme's settings. The engine
    // handles nothing in between.
    let mut edited = config.clone();
    edited.schedule.light_start = TimeOfDay::new(9, 30).unwrap();
    edited.schedule.dark_start = TimeOfDay::new(18, 45).unwrap();
    edited.dark.background.picture_slideshow.interval_minutes = Interval::new(3).unwrap();
    edited.dark.background.picture_slideshow.fill = Color::rgb(0x40, 0x41, 0x42);
    world.put_config(&edited);

    let chosen = Chosen::Picture(PathBuf::from(NEW_PICTURE));
    engine.handle(Message::Chosen(Theme::Light, chosen.clone()), &now);

    let expected = patched(&edited, Theme::Light, &chosen);
    assert_eq!(engine.config(), &expected, "the hand edit and the chosen path");
    assert_eq!(world.config_on_disk(), expected, "config.json keeps both");
}
