#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Redraws after display changes (DESIGN.md §5.3): a drawn display is redrawn, at its new size, after
//! every display change, but not after a restart; a display that returns showing its drawn file is
//! redrawn, one showing the user's picture is left alone; a failed reading is retried quietly; a held
//! drawn display is redrawn once it is a target again; "Don't change" and unrelated messages never
//! read for a redraw.
//!
//! The engine is imported inside each test (its macros too). All data is synthetic; the fake drawing
//! writes nothing.

#[macro_use]
mod engine_support;
mod drawn_support;

use std::collections::BTreeSet;
use std::path::Path;

use drawn_support::*;
use engine_support::*;
use yaw_core::appearance::{Color, Fit, Theme};
use yaw_core::config::{Background, Config};
use yaw_core::fakes::{Call, Op};
use yaw_core::interfaces::{Failure, FailureCause, PictureFormat};
use yaw_core::problems::Check;
use yaw_core::state::{AppliedBackground, DisplayKey, State};

/// A display's own picture look, distinct from every shared look.
const A_FIT: Fit = Fit::Tile;
const A_FILL: Color = Color::rgb(0x50, 0x51, 0x52);
/// Night/c.jpg.
const X: &str = "C:/Users/you/Pictures/Night/c.jpg";

fn short() -> Failure {
    Failure::short_lived(FailureCause::Other)
}

/// A single picture with A's own look.
fn own_picture(picture: &str) -> Background {
    let mut background = picture_bg(picture);
    background.picture.fit = A_FIT;
    background.picture.fill = A_FILL;
    background
}

/// Shared Light `shared` and these own Light settings.
fn cfg_of(shared: Background, own: &[(DisplayKey, Background)]) -> Config {
    own.iter().fold(
        set_bg(config(), Theme::Light, shared),
        |config, (display, background)| set_own(config, display, Theme::Light, Some(background.clone())),
    )
}

fn x_drawn() -> yaw_core::interfaces::Drawn {
    drawn_picture(Path::new(X), A_FIT, A_FILL)
}

/// Two displays; shared P, A's own X with A's look; started (A shows its first drawn file); taken.
fn default_setup() -> World {
    let cfg = cfg_of(picture_bg(P), &[(a(), own_picture(X))]);
    World::new(Some(&cfg), Some(&State::default()), two_displays())
}

fn d_night() -> String {
    format!("{NIGHT}/d.jpg")
}

#[test]
fn display_change_redraws_but_restart_does_not() {
    use yaw_core::engine::Message;

    let world = default_setup();
    let engine = start!(world, at("12:00"));
    assert_eq!(world.desktop().pictures.get(&a()), Some(&Some(slot_a(&a()))));
    let a_last = last_of(engine.state(), &a());
    drop(engine);
    world.take();

    let mut engine = start!(world, at("12:01"));
    let calls = world.calls();
    assert_eq!(count_op(&calls, Op::Current), 0, "a restart reads nothing");
    assert_eq!(draws(&calls), Vec::<Call>::new());
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(world.state_writes(), Vec::new());
    world.take();

    engine.handle(Message::DisplaysChanged, &at("12:02"));
    let calls = world.calls();
    assert_eq!(count_op(&calls, Op::Current), 1);
    assert_eq!(draws(&calls), vec![draw(&a(), x_drawn(), Some(&slot_a(&a())))]);
    assert_eq!(mutations(&calls), vec![set_picture(&a(), &slot_b(&a()))]);
    let first = first_mutation(&calls).unwrap();
    let (_, before) = world
        .state_writes()
        .into_iter()
        .rfind(|(index, _)| *index < first)
        .expect("a state write before the redraw");
    assert_eq!(before.last_applied.unfinished, BTreeSet::from([a()]));
    assert_eq!(last_of(engine.state(), &a()), a_last, "the same value");
    assert!(engine.state().last_applied.unfinished.is_empty());
    world.take();

    engine.handle(Message::Tick, &at("12:03"));
    let calls = world.take();
    assert_eq!(count_op(&calls, Op::Current), 0);
    assert_eq!(draws(&calls), Vec::<Call>::new());
    assert_eq!(mutations(&calls), Vec::<Call>::new());

    engine.handle(Message::DisplaysChanged, &at("12:04"));
    let calls = world.take();
    assert_eq!(draws(&calls), vec![draw(&a(), x_drawn(), Some(&slot_b(&a())))]);
    assert_eq!(mutations(&calls), vec![set_picture(&a(), &slot_a(&a()))]);
}

