#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! The window's display commands (DESIGN.md §4.3, §6.7, §9.5): display targets carry a kind and a
//! key; settings and Browse commands with a display target change only that display's own settings
//! of the theme, and do nothing without them; Customize, Use the settings above again and Undo go
//! to the engine; setSpread changes one spread; Identify displays goes to the shell. A chosen path
//! lands in the display's own setting only, and display dialogs start from it.
//!
//! The contract, the engine and the dialogs are imported inside each test. All data is synthetic.

#[macro_use]
mod engine_support;

use engine_support::*;
use serde_json::{Value, json};
use yaw_core::appearance::{Color, Fit, Theme};
use yaw_core::config::{Background, ColorSlideshow, Config, Interval, Mode, SingleColor, Source, Spread};
use yaw_core::state::DisplayKey;

const OWN_PICTURE: &str = "C:/Users/you/Own/b.jpg";
const OWN_FOLDER: &str = "C:/Users/you/Own/BSlides";

/// colors_config() with B's own Light: color_bg(C_NEW) holding a picture path and a slideshow folder.
fn own_config() -> Config {
    let mut own = color_bg(C_NEW);
    own.picture.path = Some(path(OWN_PICTURE));
    own.picture_slideshow.folder = Some(path(OWN_FOLDER));
    set_own(colors_config(), &b(), Theme::Light, Some(own))
}

fn z() -> DisplayKey {
    key("Z")
}

fn display(name: &str) -> yaw_core::contract::Target {
    yaw_core::contract::Target::Display { key: key(name) }
}

fn own_light_mut<'a>(config: &'a mut Config, display: &DisplayKey) -> &'a mut Background {
    &mut config
        .displays
        .get_mut(display)
        .unwrap()
        .light
        .as_mut()
        .unwrap()
        .background
}

/// A picture slideshow with subfolders, 15 minutes, shuffled, tiled, with distinct fills and colors.
fn settings() -> yaw_core::contract::BackgroundSettings {
    use yaw_core::contract::{BackgroundSettings, PictureSettings, PictureSlideshowSettings};

    BackgroundSettings {
        source: Source::Picture,
        mode: Mode::Slideshow,
        picture: PictureSettings {
            fit: Fit::Center,
            fill: Color::rgb(0x10, 0x20, 0x30),
        },
        picture_slideshow: PictureSlideshowSettings {
            include_subfolders: true,
            interval_minutes: Interval::new(15).unwrap(),
            shuffle: true,
            fit: Fit::Tile,
            fill: Color::rgb(0x40, 0x50, 0x60),
        },
        color: SingleColor {
            value: Color::rgb(0x70, 0x80, 0x90),
        },
        color_slideshow: ColorSlideshow {
            colors: vec![Color::rgb(0xA0, 0xB0, 0xC0), Color::rgb(0x0A, 0x0B, 0x0C)],
            interval_minutes: Interval::new(30).unwrap(),
            shuffle: true,
        },
    }
}

