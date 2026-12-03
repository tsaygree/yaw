#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(windows)]

//! The tray's model (DESIGN.md §9.4): the tooltip, warning dot, menu and click of each engine
//! report, before the first one and after Stopped; the menu items' ids and the window commands they
//! send, routed like the window's (§4.3); the warning dot's pixels; and the content and app identity
//! of the notifications.
//!
//! The tray module is imported inside each test, so that this file stands alone. Snapshots start
//! from an engine snapshot on the core's fakes and take synthetic values; expected labels are
//! literals written here. Paths are placeholders that are never touched. No tray icon, menu or
//! notification is created.

use std::path::Path;

use yaw_core::appearance::Theme;
use yaw_core::config::{Config, Mode, Source, TimeOfDay};
use yaw_core::contract::{Current, ProblemKind, ProblemPlace, ProblemView, Snapshot, Status, ThemeView};
use yaw_core::engine::Capabilities;

/// A snapshot read from an engine on the core's fakes (an empty desktop, a zero random generator,
/// default capabilities, 2026-11-14 12:00 UTC): the starting point of the snapshots here, so they
/// hold every field a snapshot has.
fn engine_snapshot() -> Snapshot {
    use std::collections::BTreeMap;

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

/// A snapshot with the given status and `problems` ThemeNotApplied problems, starting from an
/// engine snapshot.
fn snapshot(theme: Theme, paused: bool, tray: &str, config: Config, problems: usize) -> Snapshot {
    let mut snapshot = engine_snapshot();
    snapshot.version = String::new();
    snapshot.time = TimeOfDay::new(12, 0).unwrap();
    snapshot.config = config;
    snapshot.status = Status {
        theme,
        manual: false,
        paused,
        text: String::new(),
        tray: tray.into(),
    };
    snapshot.light = ThemeView {
        current: Current::Nothing,
        pictures: None,
    };
    snapshot.dark = ThemeView {
        current: Current::Nothing,
        pictures: None,
    };
    snapshot.problems = (0..problems)
        .map(|_| ProblemView {
            kind: ProblemKind::ThemeNotApplied,
            text: "x".into(),
            at: ProblemPlace::Schedule,
            action: None,
        })
        .collect();
    snapshot.capabilities = Capabilities::default();
    snapshot.revision = 0;
    snapshot
}

/// The default configuration with `theme`'s background set to `source` and `mode`.
fn with_background(theme: Theme, source: Source, mode: Mode) -> Config {
    let mut config = Config::default();
    let background = match theme {
        Theme::Light => &mut config.light.background,
        Theme::Dark => &mut config.dark.background,
    };
    background.source = source;
    background.mode = mode;
    config
}

const BACKGROUND: [u8; 4] = [10, 20, 30, 40];
const RED: [u8; 4] = [0xC4, 0x2B, 0x1C, 0xFF];

/// A `width` × `height` RGBA buffer with every pixel `BACKGROUND`.
fn plain(width: u32, height: u32) -> Vec<u8> {
    BACKGROUND.repeat((width * height) as usize)
}

/// The pixel at (x, y) of a row-major RGBA buffer.
fn pixel(rgba: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let offset = ((y * width + x) * 4) as usize;
    rgba[offset..offset + 4].try_into().unwrap()
}

/// The pixels of `rgba` that are not `BACKGROUND`, as (x, y); each of them must be red.
fn dot_pixels(rgba: &[u8], width: u32, height: u32) -> Vec<(u32, u32)> {
    let mut dot = Vec::new();
    for y in 0..height {
        for x in 0..width {
            let value = pixel(rgba, width, x, y);
            if value != BACKGROUND {
                assert_eq!(value, RED, "pixel ({x}, {y}) is either unchanged or red");
                dot.push((x, y));
            }
        }
    }
    dot
}

#[test]
fn starting_view() {
    use yaw_shell::tray::{Entry, Item, LeftClick, View, view};

    assert_eq!(
        view(None),
        View {
            tooltip: "YAW".into(),
            warning: false,
            menu: vec![
                Entry::Text("YAW".into()),
                Entry::Separator,
                Entry::Action {
                    item: Item::OpenSettings,
                    label: "Open settings…".into(),
                    enabled: true,
                },
                Entry::Action {
                    item: Item::Exit,
                    label: "Exit".into(),
                    enabled: true,
                },
            ],
            left_click: LeftClick::OpenSettings,
        }
    );
}

#[test]
fn normal_view() {
    use yaw_core::manual_control::PauseKind;
    use yaw_shell::runner::Update;
    use yaw_shell::tray::{Entry, Item, LeftClick, View, view};

    let update = Update::Snapshot(snapshot(
        Theme::Dark,
        false,
        "Dark until 08:00",
        Config::default(),
        0,
    ));
    assert_eq!(
        view(Some(&update)),
        View {
            tooltip: "YAW: Dark until 08:00".into(),
            warning: false,
            menu: vec![
                Entry::Text("YAW".into()),
                Entry::Text("Dark until 08:00".into()),
                Entry::Separator,
                Entry::Action {
                    item: Item::SwitchNow(Theme::Light),
                    label: "Switch to Light now".into(),
                    enabled: true,
                },
                Entry::Action {
                    item: Item::NextBackground,
                    label: "Next background".into(),
                    enabled: false,
                },
                Entry::Submenu {
                    label: "Pause".into(),
                    entries: vec![
                        Entry::Action {
                            item: Item::Pause(PauseKind::OneHour),
                            label: "For 1 hour".into(),
                            enabled: true,
                        },
                        Entry::Action {
                            item: Item::Pause(PauseKind::NextSwitch),
                            label: "Until the next switch".into(),
                            enabled: true,
                        },
                        Entry::Action {
                            item: Item::Pause(PauseKind::UntilResumed),
                            label: "Until I resume".into(),
                            enabled: true,
                        },
                    ],
                },
                Entry::Separator,
                Entry::Action {
                    item: Item::OpenSettings,
                    label: "Open settings…".into(),
                    enabled: true,
                },
                Entry::Action {
                    item: Item::Exit,
                    label: "Exit".into(),
                    enabled: true,
                },
            ],
            left_click: LeftClick::OpenSettings,
        },
        "the default config's backgrounds are \"Don't change\", so Next background is off"
    );
}

#[test]
fn tooltip_counts_problems() {
    use yaw_shell::runner::Update;
    use yaw_shell::tray::{LeftClick, view};

    let one = view(Some(&Update::Snapshot(snapshot(
        Theme::Light,
        false,
        "Light until 17:00",
        Config::default(),
        1,
    ))));
    assert_eq!(one.tooltip, "YAW: Light until 17:00 · 1 problem");
    assert!(one.warning);
    assert_eq!(one.left_click, LeftClick::OpenSettings);

    let three = view(Some(&Update::Snapshot(snapshot(
        Theme::Light,
        false,
        "Light until 17:00",
        Config::default(),
        3,
    ))));
    assert_eq!(three.tooltip, "YAW: Light until 17:00 · 3 problems");
    assert!(three.warning);
    assert_eq!(three.left_click, LeftClick::OpenSettings);
}

#[test]
fn switch_names_the_other_theme() {
    use yaw_shell::runner::Update;
    use yaw_shell::tray::{Entry, Item, view};

    let light = view(Some(&Update::Snapshot(snapshot(
        Theme::Light,
        false,
        "Light until 17:00",
        Config::default(),
        0,
    ))));
    assert_eq!(
        light.menu[3],
        Entry::Action {
            item: Item::SwitchNow(Theme::Dark),
            label: "Switch to Dark now".into(),
            enabled: true,
        }
    );

    let dark = view(Some(&Update::Snapshot(snapshot(
        Theme::Dark,
        false,
        "Dark until 08:00",
        Config::default(),
        0,
    ))));
    assert_eq!(
        dark.menu[3],
        Entry::Action {
            item: Item::SwitchNow(Theme::Light),
            label: "Switch to Light now".into(),
            enabled: true,
        }
    );
}

#[test]
fn next_background_follows_the_shown_theme() {
    use yaw_shell::runner::Update;
    use yaw_shell::tray::{Entry, Item, view};

    let next_background = |shown: Theme, config: Config| {
        let view = view(Some(&Update::Snapshot(snapshot(
            shown, false, "status", config, 0,
        ))));
        view.menu[4].clone()
    };
    let entry = |enabled: bool| Entry::Action {
        item: Item::NextBackground,
        label: "Next background".into(),
        enabled,
    };

    let cases = [
        (Source::Picture, Mode::Slideshow, true),
        (Source::Color, Mode::Slideshow, true),
        (Source::Picture, Mode::Single, false),
        (Source::Color, Mode::Single, false),
        (Source::None, Mode::Slideshow, false),
    ];
    for (source, mode, enabled) in cases {
        assert_eq!(
            next_background(Theme::Light, with_background(Theme::Light, source, mode)),
            entry(enabled),
            "shown Light with a Light background of {source:?} and {mode:?}"
        );
    }

    assert_eq!(
        next_background(
            Theme::Dark,
            with_background(Theme::Light, Source::Color, Mode::Slideshow)
        ),
        entry(false),
        "only the theme that isn't shown has a slideshow"
    );
}

#[test]
fn paused_menu_offers_resume() {
    use yaw_shell::runner::Update;
    use yaw_shell::tray::{Entry, Item, view};

    let view = view(Some(&Update::Snapshot(snapshot(
        Theme::Dark,
        true,
        "Dark, paused until you resume",
        Config::default(),
        0,
    ))));
    assert_eq!(view.tooltip, "YAW: Dark, paused until you resume");
    assert_eq!(view.menu.len(), 9);
    assert_eq!(
        view.menu[5],
        Entry::Action {
            item: Item::Resume,
            label: "Resume".into(),
            enabled: true,
        }
    );
    assert!(
        !view
            .menu
            .iter()
            .any(|entry| matches!(entry, Entry::Submenu { .. })),
        "no Pause submenu while paused"
    );
}

#[test]
fn stopped_view() {
    use yaw_core::recovery::STOPPED_TEXT;
    use yaw_shell::runner::Update;
    use yaw_shell::tray::{Entry, Item, LeftClick, View, view};

    assert_eq!(
        view(Some(&Update::Stopped)),
        View {
            tooltip: STOPPED_TEXT.into(),
            warning: true,
            menu: vec![
                Entry::Text("YAW".into()),
                Entry::Text(STOPPED_TEXT.into()),
                Entry::Separator,
                Entry::Action {
                    item: Item::Restart,
                    label: "Restart YAW".into(),
                    enabled: true,
                },
                Entry::Separator,
                Entry::Action {
                    item: Item::Exit,
                    label: "Exit".into(),
                    enabled: true,
                },
            ],
            left_click: LeftClick::Menu,
        }
    );
}

#[test]
fn item_ids_round_trip() {
    use std::collections::BTreeSet;
    use yaw_core::manual_control::PauseKind;
    use yaw_shell::tray::Item;

    let items = [
        (Item::SwitchNow(Theme::Light), "switch-light"),
        (Item::SwitchNow(Theme::Dark), "switch-dark"),
        (Item::NextBackground, "next-background"),
        (Item::Pause(PauseKind::OneHour), "pause-one-hour"),
        (Item::Pause(PauseKind::NextSwitch), "pause-next-switch"),
        (Item::Pause(PauseKind::UntilResumed), "pause-until-resumed"),
        (Item::Resume, "resume"),
        (Item::OpenSettings, "open-settings"),
        (Item::Restart, "restart"),
        (Item::Exit, "exit"),
    ];
    for (item, id) in items {
        assert_eq!(item.id(), id, "{item:?}");
        assert_eq!(Item::parse(item.id()), Some(item), "{item:?}");
    }
    let ids: BTreeSet<&str> = items.iter().map(|(item, _)| item.id()).collect();
    assert_eq!(ids.len(), 10, "the ten ids are distinct");

    for other in ["", "title", "switch-blue", "Exit", "exit "] {
        assert_eq!(Item::parse(other), None, "{other:?}");
    }
}

#[test]
fn command_items_send_the_window_commands() {
    use yaw_core::contract::{self, Command, Request};
    use yaw_core::engine::Message;
    use yaw_core::manual_control::{Action, PauseKind};
    use yaw_shell::tray::{Item, message};

    let config = Config::default();
    let rows = [
        (
            Item::SwitchNow(Theme::Light),
            Command::SwitchNow { theme: Theme::Light },
            Message::Control(Action::SwitchNow(Theme::Light)),
        ),
        (
            Item::SwitchNow(Theme::Dark),
            Command::SwitchNow { theme: Theme::Dark },
            Message::Control(Action::SwitchNow(Theme::Dark)),
        ),
        (
            Item::NextBackground,
            Command::NextBackground,
            Message::NextBackground,
        ),
        (
            Item::Pause(PauseKind::OneHour),
            Command::Pause {
                kind: PauseKind::OneHour,
            },
            Message::Control(Action::Pause(PauseKind::OneHour)),
        ),
        (
            Item::Pause(PauseKind::NextSwitch),
            Command::Pause {
                kind: PauseKind::NextSwitch,
            },
            Message::Control(Action::Pause(PauseKind::NextSwitch)),
        ),
        (
            Item::Pause(PauseKind::UntilResumed),
            Command::Pause {
                kind: PauseKind::UntilResumed,
            },
            Message::Control(Action::Pause(PauseKind::UntilResumed)),
        ),
        (Item::Resume, Command::Resume, Message::Control(Action::Resume)),
    ];
    for (item, command, expected) in rows {
        assert_eq!(item.command(), Some(command.clone()), "{item:?}");
        assert_eq!(
            message(command.clone(), &config),
            Some(expected.clone()),
            "{item:?}"
        );
        assert_eq!(
            contract::request(command, &config),
            Request::Engine(expected),
            "{item:?} is routed like the window's command"
        );
    }

    for item in [Item::OpenSettings, Item::Restart, Item::Exit] {
        assert_eq!(item.command(), None, "{item:?}");
    }
    assert_eq!(message(Command::GetSnapshot, &config), None);
    assert_eq!(message(Command::CopyDetails, &config), None);
}

#[test]
fn warning_dot_pixels() {
    use yaw_shell::tray::with_warning_dot;

    let icon = plain(32, 32);
    let dotted = with_warning_dot(&icon, 32, 32);
    assert_eq!(dotted.len(), icon.len());
    for (x, y) in [(25, 25), (31, 25), (25, 31), (18, 25), (24, 18)] {
        assert_eq!(pixel(&dotted, 32, x, y), RED, "({x}, {y}) is in the dot");
    }
    for (x, y) in [(18, 18), (31, 31), (17, 25), (0, 0), (31, 17)] {
        assert_eq!(
            pixel(&dotted, 32, x, y),
            BACKGROUND,
            "({x}, {y}) is outside the dot"
        );
    }
    assert_eq!(dot_pixels(&dotted, 32, 32).len(), 156);

    let small = with_warning_dot(&plain(4, 4), 4, 4);
    assert_eq!(small.len(), 4 * 4 * 4);
    assert_eq!(dot_pixels(&small, 4, 4), vec![(2, 2), (3, 2), (2, 3), (3, 3)]);

    let wide = with_warning_dot(&plain(6, 4), 6, 4);
    assert_eq!(wide.len(), 6 * 4 * 4);
    assert_eq!(dot_pixels(&wide, 6, 4), vec![(4, 2), (5, 2), (4, 3), (5, 3)]);
}

#[test]
fn warning_dot_leaves_bad_input_alone() {
    use yaw_shell::tray::with_warning_dot;

    let mut short = plain(32, 32);
    short.pop();
    assert_eq!(with_warning_dot(&short, 32, 32), short, "one byte short");

    let one = plain(1, 1);
    assert_eq!(with_warning_dot(&one, 1, 1), one, "diameter 0");

    assert_eq!(with_warning_dot(&[], 0, 0), Vec::<u8>::new(), "empty");

    let two = plain(2, 2);
    assert_eq!(with_warning_dot(&two, 4, 4), two, "a 2×2 buffer passed as 4×4");
}

#[test]
fn notification_content() {
    use yaw_core::problems::Problem;
    use yaw_shell::tray::{Notification, notification};

    assert_eq!(
        notification(&Problem::ThemeNotApplied),
        Notification {
            title: "YAW",
            text: "Couldn't switch the theme. YAW will try again at the next check.".into(),
        }
    );
    assert_eq!(
        notification(&Problem::InternalErrorRecovered),
        Notification {
            title: "YAW",
            text: Problem::InternalErrorRecovered.text(),
        }
    );
    assert_eq!(
        Problem::InternalErrorRecovered.text(),
        "YAW hit an internal error and recovered."
    );
}

#[test]
fn notification_identity_rule() {
    use yaw_shell::tray::{AppId, app_id};

    let cases = [
        (r"C:\Synthetic\yaw\target\release\yaw.exe", AppId::PowerShell),
        (r"C:\Synthetic\yaw\target\debug\yaw.exe", AppId::PowerShell),
        (r"C:\Synthetic\yaw\TARGET\Release\yaw.exe", AppId::PowerShell),
        (r"C:\Synthetic\Programs\YAW\yaw.exe", AppId::Identifier),
        (
            r"C:\Synthetic\yaw\target\x86_64-pc-windows-msvc\release\yaw.exe",
            AppId::Identifier,
        ),
        (r"C:\Synthetic\yaw\target\release\deps\yaw.exe", AppId::Identifier),
        (r"C:\Synthetic\release\yaw.exe", AppId::Identifier),
        ("yaw.exe", AppId::Identifier),
    ];
    for (exe, expected) in cases {
        assert_eq!(app_id(Path::new(exe)), expected, "{exe}");
    }
}
