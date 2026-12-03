#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! Customize, Use the settings above again and Undo (DESIGN.md §6.7, §9.5): Customize copies the
//! theme's shared settings to a listed display, with its reported name, and seeds its slideshow
//! position so it goes on showing what it showed; the message then continues like any settings
//! change. Use the settings above again drops the display's own settings of a theme (and an entry
//! left empty); Undo brings the last dropped settings back once, in memory only.
//!
//! The engine is imported inside each test (its macros too). All data is synthetic.

#[macro_use]
mod engine_support;
#[macro_use]
mod display_support;

use std::collections::BTreeMap;

use display_support::*;
use engine_support::*;
use yaw_core::appearance::Theme;
use yaw_core::config::{Config, DisplaySettings, DisplayTheme, Spread};
use yaw_core::fakes::Call;
use yaw_core::state::{DisplayKey, OwnBackground, State};

fn non_due() -> jiff::ZonedDateTime {
    at("12:00:30")
}

fn deadline() -> jiff::ZonedDateTime {
    at("12:01")
}

/// The fakes with `config`, the default state and `desktop`; the displays report IPS (A) and OLED (B).
fn named_world(config: &Config, desktop: OwnBackground) -> World {
    let world = World::seeded(config, &State::default(), desktop);
    names(&world, &[(a(), IPS), (b(), OLED)]);
    add_folders(&world);
    world
}

/// Light: a one-minute picture slideshow of Day with `spread`.
fn pictures(spread: Spread) -> Config {
    set_spread(
        set_bg(colors_config(), Theme::Light, slides1(DAY)),
        Theme::Light,
        spread,
        Spread::Same,
    )
}

/// Light: a one-minute color slideshow of three colors with `spread`.
fn colors(spread: Spread) -> Config {
    set_spread(
        set_bg(colors_config(), Theme::Light, colors1(&[C_LIGHT, C_NEW, C_OTHER])),
        Theme::Light,
        Spread::Same,
        spread,
    )
}

fn own_light(config: &Config, display: &DisplayKey) -> Option<yaw_core::config::Background> {
    config
        .displays
        .get(display)
        .and_then(|entry| entry.light.as_ref())
        .map(|theme| theme.background.clone())
}

fn picture(name: &std::path::Path) -> yaw_core::contract::Current {
    yaw_core::contract::Current::Picture {
        path: name.to_path_buf(),
        fit: SLIDE_FIT,
        fill: SLIDE_FILL,
    }
}

#[test]
fn customize_copies_the_shared_settings_and_the_reported_name() {
    use yaw_core::engine::Message;

    let cfg = pictures(Spread::Same);
    let world = named_world(&cfg, two_displays());
    let mut engine = start_raw!(world, at("12:00"));

    engine.handle(Message::CustomizeDisplay(b(), Theme::Light), &non_due());
    let on_disk = world.config_on_disk();
    assert_eq!(
        on_disk.displays,
        BTreeMap::from([(
            b(),
            DisplaySettings {
                name: Some(OLED.to_string()),
                light: Some(DisplayTheme {
                    background: cfg.light.background.clone(),
                }),
                dark: None,
            }
        )])
    );
    assert_eq!(on_disk.light, cfg.light, "shared Light unchanged");
    assert_eq!(on_disk.dark, cfg.dark, "shared Dark unchanged");

    let config = engine.config().clone();
    let slot = display_slot(engine.state(), &b(), Theme::Light);
    engine.handle(Message::CustomizeDisplay(b(), Theme::Light), &at("12:00:40"));
    assert_eq!(engine.config(), &config, "a second Customize changes nothing");
    assert_eq!(world.config_on_disk(), config);
    assert_eq!(display_slot(engine.state(), &b(), Theme::Light), slot);
}

