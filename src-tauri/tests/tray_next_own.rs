#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(windows)]

//! The tray's Next background with displays that have their own settings (DESIGN.md §6.7, §9.4):
//! it is on when the shown theme's shared background is a picture or color slideshow, or when a
//! connected listed display has own settings of that theme that are one.
//!
//! The tray module is imported inside the test. Snapshots start from an engine snapshot on the
//! core's fakes and take synthetic displays and settings. No tray icon or menu is created.

use std::collections::BTreeMap;

use yaw_core::appearance::Theme;
use yaw_core::config::{Background, Config, DisplaySettings, DisplayTheme, Mode, Source};
use yaw_core::contract::{Current, DisplaySize, DisplayThemeView, DisplayView, Snapshot};
use yaw_core::engine::Capabilities;
use yaw_core::state::DisplayKey;

/// A snapshot read from an engine on the core's fakes (an empty desktop, a zero random generator,
/// default capabilities, 2026-11-14 12:00 UTC).
fn engine_snapshot() -> Snapshot {
    use yaw_core::appearance::{Color, Fit};
    use yaw_core::engine::{Engine, Platform};
    use yaw_core::fakes::{
        CallLog, FakeAutostart, FakePictureFolder, FakeStore, FakeSystemTheme, FakeWallpaper,
    };
    use yaw_core::slideshow::Random;
    use yaw_core::state::OwnBackground;

    struct Zero;

    impl Random for Zero {
        fn next_u64(&mut self) -> u64 {
            0
        }
    }

    let log = CallLog::new();
    let desktop = OwnBackground {
        pictures: BTreeMap::new(),
        fit: Fit::Fill,
        color: Color::BLACK,
        rotation: None,
    };
    let now = "2026-11-14T12:00:00Z"
        .parse::<jiff::Timestamp>()
        .unwrap()
        .to_zoned_datetime(jiff::tz::TimeZone::UTC);
    let engine = Engine::start(
        Platform {
            theme: FakeSystemTheme::new(&log),
            wallpaper: FakeWallpaper::new(&log, desktop),
            folder: FakePictureFolder::new(&log),
            store: FakeStore::new(&log),
            autostart: Box::new(FakeAutostart::new()),
        },
        Zero,
        Capabilities::default(),
        &now,
    );
    engine.snapshot(&now)
}

fn key(name: &str) -> DisplayKey {
    DisplayKey(name.to_string())
}

fn background(theme: Theme, source: Source, mode: Mode) -> Background {
    let mut background = Background::defaults(theme);
    background.source = source;
    background.mode = mode;
    background
}

fn listed(name: &str, number: u32, connected: bool) -> DisplayView {
    let nothing = DisplayThemeView {
        current: Current::Nothing,
        pictures: None,
    };
    DisplayView {
        key: key(name),
        number,
        name: None,
        connected,
        size: connected.then_some(DisplaySize {
            width: 1920,
            height: 1080,
        }),
        light: nothing.clone(),
        dark: nothing,
    }
}

/// `config` with `name`'s own `theme` background.
fn own(mut config: Config, name: &str, theme: Theme, source: Source, mode: Mode) -> Config {
    let entry = config.displays.entry(key(name)).or_insert(DisplaySettings {
        name: None,
        light: None,
        dark: None,
    });
    let value = Some(DisplayTheme {
        background: background(theme, source, mode),
    });
    match theme {
        Theme::Light => entry.light = value,
        Theme::Dark => entry.dark = value,
    }
    config
}

/// Whether "Next background" is on in the tray for `snapshot`.
fn next_enabled(snapshot: Snapshot) -> bool {
    use yaw_shell::runner::Update;
    use yaw_shell::tray::{Entry, Item, view};

    view(Some(&Update::Snapshot(snapshot)))
        .menu
        .into_iter()
        .find_map(|entry| match entry {
            Entry::Action {
                item: Item::NextBackground,
                enabled,
                ..
            } => Some(enabled),
            _ => None,
        })
        .expect("the menu has Next background")
}

#[test]
fn next_background_follows_own_slideshows_of_connected_displays() {
    let snapshot = |theme: Theme, config: Config| {
        let mut snapshot = engine_snapshot();
        snapshot.status.theme = theme;
        snapshot.status.paused = false;
        snapshot.config = config;
        snapshot.displays = vec![listed("A", 1, true), listed("B", 2, false)];
        snapshot
    };

    let mut shared_slideshow = Config::default();
    shared_slideshow.light.background = background(Theme::Light, Source::Picture, Mode::Slideshow);
    assert!(
        next_enabled(snapshot(Theme::Light, shared_slideshow)),
        "a shared Light slideshow"
    );

    let mut single = Config::default();
    single.light.background = background(Theme::Light, Source::Color, Mode::Single);

    let a_slideshow = own(
        single.clone(),
        "A",
        Theme::Light,
        Source::Picture,
        Mode::Slideshow,
    );
    assert!(
        next_enabled(snapshot(Theme::Light, a_slideshow)),
        "A (connected) has an own Light picture slideshow"
    );

    let a_single = own(single.clone(), "A", Theme::Light, Source::Picture, Mode::Single);
    assert!(
        !next_enabled(snapshot(Theme::Light, a_single)),
        "A has an own single picture"
    );

    let b_slideshow = own(single.clone(), "B", Theme::Light, Source::Color, Mode::Slideshow);
    assert!(
        !next_enabled(snapshot(Theme::Light, b_slideshow)),
        "B's own slideshow: B isn't connected"
    );

    let a_dark = own(single, "A", Theme::Dark, Source::Color, Mode::Slideshow);
    assert!(
        !next_enabled(snapshot(Theme::Light, a_dark.clone())),
        "A's own slideshow is a Dark one"
    );
    assert!(
        next_enabled(snapshot(Theme::Dark, a_dark)),
        "Dark shown: A's own Dark slideshow"
    );
}
