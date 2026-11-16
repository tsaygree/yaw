#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! The engine and the pictures YAW's settings can show (DESIGN.md §5.4): once a snapshot of the
//! user's own background exists, either theme's picture and any file inside either theme's
//! slideshow folder on screen count as YAW's and are never saved as the user's. A YAW slideshow
//! picture left on another virtual desktop doesn't replace the saved background, and the paths of
//! a settings change count on the same takeover.
//!
//! The engine is imported inside each test (its macros too). All data is synthetic.

#[macro_use]
mod engine_support;

use std::collections::BTreeMap;
use std::path::PathBuf;

use engine_support::*;
use yaw_core::appearance::{Fit, Theme};
use yaw_core::config::Config;
use yaw_core::state::{AppliedBackground, OwnBackground, State};

const MOON: &str = "C:/Users/you/Pictures/Moon/moon.jpg";
const SIBLING: &str = "C:/Users/you/Pictures/Day2/x.jpg";
const NEW_FOLDER: &str = "C:/Users/you/Pictures/New";
const NEW_PICTURE: &str = "C:/Users/you/Pictures/New/q.jpg";

/// A saved snapshot (the original desktop), Light last applied, and A last showing `C_OTHER`.
fn seeded_state() -> State {
    let mut state = State {
        own_background: Some(original_desktop()),
        ..State::default()
    };
    state.last_applied.theme = Some(Theme::Light);
    state
        .last_applied
        .backgrounds
        .insert(a(), AppliedBackground::Color { value: C_OTHER });
    state
}

/// Display A showing `shown`, with a fit and color only the user sets.
fn user_screen(shown: PathBuf) -> OwnBackground {
    OwnBackground {
        pictures: BTreeMap::from([(a(), Some(shown))]),
        fit: Fit::Tile,
        color: C_NEW,
        rotation: None,
    }
}

/// Whether the desktop shows C_LIGHT (A has no picture and the color is C_LIGHT).
fn shows_light_color(world: &World) -> bool {
    let desktop = world.desktop();
    desktop.pictures.get(&a()) == Some(&None) && desktop.color == C_LIGHT
}

#[test]
fn a_leftover_slideshow_picture_is_not_saved() {
    use yaw_core::engine::Message;

    let cfg = set_bg(config(), Theme::Light, slides_bg(DAY));
    let world = World::with(&cfg);

    let mut engine = start!(world, at("12:00"));
    assert_eq!(world.desktop().pictures[&a()], Some(day("a.jpg")));
    assert_eq!(
        world.state_on_disk().own_background,
        Some(original_desktop()),
        "first snapshot"
    );

    engine.handle(Message::Tick, &at("12:05"));
    assert_eq!(world.desktop().pictures[&a()], Some(day("b.jpg")));

    // The virtual-desktop leftover: an earlier slideshow picture is on screen again.
    let mut leftover = world.desktop();
    leftover.pictures.insert(a(), Some(day("a.jpg")));
    world.set_desktop(leftover);

    engine.handle(Message::Tick, &at("12:10"));
    assert_eq!(world.desktop().pictures[&a()], Some(day("a.jpg")));
    assert_eq!(
        world.state_on_disk().own_background,
        Some(original_desktop()),
        "after the step"
    );

    engine.handle(Message::Tick, &at("17:00"));
    assert_eq!(world.desktop(), original_desktop(), "restored at 17:00");
}

#[test]
fn both_themes_sources_are_never_saved() {
    let mut cfg = set_bg(config(), Theme::Light, color_bg(C_LIGHT));
    cfg.light.background.picture.path = Some(path(P));
    cfg.light.background.picture_slideshow.folder = Some(path(DAY));
    cfg.dark.background.picture.path = Some(path(MOON));
    cfg.dark.background.picture_slideshow.folder = Some(path(NIGHT));

    let mut failures = Vec::new();
    for (label, shown, saved_as_user) in [
        ("light picture", path(P), false),
        ("light folder", day("a.jpg"), false),
        ("light subfolder", day("sub/deeper/x.jpg"), false),
        ("dark picture", path(MOON), false),
        ("dark folder", night("c.jpg"), false),
        ("sibling folder", path(SIBLING), true),
        ("user picture", path(U2), true),
    ] {
        let screen = user_screen(shown);
        let world = World::seeded(&cfg, &seeded_state(), screen.clone());
        let _engine = start!(world, at("09:00"));

        let expected = if saved_as_user { screen } else { original_desktop() };
        let got = world.state_on_disk().own_background;
        if got != Some(expected) {
            failures.push(format!("{label}: saved {got:?}"));
        }
        if !shows_light_color(&world) {
            failures.push(format!(
                "{label}: C_LIGHT not applied, desktop {:?}",
                world.desktop()
            ));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn settings_paths_count_on_the_same_takeover() {
    use yaw_core::engine::Message;

    let mut failures = Vec::new();
    for label in ["picture", "folder"] {
        let start = set_bg(config(), Theme::Light, color_bg(C_OTHER));
        let world = World::seeded(&start, &seeded_state(), user_screen(path(NEW_PICTURE)));
        let mut engine = start!(world, at("09:00"));
        assert_eq!(
            world.state_on_disk().own_background,
            Some(original_desktop()),
            "{label}: start"
        );

        let mut next: Config = set_bg(config(), Theme::Light, color_bg(C_LIGHT));
        if label == "picture" {
            next.light.background.picture.path = Some(path(NEW_PICTURE));
        } else {
            next.light.background.picture_slideshow.folder = Some(path(NEW_FOLDER));
        }
        engine.handle(Message::Settings(next), &at("09:01"));

        if !shows_light_color(&world) {
            failures.push(format!(
                "{label}: C_LIGHT not applied, desktop {:?}",
                world.desktop()
            ));
        }
        let got = world.state_on_disk().own_background;
        if got != Some(original_desktop()) {
            failures.push(format!("{label}: saved {got:?}"));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