#[test]
fn customize_needs_a_listed_display_or_an_entry() {
    use yaw_core::engine::Message;

    let world = named_world(&pictures(Spread::Same), two_displays());
    let mut engine = start_raw!(world, at("12:00"));
    engine.handle(Message::CustomizeDisplay(z(), Theme::Light), &non_due());
    assert!(engine.config().displays.is_empty());
    assert!(world.config_on_disk().displays.is_empty());
    assert!(!engine.state().slideshows.displays.contains_key(&z()));

    let cfg = set_name(pictures(Spread::Same), &d(), "Stored D");
    let world = named_world(&cfg, two_displays());
    let mut engine = start_raw!(world, at("12:00"));
    engine.handle(Message::CustomizeDisplay(d(), Theme::Light), &non_due());
    let on_disk = world.config_on_disk();
    assert_eq!(own_light(&on_disk, &d()), Some(cfg.light.background.clone()));
    assert_eq!(
        on_disk.displays.get(&d()).and_then(|entry| entry.name.clone()),
        Some("Stored D".to_string())
    );
}

#[test]
fn customize_continues_the_same_slideshow_without_a_change() {
    use yaw_core::engine::Message;

    for (label, cfg, is_picture) in [
        ("pictures", pictures(Spread::Same), true),
        ("colors", colors(Spread::Same), false),
    ] {
        let world = named_world(&cfg, two_displays());
        let mut engine = start_raw!(world, at("12:00"));
        let before = shared_slot(engine.state(), Theme::Light);
        let shown_before = view(&engine.snapshot(&non_due()), &b()).light.current.clone();
        world.take();

        engine.handle(Message::CustomizeDisplay(b(), Theme::Light), &non_due());
        assert_eq!(mutations(&world.take()), Vec::<Call>::new(), "{label}");
        if is_picture {
            assert_eq!(
                picture_slot(engine.state(), &b(), Theme::Light),
                Some(before.picture),
                "{label}"
            );
        } else {
            assert_eq!(
                color_slot(engine.state(), &b(), Theme::Light),
                Some(before.color),
                "{label}"
            );
        }
        assert_eq!(
            view(&engine.snapshot(&non_due()), &b()).light.current,
            shown_before,
            "{label}"
        );
        assert_eq!(engine.next_check(), deadline().timestamp(), "{label}");
    }
}

#[test]
fn customize_keeps_the_sole_displays_position() {
    use yaw_core::engine::Message;

    for (label, cfg, is_picture) in [
        ("pictures", pictures(Spread::Same), true),
        ("colors", colors(Spread::Same), false),
    ] {
        let world = named_world(&cfg, original_desktop());
        let mut engine = start_raw!(world, at("12:00"));
        let before = shared_slot(engine.state(), Theme::Light);
        world.take();

        engine.handle(Message::CustomizeDisplay(a(), Theme::Light), &non_due());
        assert_eq!(mutations(&world.take()), Vec::<Call>::new(), "{label}");
        if is_picture {
            assert_eq!(
                picture_slot(engine.state(), &a(), Theme::Light),
                Some(before.picture),
                "{label}"
            );
        } else {
            assert_eq!(
                color_slot(engine.state(), &a(), Theme::Light),
                Some(before.color),
                "{label}"
            );
        }
        assert_eq!(engine.next_check(), deadline().timestamp(), "{label}");
    }
}

