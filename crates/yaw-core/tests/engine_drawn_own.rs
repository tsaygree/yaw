#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! "Don't change" displays that can't show their picture (DESIGN.md §5.3, §5.4): they show the
//! snapshot's saved color, drawn. Spotlight and no picture are finished with it; a missing picture
//! waits behind it with its marker until the picture is back, and a display change redraws it while
//! it stays pending. Restored user pictures are always set natively.
//!
//! The engine is imported inside each test (its macros too). All data is synthetic: existence is
//! scripted on the fake folder, and the fake drawing writes nothing.

#[macro_use]
mod engine_support;
mod drawn_support;

use std::collections::BTreeMap;
use std::path::PathBuf;

use drawn_support::*;
use engine_support::*;
use yaw_core::appearance::Theme;
use yaw_core::config::{Background, Config};
use yaw_core::fakes::{Call, Op};
use yaw_core::problems::{Check, Problem};
use yaw_core::state::{AppliedBackground, DisplayKey, OwnBackground, OwnFallback, State, WindowsRotation};

const MISSING: &str = "C:/Users/you/Pictures/Missing";

fn q() -> PathBuf {
    night("c.jpg")
}

fn yaw_p() -> AppliedBackground {
    applied_picture(&path(P), PIC_FIT, PIC_FILL)
}

fn yaw_q() -> AppliedBackground {
    applied_picture(&q(), PIC_FIT, PIC_FILL)
}

/// Shared Light `shared`; A's own Light setting is "Don't change".
fn a_own(shared: Background) -> Config {
    set_own(
        set_bg(config(), Theme::Light, shared),
        &a(),
        Theme::Light,
        Some(own_bg()),
    )
}

/// The saved snapshot `saved`, A and B last showing `a_last`/`b_last`, theme Light.
fn seeded_state(
    saved: Option<OwnBackground>,
    a_last: Option<AppliedBackground>,
    b_last: Option<AppliedBackground>,
) -> State {
    let mut state = State {
        own_background: saved,
        ..State::default()
    };
    state.last_applied.theme = Some(Theme::Light);
    if let Some(value) = a_last {
        state.last_applied.backgrounds.insert(a(), value);
    }
    if let Some(value) = b_last {
        state.last_applied.backgrounds.insert(b(), value);
    }
    state
}

fn screen(a_shows: Option<&std::path::Path>, b_shows: Option<&std::path::Path>) -> OwnBackground {
    OwnBackground {
        pictures: BTreeMap::from([
            (a(), a_shows.map(|p| p.to_path_buf())),
            (b(), b_shows.map(|p| p.to_path_buf())),
        ]),
        fit: PIC_FIT,
        color: PIC_FILL,
        rotation: None,
    }
}

fn spotlight(mut saved: OwnBackground) -> OwnBackground {
    saved.rotation = Some(WindowsRotation::Spotlight);
    saved
}

fn own_a() -> yaw_core::problems::BackgroundSetting {
    own_setting(&a(), Theme::Light)
}

/// A's saved U is missing (U2 is still there).
fn hide_u(world: &World) {
    world.folder.set_exists(&path(U), Some(false));
}

fn unfinished(engine_state: &State, display: &DisplayKey) -> bool {
    engine_state.last_applied.unfinished.contains(display)
}

/// The default world: the snapshot `saved`, A and B last showing YAW's P, A "Don't change" beside
/// the shared P, both displays showing P.
fn default_world(saved: OwnBackground) -> World {
    World::seeded(
        &a_own(picture_bg(P)),
        &seeded_state(Some(saved), Some(yaw_p()), Some(yaw_p())),
        screen(Some(&path(P)), Some(&path(P))),
    )
}

/// The last state write before the first change in `calls`.
fn write_before_first_change(world: &World, calls: &[Call]) -> State {
    let first = first_mutation(calls).unwrap_or_else(|| panic!("a change in {calls:?}"));
    world
        .state_writes()
        .into_iter()
        .rfind(|(index, _)| *index < first)
        .map(|(_, state)| state)
        .expect("a state write before the first change")
}

fn missing_marker() -> OwnFallback {
    OwnFallback {
        picture: path(U),
        color: ORIG_COLOR,
    }
}

