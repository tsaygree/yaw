#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Span at a step (DESIGN.md §5.3): while Span works, a shared slideshow's step, Next, a start, the
//! Fit change to Span and a shared single Span picture set no picture one display at a time. Windows
//! doesn't span a picture set per display; each display then shows it on its own. After the one call
//! the engine sets Span again. Every display still shows the one picture, and its last-applied value is
//! the Span look.
//!
//! The engine runs on the world's FakeWallpaper itself, so the fake's own one-call picture is used.
//! The engine is imported inside each test (its macros too). All data is synthetic.

#[macro_use]
mod engine_support;

use std::collections::BTreeMap;
use std::path::Path;

use engine_support::*;
use yaw_core::appearance::{Color, Fit, Theme};
use yaw_core::config::{Background, Config, Spread};
use yaw_core::fakes::Call;
use yaw_core::state::State;

/// `start!` on the world's FakeWallpaper itself, so the fake's own `set_picture_everywhere` is used.
macro_rules! start_on_fake {
    ($world:expr, $now:expr) => {{
        use yaw_core::engine::{Capabilities, Engine, Platform};
        Engine::start(
            Platform {
                theme: $world.theme.clone(),
                wallpaper: $world.wallpaper.fake.clone(),
                folder: $world.folder.clone(),
                store: $world.store.clone(),
                autostart: Box::new(yaw_core::fakes::FakeAutostart::new()),
            },
            $world.random.clone(),
            Capabilities {
                hdr: $world.hdr,
                ..Capabilities::default()
            },
            &$now,
        )
    }};
}

/// The Day slideshow with fit Span.
fn span_slides() -> Background {
    let mut background = slides_bg(DAY);
    background.picture_slideshow.fit = Fit::Span;
    background
}

/// The Span slideshow as Light, one picture for every display (spread Same).
fn span_same() -> Config {
    set_spread(
        set_bg(config(), Theme::Light, span_slides()),
        Theme::Light,
        Spread::Same,
        Spread::Same,
    )
}

/// The Span slideshow as Light with the default spread (Different).
fn span_different() -> Config {
    set_bg(config(), Theme::Light, span_slides())
}

/// A and B show `picture`, both last applied as the Span look, nothing unfinished.
fn spanned(world: &World, state: &State, picture: &Path, fill: Color) {
    assert_eq!(
        world.desktop().pictures,
        BTreeMap::from([
            (a(), Some(picture.to_path_buf())),
            (b(), Some(picture.to_path_buf()))
        ]),
        "both displays show the picture"
    );
    let span = Some(applied_picture(picture, Fit::Span, fill));
    assert_eq!(last_of(state, &a()), span, "A's last-applied value");
    assert_eq!(last_of(state, &b()), span, "B's last-applied value");
    assert!(
        state.last_applied.unfinished.is_empty(),
        "nothing unfinished: {:?}",
        state.last_applied.unfinished
    );
}

/// The checks of one message under Span, in this order: no per-display picture, the fit and color
/// before it and Span again after it, both displays spanned.
fn one_picture(world: &World, state: &State, calls: &[Call], picture: &Path, fill: Color) {
    assert_eq!(
        set_pictures_of(calls),
        Vec::<Call>::new(),
        "under Span no picture is set one display at a time"
    );
    assert_eq!(
        mutations(calls),
        vec![
            Call::SetFit(Fit::Span),
            Call::SetColor(fill),
            Call::SetFit(Fit::Span)
        ]
    );
    spanned(world, state, picture, fill);
}

/// A start, then a timer step and Next under the Span slideshow of `cfg`.
fn steps_under_span(cfg: &Config) {
    use yaw_core::engine::Message;

    let world = World::new(Some(cfg), Some(&State::default()), two_displays());
    let mut engine = start_on_fake!(world, at("12:00"));
    world.take();

    engine.handle(Message::Tick, &at("12:05"));
    let calls = world.take();
    one_picture(&world, engine.state(), &calls, &day("b.jpg"), SLIDE_FILL);

    engine.handle(Message::NextBackground, &at("12:06"));
    let calls = world.take();
    one_picture(&world, engine.state(), &calls, &day("a.jpg"), SLIDE_FILL);
}

#[test]
fn a_step_under_span_sets_no_picture_per_display() {
    steps_under_span(&span_same());
}

#[test]
fn a_step_under_span_with_different_pictures_sets_no_picture_per_display() {
    steps_under_span(&span_different());
}

#[test]
fn the_fit_change_to_span_sets_no_picture_per_display() {
    use yaw_core::engine::Message;

    let cfg = set_spread(
        set_bg(config(), Theme::Light, slides_bg(DAY)),
        Theme::Light,
        Spread::Same,
        Spread::Same,
    );
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    let mut engine = start_on_fake!(world, at("12:00"));
    world.take();

    let mut changed = engine.config().clone();
    changed.light.background.picture_slideshow.fit = Fit::Span;
    engine.handle(Message::Settings(changed), &at("12:01"));
    let calls = world.take();
    one_picture(&world, engine.state(), &calls, &day("a.jpg"), SLIDE_FILL);
}

#[test]
fn a_start_under_span_sets_no_picture_per_display() {
    let world = World::new(Some(&span_same()), Some(&State::default()), two_displays());
    let engine = start_on_fake!(world, at("12:00"));
    let calls = world.take();
    one_picture(&world, engine.state(), &calls, &day("a.jpg"), SLIDE_FILL);
}

#[test]
fn a_shared_span_picture_sets_no_picture_per_display() {
    let mut background = picture_bg(P);
    background.picture.fit = Fit::Span;
    let cfg = set_bg(config(), Theme::Light, background);
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    let engine = start_on_fake!(world, at("12:00"));
    let calls = world.take();
    one_picture(&world, engine.state(), &calls, &path(P), PIC_FILL);
}