#[test]
fn customize_keeps_a_dealt_card_in_a_different_group() {
    use yaw_core::contract::Current;
    use yaw_core::engine::Message;

    // (a) Pictures: A p1, B p2, C p3.
    let cfg = set_spread(
        set_bg(colors_config(), Theme::Light, slides1(TRIO)),
        Theme::Light,
        Spread::Different,
        Spread::Same,
    );
    let world = named_world(&cfg, three_displays());
    let mut engine = start_raw!(world, at("12:00"));
    let cards = [
        (a(), trio("p1.jpg")),
        (b(), trio("p2.jpg")),
        (c(), trio("p3.jpg")),
    ];
    for (display, card) in &cards {
        assert_eq!(
            picture_slot(engine.state(), display, Theme::Light),
            Some(shown_since(card.clone(), &at("12:00"))),
            "{display:?}'s card"
        );
    }
    let shared = shared_slot(engine.state(), Theme::Light);
    world.take();

    engine.handle(Message::CustomizeDisplay(b(), Theme::Light), &non_due());
    assert_eq!(mutations(&world.take()), Vec::<Call>::new());
    for (display, card) in &cards {
        assert_eq!(
            picture_slot(engine.state(), display, Theme::Light),
            Some(shown_since(card.clone(), &at("12:00"))),
            "{display:?}'s card unchanged"
        );
    }
    assert_eq!(shared_slot(engine.state(), Theme::Light), shared);
    let snapshot = engine.snapshot(&non_due());
    for (display, card) in &cards {
        assert_eq!(
            view(&snapshot, display).light.current,
            picture(card),
            "{display:?} shows its card"
        );
    }
    assert_eq!(engine.next_check(), deadline().timestamp());

    // (b) Colors: A C_LIGHT, B C_NEW, C C_OTHER.
    let world = named_world(&colors(Spread::Different), three_displays());
    let mut engine = start_raw!(world, at("12:00"));
    let cards = [(a(), C_LIGHT), (b(), C_NEW), (c(), C_OTHER)];
    for (display, card) in &cards {
        assert_eq!(
            color_slot(engine.state(), display, Theme::Light),
            Some(shown_since(*card, &at("12:00"))),
            "{display:?}'s card"
        );
    }
    let shared = shared_slot(engine.state(), Theme::Light);
    world.take();

    engine.handle(Message::CustomizeDisplay(b(), Theme::Light), &non_due());
    assert_eq!(mutations(&world.take()), Vec::<Call>::new());
    for (display, card) in &cards {
        assert_eq!(
            color_slot(engine.state(), display, Theme::Light),
            Some(shown_since(*card, &at("12:00"))),
            "{display:?}'s card unchanged"
        );
    }
    assert_eq!(shared_slot(engine.state(), Theme::Light), shared);
    let snapshot = engine.snapshot(&non_due());
    for (display, card) in &cards {
        assert_eq!(
            view(&snapshot, display).light.current,
            Current::Color { value: *card },
            "{display:?} shows its card"
        );
    }
    assert_eq!(engine.next_check(), deadline().timestamp());
}

#[test]
fn the_other_display_of_a_group_of_two_returns_to_the_shared_position() {
    use yaw_core::engine::Message;

    let world = named_world(&pictures(Spread::Different), two_displays());
    let mut engine = start_raw!(world, at("12:00"));
    let desktop = world.desktop();
    assert_eq!(desktop.pictures.get(&a()), Some(&Some(day("a.jpg"))));
    assert_eq!(desktop.pictures.get(&b()), Some(&Some(day("b.jpg"))));
    world.take();

    engine.handle(Message::CustomizeDisplay(b(), Theme::Light), &non_due());
    let calls = world.take();
    assert_eq!(calls_on(&calls, &b()), Vec::<Call>::new());
    assert_eq!(calls_on(&calls, &a()), vec![set_picture(&a(), &day("b.jpg"))]);
}

#[test]
fn customize_at_the_deadline_steps_once() {
    use yaw_core::engine::Message;
    use yaw_core::state::Shown;

    let world = named_world(&pictures(Spread::Same), two_displays());
    let mut engine = start_raw!(world, at("12:00"));
    world.take();

    engine.handle(Message::CustomizeDisplay(b(), Theme::Light), &deadline());
    let calls = world.take();
    assert_eq!(calls_on(&calls, &b()), vec![set_picture(&b(), &day("b.jpg"))]);
    assert_eq!(
        picture_slot(engine.state(), &b(), Theme::Light).and_then(|slot| slot.current),
        Some(Shown {
            item: day("b.jpg"),
            at: deadline().timestamp(),
        })
    );
    assert_eq!(calls_on(&calls, &a()), vec![set_picture(&a(), &day("b.jpg"))]);
}