/// Nothing read, drawn, changed or written.
fn assert_quiet(world: &World, label: &str) {
    let calls = world.calls();
    assert_eq!(count_op(&calls, Op::Current), 0, "{label}: no reading");
    assert_eq!(draws(&calls), Vec::<Call>::new(), "{label}: no drawing");
    assert_eq!(mutations(&calls), Vec::<Call>::new(), "{label}: no change");
    assert_eq!(world.state_writes(), Vec::new(), "{label}: no write");
    world.take();
}

#[test]
fn unshown_own_shows_the_saved_color() {
    use yaw_core::engine::Message;

    let no_picture = OwnBackground {
        pictures: BTreeMap::from([(a(), None), (b(), None)]),
        ..two_displays()
    };
    let cases = [
        (
            "spotlight",
            spotlight(two_displays()),
            Some(Problem::SpotlightWasOn(own_a())),
        ),
        ("no picture", no_picture, None),
    ];
    for (label, saved, problem) in cases {
        let world = default_world(saved.clone());
        let mut engine = start!(world, at("12:00"));
        let calls = world.take();
        assert_eq!(
            draws(&calls),
            vec![draw(&a(), drawn_color(ORIG_COLOR), Some(&path(P)))],
            "{label}"
        );
        assert_eq!(
            mutations(&calls),
            vec![set_picture(&a(), &slot_a(&a()))],
            "{label}"
        );
        assert_eq!(
            last_of(engine.state(), &a()),
            Some(AppliedBackground::Own),
            "{label}"
        );
        assert!(!unfinished(engine.state(), &a()), "{label}");
        assert!(
            !engine.state().last_applied.own_missing.contains_key(&a()),
            "{label}"
        );
        let at_a: Vec<Problem> = shown!(engine)
            .into_iter()
            .filter(|p| p.check() == Check::OwnBackground(own_a()))
            .collect();
        assert_eq!(at_a, problem.into_iter().collect::<Vec<_>>(), "{label}");
        assert_eq!(
            engine.state().own_background,
            Some(saved),
            "{label}: the snapshot stays"
        );

        engine.handle(Message::Tick, &at("12:01"));
        assert_quiet(&world, &format!("{label} tick"));
        drop(engine);
        let _engine = start!(world, at("12:02"));
        assert_quiet(&world, &format!("{label} restart"));
    }
}

#[test]
fn display_change_redraws_the_saved_color_of_a_finished_own_display() {
    use yaw_core::engine::Message;

    let no_picture = OwnBackground {
        pictures: BTreeMap::from([(a(), None), (b(), None)]),
        ..two_displays()
    };
    for (label, saved) in [
        ("spotlight", spotlight(two_displays())),
        ("no picture", no_picture),
    ] {
        let world = default_world(saved);
        let mut engine = start!(world, at("12:00"));
        assert_eq!(
            world.desktop().pictures.get(&a()).cloned().flatten(),
            Some(slot_a(&a())),
            "{label}: A shows the color drawn"
        );
        assert_eq!(
            last_of(engine.state(), &a()),
            Some(AppliedBackground::Own),
            "{label}"
        );
        world.take();

        engine.handle(Message::DisplaysChanged, &at("12:01"));
        let calls = world.take();
        assert_eq!(
            draws(&calls),
            vec![draw(&a(), drawn_color(ORIG_COLOR), Some(&slot_a(&a())))],
            "{label}"
        );
        assert_eq!(
            mutations(&calls),
            vec![set_picture(&a(), &slot_b(&a()))],
            "{label}"
        );
        assert_eq!(
            last_of(engine.state(), &a()),
            Some(AppliedBackground::Own),
            "{label}"
        );
        assert!(!unfinished(engine.state(), &a()), "{label}");
        assert!(
            !engine.state().last_applied.own_missing.contains_key(&a()),
            "{label}"
        );
    }
}

