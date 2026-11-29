#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Span in the engine (DESIGN.md §5.3): a shared Span slideshow shows one picture across every
//! display while no connected display has own settings for the theme, and shows as Fill beside own
//! settings. While a display is held and Windows' fit is Span (the barrier), nothing is drawn: new
//! pictures are set natively with the actual look, look-only changes, colors that aren't Windows'
//! own and fallbacks wait, restores stay native, and nothing is set while a display without a picture
//! would show the Span picture. Without a held display, Span is left before anything drawn is set.
//!
//! These tests run on TestWallpaper, whose provided set_picture_everywhere sets each display in turn,
//! so a Span picture shows here as one SetPicture per display, followed by Span again;
//! engine_span_step.rs and engine_span_everywhere.rs check the one call on FakeWallpaper.
//!
//! The engine is imported inside each test (its macros too). All data is synthetic; the fake drawing
//! writes nothing.

#[macro_use]
mod engine_support;
mod drawn_support;

use std::path::{Path, PathBuf};

use drawn_support::*;
use engine_support::*;
use yaw_core::appearance::{Color, Fit, Theme};
use yaw_core::config::{Background, Config, Spread};
use yaw_core::fakes::{Call, Op};
use yaw_core::interfaces::{Failure, FailureCause};
use yaw_core::problems::Problem;
use yaw_core::state::{AppliedBackground, DisplayKey, OwnBackground, State};

/// A display's own picture look, distinct from every shared look.
const A_FIT: Fit = Fit::Tile;
const A_FILL: Color = Color::rgb(0x50, 0x51, 0x52);
/// Night/c.jpg.
const X: &str = "C:/Users/you/Pictures/Night/c.jpg";
const MISSING: &str = "C:/Users/you/Pictures/Missing";
const SKY: &str = "C:/Users/you/Pictures/Single/sky.jxr";

fn q() -> PathBuf {
    night("c.jpg")
}

fn lasting(cause: FailureCause) -> Failure {
    Failure::lasting(cause)
}

fn missing(name: &str) -> PathBuf {
    path(&format!("{MISSING}/{name}"))
}

/// A single picture with A's own look.
fn own_picture(picture: &str) -> Background {
    let mut background = picture_bg(picture);
    background.picture.fit = A_FIT;
    background.picture.fill = A_FILL;
    background
}

/// A single picture with its own fit and fill.
fn picture_look(picture: &str, fit: Fit, fill: Color) -> Background {
    let mut background = picture_bg(picture);
    background.picture.fit = fit;
    background.picture.fill = fill;
    background
}

/// The Day slideshow with fit Span.
fn span_slides() -> Background {
    let mut background = slides_bg(DAY);
    background.picture_slideshow.fit = Fit::Span;
    background
}

/// Displays A (U) and B (U2) under Windows' Span fit.
fn span_desktop() -> OwnBackground {
    desktop_of(&[(a(), Some(U)), (b(), Some(U2))], Fit::Span, ORIG_COLOR)
}

/// Shared Light `shared` and these own Light settings.
fn cfg_of(shared: Background, own: &[(DisplayKey, Background)]) -> Config {
    own.iter().fold(
        set_bg(config(), Theme::Light, shared),
        |config, (display, background)| set_own(config, display, Theme::Light, Some(background.clone())),
    )
}

/// B held: the shared slideshow's folder is missing; A has `own`.
fn b_held(own: Background) -> Config {
    cfg_of(slides_bg(MISSING), &[(a(), own)])
}

/// The snapshot two_displays, theme Light, and these last-applied values.
fn state_with(last: &[(DisplayKey, AppliedBackground)]) -> State {
    let mut state = State {
        own_background: Some(two_displays()),
        ..State::default()
    };
    state.last_applied.theme = Some(Theme::Light);
    for (display, value) in last {
        state
            .last_applied
            .backgrounds
            .insert(display.clone(), value.clone());
    }
    state
}

fn unfinished(state: &State, display: &DisplayKey) -> bool {
    state.last_applied.unfinished.contains(display)
}

fn own_a() -> yaw_core::problems::BackgroundSetting {
    own_setting(&a(), Theme::Light)
}

#[test]
fn span_shows_one_picture_on_every_display() {
    use yaw_core::engine::Message;

    let cfg = set_bg(config(), Theme::Light, span_slides());
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    let mut engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(Fit::Span),
            Call::SetColor(SLIDE_FILL),
            set_picture(&a(), &day("a.jpg")),
            set_picture(&b(), &day("a.jpg")),
            Call::SetFit(Fit::Span),
        ]
    );
    assert_eq!(draws(&calls), Vec::<Call>::new());
    assert!(engine.state().slideshows.displays.is_empty());
    assert_eq!(
        shared_slot(engine.state(), Theme::Light).picture,
        shown_since(day("a.jpg"), &at("12:00"))
    );

    engine.handle(Message::NextBackground, &at("12:01"));
    let calls = world.take();
    assert_eq!(
        set_pictures_of(&calls),
        vec![set_picture(&a(), &day("b.jpg")), set_picture(&b(), &day("b.jpg")),]
    );
}