#[test]
fn customize_while_paused_changes_nothing_until_resume() {
    use yaw_core::engine::Message;
    use yaw_core::manual_control::{Action, PauseKind};

    let world = named_world(&pictures(Spread::Same), two_displays());
    let mut engine = start_raw!(world, at("12:00"));
    engine.handle(
        Message::Control(Action::Pause(PauseKind::UntilResumed)),
        &at("12:00:10"),
    );
    world.take();

    engine.handle(Message::CustomizeDisplay(b(), Theme::Light), &at("12:00:20"));
    assert_eq!(mutations(&world.take()), Vec::<Call>::new());
    assert!(own_light(engine.config(), &b()).is_some(), "B has own Light");
    assert_eq!(
        picture_slot(engine.state(), &b(), Theme::Light),
        Some(shown_since(day("a.jpg"), &at("12:00")))
    );

    engine.handle(Message::Control(Action::Resume), &at("12:00:30"));
    assert_eq!(mutations(&world.take()), Vec::<Call>::new());
}

#[test]
fn customize_while_locked_moves_nothing_at_the_deadline() {
    use yaw_core::engine::Message;
    use yaw_core::state::Shown;

    let world = named_world(&pictures(Spread::Same), two_displays());
    let mut engine = start_raw!(world, at("12:00"));
    engine.handle(Message::Locked, &at("12:00:10"));
    world.take();

    engine.handle(Message::CustomizeDisplay(b(), Theme::Light), &deadline());
    assert_eq!(mutations(&world.take()), Vec::<Call>::new());
    assert_eq!(
        picture_slot(engine.state(), &b(), Theme::Light).and_then(|slot| slot.current),
        Some(Shown {
            item: day("a.jpg"),
            at: at("12:00").timestamp(),
        })
    );
}

#[test]
fn customize_with_a_removed_current_picture_moves_that_display() {
    use yaw_core::engine::Message;
    use yaw_core::state::Shown;

    let world = named_world(&pictures(Spread::Same), two_displays());
    let mut engine = start_raw!(world, at("12:00"));
    world.folder.put(&path(DAY), vec![day("b.jpg")]);
    world.take();

    engine.handle(Message::CustomizeDisplay(b(), Theme::Light), &non_due());
    let calls = world.take();
    assert_eq!(calls_on(&calls, &b()), vec![set_picture(&b(), &day("b.jpg"))]);
    assert_eq!(calls_on(&calls, &a()), Vec::<Call>::new());
    assert_eq!(
        picture_slot(engine.state(), &b(), Theme::Light).and_then(|slot| slot.current),
        Some(Shown {
            item: day("b.jpg"),
            at: non_due().timestamp(),
        })
    );
}

/// Light shared: Day, spread Same; B named OLED with own Light Night.
fn own_night() -> Config {
    set_name(
        set_own(pictures(Spread::Same), &b(), Theme::Light, Some(slides1(NIGHT))),
        &b(),
        OLED,
    )
}

#[test]
fn use_the_settings_above_again_drops_the_own_settings() {
    use yaw_core::engine::Message;

    let world = named_world(&own_night(), two_displays());
    let mut engine = start_raw!(world, at("12:00"));
    world.take();
    engine.handle(Message::UseSharedSettings(b(), Theme::Light), &non_due());
    assert!(world.config_on_disk().displays.is_empty());
    let snapshot = engine.snapshot(&non_due());
    assert_eq!(view(&snapshot, &b()).light.current, snapshot.light.current);
    assert_eq!(snapshot.light.current, picture(&day("a.jpg")));
    assert_eq!(
        calls_on(&world.take(), &b()),
        vec![set_picture(&b(), &day("a.jpg"))]
    );

    let cfg = set_own(own_night(), &b(), Theme::Dark, Some(color_bg(C_NEW)));
    let world = named_world(&cfg, two_displays());
    let mut engine = start_raw!(world, at("12:00"));
    engine.handle(Message::UseSharedSettings(b(), Theme::Light), &non_due());
    assert_eq!(
        world.config_on_disk().displays.get(&b()),
        Some(&DisplaySettings {
            name: Some(OLED.to_string()),
            light: None,
            dark: Some(DisplayTheme {
                background: color_bg(C_NEW),
            }),
        })
    );

    let config = engine.config().clone();
    engine.handle(Message::UseSharedSettings(a(), Theme::Light), &at("12:00:40"));
    assert_eq!(engine.config(), &config, "no own settings: nothing changes");
    assert_eq!(world.config_on_disk(), config);
}