#[test]
fn missing_own_waits_behind_the_saved_color() {
    use yaw_core::engine::Message;

    let world = default_world(two_displays());
    hide_u(&world);
    let mut engine = start!(world, at("12:00"));
    let calls = world.calls();
    assert_eq!(
        draws(&calls),
        vec![draw(&a(), drawn_color(ORIG_COLOR), Some(&path(P)))]
    );
    assert_eq!(mutations(&calls), vec![set_picture(&a(), &slot_a(&a()))]);
    assert!(unfinished(engine.state(), &a()), "A waits for its picture");
    assert_eq!(last_of(engine.state(), &a()), None);
    assert_eq!(
        engine.state().last_applied.own_missing,
        BTreeMap::from([(a(), missing_marker())])
    );
    let missing = Problem::OwnPictureMissing(own_a());
    assert!(shown!(engine).contains(&missing), "{:?}", shown!(engine));
    let before = write_before_first_change(&world, &calls);
    assert!(unfinished(&before, &a()), "marked before the change");
    assert!(
        !before.last_applied.own_missing.contains_key(&a()),
        "the marker comes after the call"
    );
    world.take();

    engine.handle(Message::Tick, &at("12:01"));
    assert_quiet(&world, "tick");
    drop(engine);
    let mut engine = start!(world, at("12:02"));
    assert_quiet(&world, "restart");
    assert!(shown!(engine).contains(&missing), "{:?}", shown!(engine));

    world.folder.set_exists(&path(U), None);
    engine.handle(Message::Tick, &at("12:03"));
    let calls = world.take();
    assert_eq!(draws(&calls), Vec::<Call>::new());
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(PIC_FIT),
            Call::SetColor(PIC_FILL),
            set_picture(&a(), &path(U)),
        ]
    );
    assert_eq!(last_of(engine.state(), &a()), Some(AppliedBackground::Own));
    assert!(engine.state().last_applied.own_missing.is_empty());
    assert!(!unfinished(engine.state(), &a()));
    assert!(!shown!(engine).contains(&missing));
}

#[test]
fn display_change_redraws_a_pending_fallback_and_keeps_it_pending() {
    use yaw_core::engine::Message;

    let world = default_world(two_displays());
    hide_u(&world);
    let mut engine = start!(world, at("12:00"));
    world.take();

    engine.handle(Message::DisplaysChanged, &at("12:01"));
    let calls = world.calls();
    assert_eq!(
        draws(&calls),
        vec![draw(&a(), drawn_color(ORIG_COLOR), Some(&slot_a(&a())))]
    );
    assert_eq!(mutations(&calls), vec![set_picture(&a(), &slot_b(&a()))]);
    let before = write_before_first_change(&world, &calls);
    assert!(unfinished(&before, &a()));
    assert!(!before.last_applied.own_missing.contains_key(&a()));
    assert!(unfinished(engine.state(), &a()), "still pending");
    assert_eq!(last_of(engine.state(), &a()), None);
    assert_eq!(
        engine.state().last_applied.own_missing.get(&a()),
        Some(&missing_marker())
    );
    assert!(
        shown!(engine).contains(&Problem::OwnPictureMissing(own_a())),
        "{:?}",
        shown!(engine)
    );
    world.take();

    engine.handle(Message::Tick, &at("12:02"));
    let calls = world.take();
    assert_eq!(count_op(&calls, Op::Current), 0);
    assert_eq!(draws(&calls), Vec::<Call>::new());
    assert_eq!(mutations(&calls), Vec::<Call>::new());
}

#[test]
fn restored_pictures_stay_native() {
    let world = default_world(two_displays());
    let _engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(draws(&calls), Vec::<Call>::new());
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(PIC_FIT),
            Call::SetColor(PIC_FILL),
            set_picture(&a(), &path(U)),
        ]
    );

    // Beside a held display: the picture only.
    let q_str = q().to_string_lossy().into_owned();
    let world = World::seeded(
        &a_own(slides_bg(MISSING)),
        &seeded_state(Some(two_displays()), Some(yaw_p()), Some(yaw_q())),
        desktop_of(&[(a(), Some(P)), (b(), Some(&q_str))], ORIG_FIT, ORIG_COLOR),
    );
    let _engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(draws(&calls), Vec::<Call>::new(), "held");
    assert_eq!(mutations(&calls), vec![set_picture(&a(), &path(U))], "held");
}