#[test]
fn span_shows_as_fill_beside_own_settings() {
    use yaw_core::engine::Message;

    let cfg = cfg_of(span_slides(), &[(a(), color_bg(C_NEW))]);
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    let mut engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(
        draws(&calls),
        vec![draw(&a(), drawn_color(C_NEW), Some(Path::new(U)))]
    );
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(Fit::Fill),
            set_picture(&a(), &slot_a(&a())),
            Call::SetColor(SLIDE_FILL),
            set_picture(&b(), &day("a.jpg")),
        ]
    );
    assert_eq!(
        last_of(engine.state(), &b()),
        Some(applied_picture(&day("a.jpg"), Fit::Fill, SLIDE_FILL))
    );
    assert_eq!(
        engine.config().light.background.picture_slideshow.fit,
        Fit::Span,
        "the configuration keeps Span"
    );

    let removed = set_own(engine.config().clone(), &a(), Theme::Light, None);
    engine.handle(Message::Settings(removed), &at("12:01"));
    let calls = world.take();
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(Fit::Span),
            Call::SetColor(SLIDE_FILL),
            set_picture(&a(), &day("a.jpg")),
            set_picture(&b(), &day("a.jpg")),
            Call::SetFit(Fit::Span),
        ]
    );
    assert_eq!(draws(&calls), Vec::<Call>::new());
    let span = applied_picture(&day("a.jpg"), Fit::Span, SLIDE_FILL);
    assert_eq!(last_of(engine.state(), &a()), Some(span.clone()));
    assert_eq!(last_of(engine.state(), &b()), Some(span));

    // An own Span picture shows as Fill too.
    let cfg = cfg_of(picture_bg(P), &[(a(), picture_look(X, Fit::Span, C_OTHER))]);
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    let engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(
        draws(&calls),
        vec![draw(
            &a(),
            drawn_picture(Path::new(X), Fit::Fill, C_OTHER),
            Some(Path::new(U))
        )]
    );
    assert_eq!(
        last_of(engine.state(), &a()),
        Some(applied_picture(&path(X), Fit::Fill, C_OTHER))
    );
}

#[test]
fn span_follows_the_connected_displays() {
    use yaw_core::engine::Message;

    let cfg = set_own(
        set_spread(
            set_bg(config(), Theme::Light, span_slides()),
            Theme::Light,
            Spread::Same,
            Spread::Same,
        ),
        &c(),
        Theme::Light,
        Some(color_bg(C_NEW)),
    );
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    let mut engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(Fit::Span),
            Call::SetColor(SLIDE_FILL),
            set_picture(&a(), &day("a.jpg")),
            set_picture(&b(), &day("a.jpg")),
            Call::SetFit(Fit::Span),
        ]
    );

    // C connects with its own settings: Span shows as Fill.
    let mut desktop = world.desktop();
    desktop.pictures.insert(c(), Some(path(U3)));
    world.set_desktop(desktop.clone());
    engine.handle(Message::DisplaysChanged, &at("12:01"));
    let calls = world.take();
    assert_eq!(
        draws(&calls),
        vec![draw(&c(), drawn_color(C_NEW), Some(Path::new(U3)))]
    );
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(Fit::Fill),
            set_picture(&c(), &slot_a(&c())),
            Call::SetColor(SLIDE_FILL),
            set_picture(&a(), &day("a.jpg")),
            set_picture(&b(), &day("a.jpg")),
        ]
    );
    assert_eq!(
        last_of(engine.state(), &a()),
        Some(applied_picture(&day("a.jpg"), Fit::Fill, SLIDE_FILL))
    );

    // C disconnects: Span works again.
    desktop.pictures.remove(&c());
    world.set_desktop(desktop);
    engine.handle(Message::DisplaysChanged, &at("12:02"));
    let calls = world.take();
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(Fit::Span),
            Call::SetColor(SLIDE_FILL),
            set_picture(&a(), &day("a.jpg")),
            set_picture(&b(), &day("a.jpg")),
            Call::SetFit(Fit::Span),
        ]
    );
    assert_eq!(draws(&calls), Vec::<Call>::new());
}