#[test]
fn undo_brings_the_dropped_settings_back_once() {
    use yaw_core::engine::Message;

    let world = named_world(&own_night(), two_displays());
    let mut engine = start_raw!(world, at("12:00"));
    engine.handle(Message::UseSharedSettings(b(), Theme::Light), &non_due());
    assert!(world.config_on_disk().displays.is_empty());

    engine.handle(Message::UndoUseSharedSettings(b(), Theme::Light), &at("12:00:40"));
    let expected = BTreeMap::from([(
        b(),
        DisplaySettings {
            name: Some(OLED.to_string()),
            light: Some(DisplayTheme {
                background: slides1(NIGHT),
            }),
            dark: None,
        },
    )]);
    assert_eq!(world.config_on_disk().displays, expected);

    engine.handle(Message::UndoUseSharedSettings(b(), Theme::Light), &at("12:00:50"));
    assert_eq!(
        world.config_on_disk().displays,
        expected,
        "a second Undo changes nothing"
    );
    assert_eq!(engine.config().displays, expected);
}

#[test]
fn undo_needs_the_same_display_and_theme_and_no_newer_drop() {
    use yaw_core::engine::Message;

    let cfg = set_own(
        set_own(pictures(Spread::Same), &b(), Theme::Light, Some(slides1(NIGHT))),
        &c(),
        Theme::Light,
        Some(color_bg(C_NEW)),
    );
    let world = named_world(&cfg, three_displays());
    let mut engine = start_raw!(world, at("12:00"));

    engine.handle(Message::UseSharedSettings(b(), Theme::Light), &at("12:00:10"));
    let dropped_b = engine.config().clone();
    assert_eq!(own_light(&dropped_b, &b()), None);

    engine.handle(Message::UndoUseSharedSettings(b(), Theme::Dark), &at("12:00:20"));
    assert_eq!(engine.config(), &dropped_b, "another theme");
    engine.handle(Message::UndoUseSharedSettings(c(), Theme::Light), &at("12:00:30"));
    assert_eq!(engine.config(), &dropped_b, "another display");

    engine.handle(Message::UseSharedSettings(c(), Theme::Light), &at("12:00:40"));
    let dropped_c = engine.config().clone();
    assert_eq!(own_light(&dropped_c, &c()), None);
    engine.handle(Message::UndoUseSharedSettings(b(), Theme::Light), &at("12:00:50"));
    assert_eq!(engine.config(), &dropped_c, "a newer drop replaced B's");
    assert_eq!(own_light(engine.config(), &b()), None);

    engine.handle(Message::UndoUseSharedSettings(c(), Theme::Light), &at("12:01:00"));
    assert_eq!(own_light(engine.config(), &c()), Some(color_bg(C_NEW)));
    assert_eq!(own_light(&world.config_on_disk(), &c()), Some(color_bg(C_NEW)));

    // Customize after the drop: Undo doesn't overwrite the customized copy.
    let world = named_world(&cfg, three_displays());
    let mut engine = start_raw!(world, at("12:00"));
    engine.handle(Message::UseSharedSettings(b(), Theme::Light), &at("12:00:10"));
    engine.handle(Message::CustomizeDisplay(b(), Theme::Light), &at("12:00:20"));
    engine.handle(Message::UndoUseSharedSettings(b(), Theme::Light), &at("12:00:30"));
    assert_eq!(own_light(engine.config(), &b()), Some(slides1(DAY)));
    assert_eq!(own_light(&world.config_on_disk(), &b()), Some(slides1(DAY)));
}