#[test]
fn returning_display_is_redrawn_after_a_reading_without_it() {
    use yaw_core::engine::Message;

    for user in [false, true] {
        let world = default_setup();
        let mut engine = start!(world, at("12:00"));
        world.take();

        let mut desktop = world.desktop();
        desktop.pictures.remove(&a());
        world.set_desktop(desktop);
        engine.handle(Message::DisplaysChanged, &at("12:01"));
        let calls = world.take();
        assert_eq!(draws(&calls), Vec::<Call>::new(), "user {user}: A is away");
        assert_eq!(mutations(&calls), Vec::<Call>::new(), "user {user}");

        let edited = set_bg(engine.config().clone(), Theme::Light, picture_bg(&d_night()));
        engine.handle(Message::Settings(edited), &at("12:02"));
        let calls = world.take();
        assert_eq!(
            mutations(&calls),
            vec![
                Call::SetFit(PIC_FIT),
                Call::SetColor(PIC_FILL),
                set_picture(&b(), &night("d.jpg")),
            ],
            "user {user}"
        );
        assert_eq!(draws(&calls), Vec::<Call>::new(), "user {user}");

        let mut desktop = world.desktop();
        let back = if user { path(U) } else { slot_a(&a()) };
        desktop.pictures.insert(a(), Some(back));
        world.set_desktop(desktop);
        engine.handle(Message::DisplaysChanged, &at("12:03"));
        let calls = world.take();
        if user {
            assert_eq!(draws(&calls), Vec::<Call>::new(), "the user's picture stays");
            assert_eq!(calls_on(&calls, &a()), Vec::<Call>::new());
        } else {
            assert_eq!(draws(&calls), vec![draw(&a(), x_drawn(), Some(&slot_a(&a())))]);
            assert_eq!(mutations(&calls), vec![set_picture(&a(), &slot_b(&a()))]);
        }
    }
}

#[test]
fn failed_discovery_reading_is_retried_quietly() {
    use yaw_core::engine::Message;

    let world = default_setup();
    let mut engine = start!(world, at("12:00"));
    world.take();
    world.fail(Op::Current, short());
    engine.handle(Message::DisplaysChanged, &at("12:01"));
    let calls = world.take();
    assert_eq!(draws(&calls), Vec::<Call>::new());
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert!(
        !shown!(engine)
            .iter()
            .any(|problem| matches!(problem.check(), Check::Wallpaper(_))),
        "{:?}",
        shown!(engine)
    );

    engine.handle(Message::Tick, &at("12:02"));
    let calls = world.take();
    assert_eq!(draws(&calls), vec![draw(&a(), x_drawn(), Some(&slot_a(&a())))]);
    assert_eq!(mutations(&calls), vec![set_picture(&a(), &slot_b(&a()))]);
}