fn settings_json() -> Value {
    json!({
        "source": "picture",
        "mode": "slideshow",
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

#[test]
fn display_targets_have_a_kind_and_a_key() {
    use yaw_core::contract::Target;

    let target = Target::Display { key: key("A") };
    let wire = json!({ "kind": "display", "key": "A" });
    assert_eq!(serde_json::to_value(&target).unwrap(), wire);
    assert_eq!(serde_json::from_value::<Target>(wire).unwrap(), target);
    assert_eq!(
        serde_json::to_value(Target::Shared).unwrap(),
        json!({ "kind": "shared" })
    );
    assert_eq!(
        serde_json::from_value::<Target>(json!({ "kind": "shared" })).unwrap(),
        Target::Shared
    );
    for rejected in [
        json!({ "kind": "display" }),
        json!({ "kind": "display", "key": 5 }),
        json!({ "kind": "display", "key": null }),
        json!({ "kind": "screen", "key": "A" }),
    ] {
        assert!(
            serde_json::from_value::<Target>(rejected.clone()).is_err(),
            "{rejected} is refused"
        );
    }
}

#[test]
fn new_commands_round_trip() {
    use yaw_core::contract::{Command, SlideshowKind};

    let cases = [
        (
            json!({ "type": "customizeDisplay", "key": "A", "theme": "light" }),
            Command::CustomizeDisplay {
                key: key("A"),
                theme: Theme::Light,
            },
        ),
        (
            json!({ "type": "useSharedSettings", "key": "A", "theme": "dark" }),
            Command::UseSharedSettings {
                key: key("A"),
                theme: Theme::Dark,
            },
        ),
        (
            json!({ "type": "undoUseSharedSettings", "key": "A", "theme": "light" }),
            Command::UndoUseSharedSettings {
                key: key("A"),
                theme: Theme::Light,
            },
        ),
        (
            json!({ "type": "setSpread", "theme": "light", "slideshow": "picture", "spread": "same" }),
            Command::SetSpread {
                theme: Theme::Light,
                slideshow: SlideshowKind::Picture,
                spread: Spread::Same,
            },
        ),
        (
            json!({ "type": "setSpread", "theme": "dark", "slideshow": "color", "spread": "different" }),
            Command::SetSpread {
                theme: Theme::Dark,
                slideshow: SlideshowKind::Color,
                spread: Spread::Different,
            },
        ),
        (json!({ "type": "identifyDisplays" }), Command::IdentifyDisplays),
        (
            json!({
                "type": "setBackground",
                "target": { "kind": "display", "key": "A" },
                "theme": "light",
                "settings": settings_json()
            }),
            Command::SetBackground {
                target: display("A"),
                theme: Theme::Light,
                settings: settings(),
            },
        ),
    ];
    for (wire, command) in cases {
        let parsed =
            serde_json::from_value::<Command>(wire.clone()).unwrap_or_else(|error| panic!("{wire}: {error}"));
        assert_eq!(parsed, command, "{wire}");
        assert_eq!(serde_json::to_value(&command).unwrap(), wire);
    }

    for rejected in [
        json!({ "type": "customizeDisplay", "theme": "light" }),
        json!({ "type": "customizeDisplay", "key": "A" }),
        json!({ "type": "customizeDisplay", "key": 5, "theme": "light" }),
        json!({ "type": "setSpread", "theme": "light", "slideshow": "none", "spread": "same" }),
        json!({ "type": "setSpread", "theme": "light", "slideshow": "picture", "spread": "random" }),
    ] {
        assert!(
            serde_json::from_value::<Command>(rejected.clone()).is_err(),
            "{rejected} is refused"
        );
    }
}

#[test]
fn display_targets_route_to_the_display_own_settings() {
    use yaw_core::contract::{Command, Request, Target, request};
    use yaw_core::engine::Message;

    let cfg = own_config();
    let mut expected = cfg.clone();
    {
        let own = own_light_mut(&mut expected, &b());
        own.source = Source::Picture;
        own.mode = Mode::Slideshow;
        own.picture.fit = Fit::Center;
        own.picture.fill = Color::rgb(0x10, 0x20, 0x30);
        own.picture_slideshow.include_subfolders = true;
        own.picture_slideshow.interval_minutes = Interval::new(15).unwrap();
        own.picture_slideshow.shuffle = true;
        own.picture_slideshow.fit = Fit::Tile;
        own.picture_slideshow.fill = Color::rgb(0x40, 0x50, 0x60);
        own.color.value = Color::rgb(0x70, 0x80, 0x90);
        own.color_slideshow = settings().color_slideshow;
    }
    let routed = request(
        Command::SetBackground {
            target: display("B"),
            theme: Theme::Light,
            settings: settings(),
        },
        &cfg,
    );
    assert_eq!(routed, Request::Engine(Message::Settings(expected.clone())));
    let own = expected.displays[&b()].light.as_ref().unwrap();
    assert_eq!(own.background.picture.path, Some(path(OWN_PICTURE)), "path kept");
    assert_eq!(
        own.background.picture_slideshow.folder,
        Some(path(OWN_FOLDER)),
        "folder kept"
    );
    assert_eq!(expected.light, cfg.light, "shared unchanged");

    for (target, theme) in [(display("B"), Theme::Dark), (display("Z"), Theme::Light)] {
        assert_eq!(
            request(
                Command::SetBackground {
                    target: target.clone(),
                    theme,
                    settings: settings(),
                },
                &cfg,
            ),
            Request::Snapshot,
            "{target:?} {theme:?}"
        );
    }
    assert_eq!(
        request(
            Command::ChoosePicture {
                target: display("B"),
                theme: Theme::Light,
            },
            &cfg,
        ),
        Request::ChooseDisplayPicture(b(), Theme::Light)
    );
    assert_eq!(
        request(
            Command::ChooseFolder {
                target: display("B"),
                theme: Theme::Light,
            },
            &cfg,
        ),
        Request::ChooseDisplayFolder(b(), Theme::Light)
    );
    assert_eq!(
        request(
            Command::ChoosePicture {
                target: display("B"),
                theme: Theme::Dark,
            },
            &cfg,
        ),
        Request::Snapshot
    );
    assert_eq!(
        request(
            Command::ChoosePicture {
                target: Target::Shared,
                theme: Theme::Light,
            },
            &cfg,
        ),
        Request::ChoosePicture(Theme::Light)
    );
}

#[test]
fn browse_folder_for_a_display_without_own_settings_is_the_snapshot() {
    use yaw_core::contract::{Command, Request, request};

    // B has own Light settings only; then no entry for B at all.
    let own_light = set_own(config(), &b(), Theme::Light, Some(own_bg()));
    for (theme, cfg) in [(Theme::Dark, own_light), (Theme::Light, config())] {
        assert_eq!(
            request(
                Command::ChooseFolder {
                    target: display("B"),
                    theme
                },
                &cfg
            ),
            Request::Snapshot,
            "{theme:?}"
        );
    }
}

#[test]
fn display_commands_route_to_the_engine_or_the_shell() {
    use yaw_core::contract::{Command, Request, request};
    use yaw_core::engine::Message;

    let cfg = own_config();
    let before = cfg.clone();
    assert_eq!(
        request(
            Command::CustomizeDisplay {
                key: a(),
                theme: Theme::Light,
            },
            &cfg,
        ),
        Request::Engine(Message::CustomizeDisplay(a(), Theme::Light))
    );
    assert_eq!(
        request(
            Command::UseSharedSettings {
                key: b(),
                theme: Theme::Light,
            },
            &cfg,
        ),
        Request::Engine(Message::UseSharedSettings(b(), Theme::Light))
    );
    assert_eq!(
        request(
            Command::UndoUseSharedSettings {
                key: b(),
                theme: Theme::Dark,
            },
            &cfg,
        ),
        Request::Engine(Message::UndoUseSharedSettings(b(), Theme::Dark))
    );
    assert_eq!(
        request(Command::IdentifyDisplays, &cfg),
        Request::IdentifyDisplays
    );
    assert_eq!(cfg, before, "the configuration passed in is unchanged");
}

#[test]
fn set_spread_changes_only_that_slideshows_spread() {
    use yaw_core::contract::{Command, Request, SlideshowKind, request};
    use yaw_core::engine::Message;

    let cfg = own_config();
    for theme in [Theme::Light, Theme::Dark] {
        for slideshow in [SlideshowKind::Picture, SlideshowKind::Color] {
            for spread in [Spread::Same, Spread::Different] {
                let mut expected = cfg.clone();
                let settings = match theme {
                    Theme::Light => &mut expected.light,
                    Theme::Dark => &mut expected.dark,
                };
                match slideshow {
                    SlideshowKind::Picture => settings.spread.picture_slideshow = spread,
                    SlideshowKind::Color => settings.spread.color_slideshow = spread,
                }
                assert_eq!(
                    request(
                        Command::SetSpread {
                            theme,
                            slideshow,
                            spread,
                        },
                        &cfg,
                    ),
                    Request::Engine(Message::Settings(expected)),
                    "{theme:?} {slideshow:?} {spread:?}"
                );
            }
        }
    }
}

#[test]
fn a_chosen_display_path_lands_in_the_own_setting_only() {
    use yaw_core::contract::{Chosen, display_chosen};

    let cfg = own_config();
    let picture = path("C:/Users/you/Own/new.jpg");
    let folder = path("C:/Users/you/Own/NewSlides");

    let mut expected = cfg.clone();
    own_light_mut(&mut expected, &b()).picture.path = Some(picture.clone());
    assert_eq!(
        display_chosen(&cfg, &b(), Theme::Light, Chosen::Picture(picture.clone())),
        expected
    );

    let mut expected = cfg.clone();
    own_light_mut(&mut expected, &b()).picture_slideshow.folder = Some(folder.clone());
    assert_eq!(
        display_chosen(&cfg, &b(), Theme::Light, Chosen::Folder(folder.clone())),
        expected
    );

    for (display, theme) in [(b(), Theme::Dark), (z(), Theme::Light)] {
        assert_eq!(
            display_chosen(&cfg, &display, theme, Chosen::Picture(picture.clone())),
            cfg,
            "{display:?} {theme:?}"
        );
        assert_eq!(
            display_chosen(&cfg, &display, theme, Chosen::Folder(folder.clone())),
            cfg,
            "{display:?} {theme:?}"
        );
    }
}

fn listed_view(display: DisplayKey, number: u32) -> yaw_core::contract::DisplayView {
    use yaw_core::contract::{Current, DisplaySize, DisplayThemeView, DisplayView};

    DisplayView {
        key: display,
        number,
        name: None,
        connected: true,
        size: Some(DisplaySize {
            width: 1920,
            height: 1080,
        }),
        light: DisplayThemeView {
            current: Current::Nothing,
            pictures: None,
        },
        dark: DisplayThemeView {
            current: Current::Nothing,
            pictures: None,
        },
    }
}

#[test]
fn display_dialogs_start_from_the_own_setting() {
    use yaw_core::native::{Dialog, DialogSpec, dialog, display_dialog};

    let world = World::with(&own_config());
    let engine = start!(world, at("12:00"));
    let mut snapshot = engine.snapshot(&at("12:00"));
    snapshot.displays = vec![listed_view(a(), 1), listed_view(b(), 2)];
    let filter = dialog(&snapshot.config, Theme::Light, Dialog::Picture).filter;
    assert!(filter.is_some());

    assert_eq!(
        display_dialog(&snapshot, &b(), Theme::Light, Dialog::Picture),
        DialogSpec {
            title: "Choose a picture for Light on display 2".into(),
            filter: filter.clone(),
            start: Some(path("C:/Users/you/Own")),
        }
    );
    assert_eq!(
        display_dialog(&snapshot, &b(), Theme::Light, Dialog::Folder),
        DialogSpec {
            title: "Choose a folder for the Light slideshow on display 2".into(),
            filter: None,
            start: Some(path(OWN_FOLDER)),
        }
    );
    assert_eq!(
        display_dialog(&snapshot, &b(), Theme::Dark, Dialog::Picture),
        DialogSpec {
            title: "Choose a picture for Dark on display 2".into(),
            filter: filter.clone(),
            start: None,
        }
    );

    snapshot.displays = vec![listed_view(a(), 1)];
    assert_eq!(
        display_dialog(&snapshot, &b(), Theme::Light, Dialog::Picture),
        DialogSpec {
            title: "Choose a picture for Light on this display".into(),
            filter: filter.clone(),
            start: Some(path("C:/Users/you/Own")),
        }
    );
    assert_eq!(
        display_dialog(&snapshot, &b(), Theme::Light, Dialog::Folder),
        DialogSpec {
            title: "Choose a folder for the Light slideshow on this display".into(),
            filter: None,
            start: Some(path(OWN_FOLDER)),
        }
    );
}

#[test]
fn the_engine_applies_a_chosen_display_path() {
    use yaw_core::contract::Chosen;
    use yaw_core::engine::Message;

    let cfg = own_config();
    let world = World::with(&cfg);
    let mut engine = start!(world, at("12:00"));
    let folder = path("C:/Users/you/Own/New");

    engine.handle(
        Message::DisplayChosen(b(), Theme::Light, Chosen::Folder(folder.clone())),
        &at("12:00:10"),
    );
    let on_disk = world.config_on_disk();
    let mut expected = cfg.clone();
    own_light_mut(&mut expected, &b()).picture_slideshow.folder = Some(folder.clone());
    assert_eq!(on_disk, expected);
    assert_eq!(on_disk.light, cfg.light, "shared unchanged");

    engine.handle(
        Message::DisplayChosen(b(), Theme::Dark, Chosen::Folder(path("C:/Users/you/Own/Dark"))),
        &at("12:00:20"),
    );
    assert_eq!(world.config_on_disk(), expected, "no own Dark: unchanged");
    assert_eq!(engine.config(), &expected);
}