#[test]
fn barrier_sets_a_new_picture_with_the_actual_look() {
    use yaw_core::engine::Message;

    let world = World::new(
        Some(&b_held(picture_bg(X))),
        Some(&State::default()),
        span_desktop(),
    );
    let mut engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(mutations(&calls), vec![set_picture(&a(), &path(X))]);
    assert_eq!(draws(&calls), Vec::<Call>::new());
    assert_eq!(
        last_of(engine.state(), &a()),
        Some(applied_picture(&path(X), Fit::Span, ORIG_COLOR))
    );

    world.folder.put(&path(MISSING), vec![missing("x.jpg")]);
    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_eq!(
        draws(&calls),
        vec![draw(
            &a(),
            drawn_picture(Path::new(X), PIC_FIT, PIC_FILL),
            Some(Path::new(X))
        )]
    );
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(SLIDE_FIT),
            Call::SetColor(SLIDE_FILL),
            set_picture(&a(), &slot_a(&a())),
            set_picture(&b(), &missing("x.jpg")),
        ]
    );
    assert_eq!(
        last_of(engine.state(), &a()),
        Some(applied_picture(&path(X), PIC_FIT, PIC_FILL))
    );
}

#[test]
fn barrier_keeps_hdr_native() {
    let mut world = World::new(
        Some(&b_held(picture_look(SKY, Fit::Fill, Color::WHITE))),
        Some(&State::default()),
        span_desktop(),
    );
    world.hdr = true;
    world.folder.put(&path(SINGLE), vec![path(P), path(SKY)]);
    let engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(mutations(&calls), vec![set_picture(&a(), &path(SKY))]);
    assert_eq!(draws(&calls), Vec::<Call>::new());
    assert_eq!(
        last_of(engine.state(), &a()),
        Some(applied_picture(&path(SKY), Fit::Span, ORIG_COLOR))
    );
}

#[test]
fn barrier_defers_a_look_only_change() {
    let applied = applied_picture(&path(X), PIC_FIT, PIC_FILL);
    let state = state_with(&[(a(), applied.clone())]);
    let screen = desktop_of(&[(a(), Some(X)), (b(), Some(U2))], Fit::Span, ORIG_COLOR);
    let world = World::seeded(&b_held(own_picture(X)), &state, screen);
    let engine = start!(world, at("12:00"));
    let calls = world.calls();
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(draws(&calls), Vec::<Call>::new());
    assert_eq!(world.state_writes(), Vec::new());
    assert_eq!(last_of(engine.state(), &a()), Some(applied));
    assert!(!unfinished(engine.state(), &a()));
}

#[test]
fn barrier_colors_clear_only_when_already_shown() {
    let state = state_with(&[(a(), applied_color(C_OTHER)), (b(), applied_color(C_NEW))]);
    let cfg = b_held(color_bg(C_NEW));

    // (i) Windows already shows A's color.
    let world = World::seeded(
        &cfg,
        &state,
        desktop_of(&[(a(), None), (b(), None)], Fit::Span, C_NEW),
    );
    let engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(mutations(&calls), vec![clear_picture(&a())], "(i)");
    assert_eq!(draws(&calls), Vec::<Call>::new(), "(i)");
    assert_eq!(last_of(engine.state(), &a()), Some(applied_color(C_NEW)));

    // (ii) It doesn't: A waits.
    let world = World::seeded(
        &cfg,
        &state,
        desktop_of(&[(a(), None), (b(), None)], Fit::Span, ORIG_COLOR),
    );
    let engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(mutations(&calls), Vec::<Call>::new(), "(ii)");
    assert_eq!(last_of(engine.state(), &a()), Some(applied_color(C_OTHER)));
    assert!(!unfinished(engine.state(), &a()));
}

#[test]
fn barrier_restores_own_pictures_natively() {
    let state = state_with(&[(a(), applied_picture(&path(P), PIC_FIT, PIC_FILL))]);
    let screen = desktop_of(&[(a(), Some(P)), (b(), Some(U2))], Fit::Span, ORIG_COLOR);
    let world = World::seeded(&b_held(own_bg()), &state, screen);
    let engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(mutations(&calls), vec![set_picture(&a(), &path(U))]);
    assert_eq!(draws(&calls), Vec::<Call>::new());
    assert_eq!(last_of(engine.state(), &a()), Some(AppliedBackground::Own));
}