#[test]
fn undo_does_not_survive_a_restart() {
    use yaw_core::engine::Message;

    let world = named_world(&own_night(), two_displays());
    let mut engine = start_raw!(world, at("12:00"));
    engine.handle(Message::UseSharedSettings(b(), Theme::Light), &non_due());
    drop(engine);

    let mut engine = start_raw!(world, at("12:00:40"));
    engine.handle(Message::UndoUseSharedSettings(b(), Theme::Light), &at("12:00:50"));
    assert!(engine.config().displays.is_empty());
    assert!(world.config_on_disk().displays.is_empty());
}

#[test]
fn customize_copies_a_shared_span_as_fill() {
    use yaw_core::appearance::Fit;
    use yaw_core::config::Mode;
    use yaw_core::contract::Current;
    use yaw_core::engine::Message;

    let mut slideshow = slides1(DAY);
    slideshow.picture_slideshow.fit = Fit::Span;
    slideshow.picture.fit = Fit::Center;
    let mut single = slides1(DAY);
    single.mode = Mode::Single;
    single.picture.path = Some(day("a.jpg"));
    single.picture.fit = Fit::Span;
    let mut colors = colors1(&[C_LIGHT, C_NEW, C_OTHER]);
    colors.picture.fit = Fit::Span;
    colors.picture_slideshow.fit = Fit::Span;
    // (label, shared Light, B's own (slideshow fit, single picture fit) after Customize)
    for (label, shared, own_fits) in [
        ("slideshow", slideshow, (Fit::Fill, Fit::Center)),
        ("single", single, (SLIDE_FIT, Fit::Fill)),
        ("colors", colors, (Fit::Fill, Fit::Fill)),
    ] {
        let cfg = set_bg(colors_config(), Theme::Light, shared.clone());
        let world = named_world(&cfg, two_displays());
        let mut engine = start_raw!(world, at("12:00"));
        world.take();

        engine.handle(Message::CustomizeDisplay(b(), Theme::Light), &non_due());
        let calls = mutations(&world.take());
        let on_disk = world.config_on_disk();
        let own = own_light(&on_disk, &b()).unwrap();
        assert_eq!(
            (own.picture_slideshow.fit, own.picture.fit),
            own_fits,
            "{label}: B's own fits (slideshow, single)"
        );
        let mut expected = shared.clone();
        expected.picture_slideshow.fit = own_fits.0;
        expected.picture.fit = own_fits.1;
        assert_eq!(own, expected, "{label}: the shared settings with Span as Fill");
        assert_eq!(on_disk.light, cfg.light, "{label}: shared Light keeps its Span");
        assert_eq!(on_disk.dark, cfg.dark, "{label}: shared Dark unchanged");

        if label == "slideshow" {
            // The desktop gets what it got before this fix: Span stops, both displays show Fill.
            assert_eq!(
                calls,
                vec![
                    Call::SetFit(Fit::Fill),
                    Call::SetColor(SLIDE_FILL),
                    Call::SetPicture {
                        display: a(),
                        picture: day("a.jpg"),
                    },
                    Call::SetPicture {
                        display: b(),
                        picture: day("a.jpg"),
                    },
                ],
                "{label}: calls"
            );
            let snapshot = engine.snapshot(&non_due());
            let shown = |fit| Current::Picture {
                path: day("a.jpg"),
                fit,
                fill: SLIDE_FILL,
            };
            assert_eq!(
                view(&snapshot, &b()).light.current,
                shown(Fit::Fill),
                "{label}: B"
            );
            assert_eq!(
                view(&snapshot, &a()).light.current,
                shown(Fit::Span),
                "{label}: A"
            );
        }
    }
}