#[test]
fn held_drawn_display_is_redrawn_when_it_is_a_target() {
    use yaw_core::engine::Message;

    let mut own_slides = slides_bg(DAY);
    own_slides.picture_slideshow.fit = A_FIT;
    own_slides.picture_slideshow.fill = A_FILL;
    let cfg = cfg_of(picture_bg(P), &[(a(), own_slides)]);
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    let mut engine = start!(world, at("12:00"));
    world.take();

    world.set_check(&day("a.jpg"), Err(short()));
    engine.handle(Message::DisplaysChanged, &at("12:01"));
    let calls = world.take();
    assert_eq!(draws(&calls), Vec::<Call>::new(), "A is held");
    assert_eq!(mutations(&calls), Vec::<Call>::new());

    world.set_check(&day("a.jpg"), Ok(PictureFormat::Jpeg));
    engine.handle(Message::Tick, &at("12:02"));
    let calls = world.take();
    assert_eq!(count_op(&calls, Op::Current), 1);
    assert_eq!(
        draws(&calls),
        vec![draw(
            &a(),
            drawn_picture(&day("a.jpg"), A_FIT, A_FILL),
            Some(&slot_a(&a()))
        )]
    );
    assert_eq!(mutations(&calls), vec![set_picture(&a(), &slot_b(&a()))]);

    engine.handle(Message::Tick, &at("12:03"));
    let calls = world.take();
    assert_eq!(count_op(&calls, Op::Current), 0);
    assert_eq!(draws(&calls), Vec::<Call>::new());
    assert_eq!(mutations(&calls), Vec::<Call>::new());
}

#[test]
fn held_candidate_showing_the_users_picture_is_left_alone() {
    use yaw_core::engine::Message;

    let mut own_slides = slides_bg(DAY);
    own_slides.picture_slideshow.fit = A_FIT;
    own_slides.picture_slideshow.fill = A_FILL;
    let cfg = cfg_of(picture_bg(P), &[(a(), own_slides)]);
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    let mut engine = start!(world, at("12:00"));
    assert_eq!(
        world.desktop().pictures.get(&a()).cloned().flatten(),
        Some(slot_a(&a())),
        "A drawn"
    );
    world.take();

    world.set_check(&day("a.jpg"), Err(short()));
    engine.handle(Message::DisplaysChanged, &at("12:01"));
    let calls = world.take();
    assert_eq!(draws(&calls), Vec::<Call>::new(), "A is held");

    // While A is held, the user sets a picture of their own on it.
    let mut desktop = world.desktop();
    desktop.pictures.insert(a(), Some(path(U)));
    world.set_desktop(desktop);
    world.set_check(&day("a.jpg"), Ok(PictureFormat::Jpeg));
    engine.handle(Message::Tick, &at("12:02"));
    let calls = world.take();
    assert_eq!(draws(&calls), Vec::<Call>::new(), "{calls:?}");
    assert_eq!(mutations(&calls), Vec::<Call>::new(), "{calls:?}");
    assert_eq!(
        world.desktop().pictures.get(&a()).cloned().flatten(),
        Some(path(U))
    );
}

#[test]
fn own_only_and_unrelated_reads_do_not_redraw() {
    use yaw_core::engine::Message;

    // (a) Every display "Don't change" from the start.
    let world = World::with(&config());
    let mut engine = start!(world, at("12:00"));
    world.take();
    engine.handle(Message::DisplaysChanged, &at("12:01"));
    assert_eq!(count_op(&world.take(), Op::Current), 0, "(a)");

    // (b) Every display "Don't change" and finished.
    let mut state = State {
        own_background: Some(two_displays()),
        ..State::default()
    };
    state.last_applied.theme = Some(Theme::Light);
    state.last_applied.backgrounds.insert(a(), AppliedBackground::Own);
    state.last_applied.backgrounds.insert(b(), AppliedBackground::Own);
    let world = World::seeded(&config(), &state, two_displays());
    let mut engine = start!(world, at("12:00"));
    world.take();
    engine.handle(Message::DisplaysChanged, &at("12:01"));
    let calls = world.take();
    assert_eq!(count_op(&calls, Op::Current), 0, "(b)");
    assert_eq!(mutations(&calls), Vec::<Call>::new(), "(b)");

    // (c) A change without a display change doesn't redraw A.
    let world = default_setup();
    let mut engine = start!(world, at("12:00"));
    world.take();
    let edited = set_bg(engine.config().clone(), Theme::Light, picture_bg(&d_night()));
    engine.handle(Message::Settings(edited), &at("12:01"));
    let calls = world.take();
    assert_eq!(draws(&calls), Vec::<Call>::new(), "(c)");
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(PIC_FIT),
            Call::SetColor(PIC_FILL),
            set_picture(&b(), &night("d.jpg")),
        ],
        "(c)"
    );
}