#[test]
fn barrier_keeps_an_own_fallback_pending() {
    use yaw_core::engine::Message;

    let state = state_with(&[(a(), applied_picture(&path(P), PIC_FIT, PIC_FILL))]);
    let screen = desktop_of(&[(a(), Some(P)), (b(), Some(U2))], Fit::Span, ORIG_COLOR);
    let world = World::seeded(&b_held(own_bg()), &state, screen);
    world.folder.set_exists(&path(U), Some(false));
    let mut engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert!(unfinished(engine.state(), &a()), "A waits");
    assert_eq!(last_of(engine.state(), &a()), None);
    assert!(!engine.state().last_applied.own_missing.contains_key(&a()));
    assert!(
        shown!(engine).contains(&Problem::OwnPictureMissing(own_a())),
        "{:?}",
        shown!(engine)
    );

    world.folder.put(&path(MISSING), vec![missing("x.jpg")]);
    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_eq!(
        draws(&calls),
        vec![draw(&a(), drawn_color(ORIG_COLOR), Some(Path::new(P)))]
    );
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(SLIDE_FIT),
            set_picture(&a(), &slot_a(&a())),
            Call::SetColor(SLIDE_FILL),
            set_picture(&b(), &missing("x.jpg")),
        ]
    );
    assert_eq!(
        engine.state().last_applied.own_missing.get(&a()),
        Some(&yaw_core::state::OwnFallback {
            picture: path(U),
            color: ORIG_COLOR,
        })
    );
    assert!(unfinished(engine.state(), &a()));
}

#[test]
fn barrier_waits_for_a_display_without_a_picture() {
    let saved = desktop_of(&[(a(), Some(U)), (b(), None)], ORIG_FIT, ORIG_COLOR);
    let applied = applied_picture(&q(), PIC_FIT, PIC_FILL);
    let mut state = state_with(&[(a(), applied.clone())]);
    state.own_background = Some(saved);
    let q_str = q().to_string_lossy().into_owned();
    let screen = desktop_of(&[(a(), Some(&q_str)), (b(), None)], Fit::Span, ORIG_COLOR);
    let world = World::seeded(&b_held(picture_bg(X)), &state, screen);
    let engine = start!(world, at("12:00"));
    let calls = world.calls();
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(draws(&calls), Vec::<Call>::new());
    assert_eq!(world.state_writes(), Vec::new());
    assert_eq!(last_of(engine.state(), &a()), Some(applied));
    assert!(!unfinished(engine.state(), &a()));
}

#[test]
fn barrier_keeps_discovered_targets_as_candidates() {
    use yaw_core::engine::Message;

    let state = state_with(&[(a(), applied_picture(&path(X), A_FIT, A_FILL))]);
    let drawn = slot_a(&a()).to_string_lossy().into_owned();
    let screen = desktop_of(&[(a(), Some(&drawn)), (b(), Some(U2))], Fit::Span, ORIG_COLOR);
    let world = World::seeded(&b_held(own_picture(X)), &state, screen);
    let mut engine = start!(world, at("12:00"));
    world.take();

    engine.handle(Message::DisplaysChanged, &at("12:01"));
    let calls = world.calls();
    assert_eq!(draws(&calls), Vec::<Call>::new());
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(world.state_writes(), Vec::new());
    world.take();

    world.folder.put(&path(MISSING), vec![missing("x.jpg")]);
    engine.handle(Message::Tick, &at("12:02"));
    let calls = world.take();
    assert_eq!(
        draws(&calls),
        vec![draw(
            &a(),
            drawn_picture(Path::new(X), A_FIT, A_FILL),
            Some(&slot_a(&a()))
        )]
    );
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(SLIDE_FIT),
            Call::SetColor(SLIDE_FILL),
            set_picture(&a(), &slot_b(&a())),
            set_picture(&b(), &missing("x.jpg")),
        ]
    );
}

#[test]
fn span_without_held_leaves_span_before_drawn_outputs() {
    let cfg = cfg_of(color_bg(C_LIGHT), &[(a(), color_bg(C_NEW))]);
    let expected_draws = vec![
        draw(&a(), drawn_color(C_NEW), Some(Path::new(U))),
        draw(&b(), drawn_color(C_LIGHT), Some(Path::new(U2))),
    ];
    let world = World::new(Some(&cfg), Some(&State::default()), span_desktop());
    let _engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(draws(&calls), expected_draws);
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(Fit::Fill),
            set_picture(&a(), &slot_a(&a())),
            set_picture(&b(), &slot_a(&b())),
        ]
    );

    // SetFit fails: nothing drawn is set under Span.
    let world = World::new(Some(&cfg), Some(&State::default()), span_desktop());
    world.fail(Op::SetFit, lasting(FailureCause::Other));
    let engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(mutations(&calls), vec![Call::SetFit(Fit::Fill)]);
    assert_eq!(draws(&calls), expected_draws);
    assert!(unfinished(engine.state(), &a()));
    assert!(unfinished(engine.state(), &b()));
    assert!(
        shown!(engine).contains(&Problem::WallpaperNotApplied(own_a())),
        "{:?}",
        shown!(engine)
    );
    assert!(
        shown!(engine).contains(&Problem::WallpaperNotApplied(light())),
        "{:?}",
        shown!(engine)
    );
}
