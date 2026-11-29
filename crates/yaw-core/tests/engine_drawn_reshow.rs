#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Re-shows and drawing failures in the engine (DESIGN.md §5.3, §5.5): when Windows' look changes,
//! a display showing its own picture natively is redrawn; a failed re-show stays unfinished and is
//! repaired after a restart; a short-lived source failure retries the same picture, a lasting one is
//! handled like a header refusal; an output failure makes no wallpaper call; a refused drawn file is a
//! wallpaper failure; a failure before the pictures stops the message.
//!
//! The engine is imported inside each test (its macros too). All data is synthetic; the fake drawing
//! writes nothing.

#[macro_use]
mod engine_support;
mod drawn_support;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use drawn_support::*;
use engine_support::*;
use yaw_core::appearance::{Color, Fit, Theme};
use yaw_core::config::{Background, Config};
use yaw_core::fakes::{Call, Op};
use yaw_core::interfaces::{Failure, FailureCause};
use yaw_core::problems::{Check, Problem};
use yaw_core::state::{DisplayKey, OwnBackground, State};

/// A display's own picture look, distinct from every shared look.
const A_FIT: Fit = Fit::Tile;
const A_FILL: Color = Color::rgb(0x50, 0x51, 0x52);
/// Night/c.jpg.
const X: &str = "C:/Users/you/Pictures/Night/c.jpg";

fn q() -> PathBuf {
    night("c.jpg")
}

fn q_str() -> String {
    q().to_string_lossy().into_owned()
}

fn short() -> Failure {
    Failure::short_lived(FailureCause::Other)
}

fn lasting(cause: FailureCause) -> Failure {
    Failure::lasting(cause)
}

/// A single picture with A's own look.
fn own_picture(picture: &str) -> Background {
    let mut background = picture_bg(picture);
    background.picture.fit = A_FIT;
    background.picture.fill = A_FILL;
    background
}

/// A's own slideshow of DAY with A's own look.
fn own_day_slides() -> Background {
    let mut background = slides_bg(DAY);
    background.picture_slideshow.fit = A_FIT;
    background.picture_slideshow.fill = A_FILL;
    background
}

/// Displays A (U) and B (U2) with the single picture's look on screen.
fn pic_desktop() -> OwnBackground {
    desktop_of(&[(a(), Some(U)), (b(), Some(U2))], PIC_FIT, PIC_FILL)
}

/// Shared Light `shared` and these own Light settings.
fn cfg_of(shared: Background, own: &[(DisplayKey, Background)]) -> Config {
    own.iter().fold(
        set_bg(config(), Theme::Light, shared),
        |config, (display, background)| set_own(config, display, Theme::Light, Some(background.clone())),
    )
}

/// `config` with the shared single picture's fit Fill.
fn shared_fill(config: &Config) -> Config {
    let mut edited = config.clone();
    edited.light.background.picture.fit = Fit::Fill;
    edited
}

fn shows(world: &World, display: &DisplayKey) -> Option<PathBuf> {
    world.desktop().pictures.get(display).cloned().flatten()
}

fn unfinished(state: &State, display: &DisplayKey) -> bool {
    state.last_applied.unfinished.contains(display)
}

fn own(display: &DisplayKey) -> yaw_core::problems::BackgroundSetting {
    own_setting(display, Theme::Light)
}

fn skipped(shown: &[Problem]) -> bool {
    shown
        .iter()
        .any(|problem| matches!(problem, Problem::PicturesSkipped(..)))
}

#[test]
fn look_change_redraws_native_displays() {
    use yaw_core::engine::Message;

    let cfg = cfg_of(picture_bg(&q_str()), &[(a(), picture_bg(P))]);
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    let mut engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(draws(&calls), Vec::<Call>::new());
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(PIC_FIT),
            Call::SetColor(PIC_FILL),
            set_picture(&a(), &path(P)),
            set_picture(&b(), &q()),
        ]
    );

    let edited = shared_fill(engine.config());
    engine.handle(Message::Settings(edited), &at("12:01"));
    let calls = world.calls();
    assert_eq!(
        draws(&calls),
        vec![draw(
            &a(),
            drawn_picture(Path::new(P), PIC_FIT, PIC_FILL),
            Some(Path::new(P))
        )]
    );
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(Fit::Fill),
            Call::SetColor(PIC_FILL),
            set_picture(&a(), &slot_a(&a())),
            set_picture(&b(), &q()),
        ]
    );
    let first = first_mutation(&calls).unwrap();
    let (_, before) = world
        .state_writes()
        .into_iter()
        .rfind(|(index, _)| *index < first)
        .expect("a state write before the first change");
    assert_eq!(before.last_applied.unfinished, BTreeSet::from([a(), b()]));
    assert_eq!(last_of(&before, &a()), None, "A's re-show is marked");
    let state = engine.state();
    assert!(state.last_applied.unfinished.is_empty());
    assert_eq!(
        last_of(state, &a()),
        Some(applied_picture(&path(P), PIC_FIT, PIC_FILL))
    );
    assert_eq!(
        last_of(state, &b()),
        Some(applied_picture(&q(), Fit::Fill, PIC_FILL))
    );
    world.take();

    engine.handle(Message::Tick, &at("12:02"));
    let calls = world.calls();
    assert_eq!(count_op(&calls, Op::Current), 0);
    assert_eq!(draws(&calls), Vec::<Call>::new());
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(world.state_writes(), Vec::new());
}

#[test]
fn failed_reshow_stays_unfinished_and_is_repaired() {
    use yaw_core::engine::Message;

    let cfg = cfg_of(picture_bg(&q_str()), &[(b(), picture_bg(P))]);
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    let mut engine = start!(world, at("12:00"));
    world.take();
    world.fail_set_picture_on(&b(), lasting(FailureCause::Other));
    let edited = shared_fill(engine.config());
    engine.handle(Message::Settings(edited), &at("12:01"));
    let calls = world.take();
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(Fit::Fill),
            Call::SetColor(PIC_FILL),
            set_picture(&a(), &q()),
            set_picture(&b(), &slot_a(&b())),
        ]
    );
    assert_eq!(
        last_of(engine.state(), &a()),
        Some(applied_picture(&q(), Fit::Fill, PIC_FILL))
    );
    assert!(unfinished(engine.state(), &b()), "B's re-show failed");
    assert_eq!(last_of(engine.state(), &b()), None);
    let on_disk = world.state_on_disk();
    assert!(unfinished(&on_disk, &b()), "on disk too");
    assert_eq!(last_of(&on_disk, &b()), None);
    assert!(
        shown!(engine).contains(&Problem::WallpaperNotApplied(own(&b()))),
        "{:?}",
        shown!(engine)
    );
    assert!(!skipped(&shown!(engine)), "{:?}", shown!(engine));
    assert_eq!(shows(&world, &b()), Some(path(P)));
    drop(engine);
    world.take();

    let mut engine = start!(world, at("12:02"));
    let calls = world.take();
    assert_eq!(
        draws(&calls),
        vec![draw(
            &b(),
            drawn_picture(Path::new(P), PIC_FIT, PIC_FILL),
            Some(Path::new(P))
        )]
    );
    assert_eq!(mutations(&calls), vec![set_picture(&b(), &slot_a(&b()))]);
    assert_eq!(
        last_of(engine.state(), &b()),
        Some(applied_picture(&path(P), PIC_FIT, PIC_FILL))
    );
    assert!(engine.state().last_applied.unfinished.is_empty());
    assert_eq!(engine.state().own_background, Some(two_displays()));
    assert!(!shown!(engine).contains(&Problem::WallpaperNotApplied(own(&b()))));

    engine.handle(Message::Tick, &at("12:03"));
    assert_eq!(mutations(&world.take()), Vec::<Call>::new());
}

#[test]
fn reshow_only_failures_survive_a_restart() {
    use yaw_core::engine::Message;

    for case in ["set picture", "draw"] {
        let cfg = cfg_of(picture_bg(P), &[(a(), own_picture(X))]);
        let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
        let mut engine = start!(world, at("12:00"));
        world.take();
        if case == "set picture" {
            world.fail_set_picture_on(&a(), lasting(FailureCause::Other));
        } else {
            world.fail(Op::Draw, lasting(FailureCause::Other));
        }
        engine.handle(Message::DisplaysChanged, &at("12:01"));
        let calls = world.take();
        assert_eq!(
            draws(&calls),
            vec![draw(
                &a(),
                drawn_picture(Path::new(X), A_FIT, A_FILL),
                Some(&slot_a(&a()))
            )],
            "{case}"
        );
        let expected = if case == "set picture" {
            vec![set_picture(&a(), &slot_b(&a()))]
        } else {
            Vec::new()
        };
        assert_eq!(mutations(&calls), expected, "{case}");
        let on_disk = world.state_on_disk();
        assert!(unfinished(&on_disk, &a()), "{case}: A unfinished on disk");
        assert_eq!(last_of(&on_disk, &a()), None, "{case}");
        assert!(
            shown!(engine).contains(&Problem::WallpaperNotApplied(own(&a()))),
            "{case}: {:?}",
            shown!(engine)
        );
        assert_eq!(shows(&world, &a()), Some(slot_a(&a())), "{case}");
        drop(engine);

        let mut engine = start!(world, at("12:02"));
        let calls = world.take();
        assert_eq!(
            mutations(&calls),
            vec![set_picture(&a(), &slot_b(&a()))],
            "{case}: repaired after the restart"
        );
        assert_eq!(
            last_of(engine.state(), &a()),
            Some(applied_picture(&path(X), A_FIT, A_FILL)),
            "{case}"
        );
        assert!(engine.state().last_applied.unfinished.is_empty(), "{case}");
        assert!(
            !shown!(engine).contains(&Problem::WallpaperNotApplied(own(&a()))),
            "{case}"
        );

        engine.handle(Message::Tick, &at("12:03"));
        let calls = world.take();
        assert_eq!(count_op(&calls, Op::Current), 0, "{case}");
        assert_eq!(draws(&calls), Vec::<Call>::new(), "{case}");
        assert_eq!(mutations(&calls), Vec::<Call>::new(), "{case}");
    }
}

#[test]
fn short_lived_source_failure_retries_the_same_picture() {
    use yaw_core::engine::Message;

    let cfg = cfg_of(picture_bg(P), &[(a(), own_day_slides())]);
    let world = World::new(Some(&cfg), Some(&State::default()), pic_desktop());
    world.folder.fail_draw_picture(&day("a.jpg"), short());
    let mut engine = start!(world, at("12:00"));
    let calls = world.take();
    let day_a = drawn_picture(&day("a.jpg"), A_FIT, A_FILL);
    assert_eq!(draws(&calls), vec![draw(&a(), day_a.clone(), Some(Path::new(U)))]);
    assert_eq!(mutations(&calls), vec![set_picture(&b(), &path(P))]);
    assert_eq!(last_of(engine.state(), &a()), None);
    assert!(!unfinished(engine.state(), &a()));
    assert!(
        !shown!(engine)
            .iter()
            .any(|problem| problem.check() == Check::Picture(own(&a()))),
        "{:?}",
        shown!(engine)
    );
    assert_eq!(
        picture_slot(engine.state(), &a(), Theme::Light),
        Some(shown_since(day("a.jpg"), &at("12:00")))
    );

    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_eq!(draws(&calls), vec![draw(&a(), day_a, Some(Path::new(U)))]);
    assert_eq!(mutations(&calls), vec![set_picture(&a(), &slot_a(&a()))]);
    assert_eq!(
        last_of(engine.state(), &a()),
        Some(applied_picture(&day("a.jpg"), A_FIT, A_FILL))
    );
    assert!(!skipped(&shown!(engine)), "{:?}", shown!(engine));
}

#[test]
fn lasting_source_failure_is_handled_like_a_header_refusal() {
    // (a) A slideshow's picture: skipped like a refused picture.
    let cfg = cfg_of(picture_bg(P), &[(a(), own_day_slides())]);
    let world = World::new(Some(&cfg), Some(&State::default()), pic_desktop());
    world
        .folder
        .fail_draw_picture(&day("a.jpg"), lasting(FailureCause::Unsupported));
    let engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(
        draws(&calls),
        vec![
            draw(
                &a(),
                drawn_picture(&day("a.jpg"), A_FIT, A_FILL),
                Some(Path::new(U))
            ),
            draw(
                &a(),
                drawn_picture(&day("b.jpg"), A_FIT, A_FILL),
                Some(Path::new(U))
            ),
        ],
        "(a)"
    );
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(PIC_FIT),
            Call::SetColor(PIC_FILL),
            set_picture(&a(), &slot_a(&a())),
            set_picture(&b(), &path(P)),
        ],
        "(a)"
    );
    assert!(
        shown!(engine).contains(&Problem::PicturesSkipped(own(&a()), std::num::NonZeroU32::MIN)),
        "{:?}",
        shown!(engine)
    );
    assert_eq!(
        picture_slot(engine.state(), &a(), Theme::Light),
        Some(shown_since(day("b.jpg"), &at("12:00")))
    );

    // (b) A single picture: its picture problem; A is held.
    let cfg = cfg_of(picture_bg(P), &[(a(), own_picture(X))]);
    let world = World::new(Some(&cfg), Some(&State::default()), pic_desktop());
    world
        .folder
        .fail_draw_picture(&path(X), lasting(FailureCause::NotFound));
    let engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(
        draws(&calls),
        vec![draw(
            &a(),
            drawn_picture(Path::new(X), A_FIT, A_FILL),
            Some(Path::new(U))
        )],
        "(b)"
    );
    assert_eq!(mutations(&calls), vec![set_picture(&b(), &path(P))], "(b)");
    assert!(
        shown!(engine).contains(&Problem::picture_failure(own(&a()), FailureCause::NotFound)),
        "{:?}",
        shown!(engine)
    );
    assert!(!unfinished(engine.state(), &a()));
    assert_eq!(last_of(engine.state(), &a()), None);
}

#[test]
fn output_failure_makes_no_wallpaper_call() {
    use yaw_core::engine::Message;

    let cfg = cfg_of(picture_bg(P), &[(a(), own_picture(X))]);
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    world.fail(Op::Draw, lasting(FailureCause::Other));
    let mut engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(
        draws(&calls),
        vec![draw(
            &a(),
            drawn_picture(Path::new(X), A_FIT, A_FILL),
            Some(Path::new(U))
        )]
    );
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    let own_failed = Problem::WallpaperNotApplied(own(&a()));
    let shared_failed = Problem::WallpaperNotApplied(light());
    assert!(shown!(engine).contains(&own_failed), "{:?}", shown!(engine));
    assert!(shown!(engine).contains(&shared_failed), "{:?}", shown!(engine));
    assert!(engine.state().last_applied.unfinished.is_empty());

    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(PIC_FIT),
            Call::SetColor(PIC_FILL),
            set_picture(&a(), &slot_a(&a())),
            set_picture(&b(), &path(P)),
        ]
    );
    assert!(!shown!(engine).contains(&own_failed));
    assert!(!shown!(engine).contains(&shared_failed));
}

#[test]
fn drawn_set_picture_failure_is_a_wallpaper_failure() {
    use yaw_core::engine::Message;

    let cfg = cfg_of(picture_bg(P), &[(a(), own_day_slides())]);
    let world = World::new(Some(&cfg), Some(&State::default()), pic_desktop());
    world.fail_set_picture_on(&a(), lasting(FailureCause::Unsupported));
    let mut engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(PIC_FIT),
            Call::SetColor(PIC_FILL),
            set_picture(&a(), &slot_a(&a())),
        ]
    );
    let failed = Problem::WallpaperNotApplied(own(&a()));
    assert!(shown!(engine).contains(&failed), "{:?}", shown!(engine));
    assert!(
        !shown!(engine)
            .iter()
            .any(|problem| problem.check() == Check::Picture(own(&a()))),
        "never a skip: {:?}",
        shown!(engine)
    );
    assert!(unfinished(engine.state(), &a()));
    assert!(unfinished(engine.state(), &b()));
    assert_eq!(
        picture_slot(engine.state(), &a(), Theme::Light),
        Some(shown_since(day("a.jpg"), &at("12:00")))
    );

    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(PIC_FIT),
            Call::SetColor(PIC_FILL),
            set_picture(&a(), &slot_a(&a())),
            set_picture(&b(), &path(P)),
        ]
    );
    assert!(!shown!(engine).contains(&failed));
}

#[test]
fn failure_before_the_pictures_stops_the_message() {
    use yaw_core::engine::Message;

    let cfg = cfg_of(picture_bg(P), &[(a(), color_bg(C_NEW))]);
    let own_failed = Problem::WallpaperNotApplied(own(&a()));
    let shared_failed = Problem::WallpaperNotApplied(light());

    // (a) SetFit fails.
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    world.fail(Op::SetFit, lasting(FailureCause::Other));
    let mut engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(
        draws(&calls),
        vec![draw(&a(), drawn_color(C_NEW), Some(Path::new(U)))],
        "(a)"
    );
    assert_eq!(mutations(&calls), vec![Call::SetFit(PIC_FIT)], "(a)");
    assert!(unfinished(engine.state(), &a()), "(a)");
    assert!(unfinished(engine.state(), &b()), "(a)");
    assert!(shown!(engine).contains(&own_failed), "(a) {:?}", shown!(engine));
    assert!(
        shown!(engine).contains(&shared_failed),
        "(a) {:?}",
        shown!(engine)
    );
    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(PIC_FIT),
            set_picture(&a(), &slot_a(&a())),
            Call::SetColor(PIC_FILL),
            set_picture(&b(), &path(P)),
        ],
        "(a) retried"
    );

    // (b) The drawn color's SetPicture fails.
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    world.fail_set_picture_on(&a(), lasting(FailureCause::Other));
    let engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(
        mutations(&calls),
        vec![Call::SetFit(PIC_FIT), set_picture(&a(), &slot_a(&a()))],
        "(b)"
    );
    assert!(unfinished(engine.state(), &a()), "(b)");
    assert!(unfinished(engine.state(), &b()), "(b)");
    assert!(shown!(engine).contains(&own_failed), "(b) {:?}", shown!(engine));
    assert!(
        shown!(engine).contains(&shared_failed),
        "(b) {:?}",
        shown!(engine)
    );
}

fn d() -> DisplayKey {
    key("D")
}

/// D's own single picture, held by a short-lived header failure.
const HELD: &str = "C:/Users/you/Pictures/Single/held.jpg";

#[test]
fn a_preservation_after_a_held_setting_is_drawn_and_set() {
    let cfg = cfg_of(
        slides_bg(DAY),
        &[
            (c(), own_picture(&format!("{NIGHT}/c.jpg"))),
            (d(), picture_bg(HELD)),
        ],
    );
    let desktop = desktop_of(
        &[(a(), None), (b(), None), (c(), None), (d(), None)],
        ORIG_FIT,
        ORIG_COLOR,
    );
    let world = World::new(Some(&cfg), Some(&State::default()), desktop);
    world.folder.put(
        &path(DAY),
        vec![day("a.jpg"), day("b.jpg"), day("c.jpg"), day("d.jpg")],
    );
    world.set_check(&path(HELD), Err(short()));
    world.folder.fail_draw_picture(&day("b.jpg"), short());
    let _engine = start!(world, at("12:00"));
    let calls = world.take();
    assert!(
        draws(&calls).contains(&draw(&a(), drawn_color(ORIG_COLOR), None)),
        "A's preservation drawn: {:?}",
        draws(&calls)
    );
    assert_eq!(shows(&world, &a()), Some(slot_a(&a())), "A's preservation set");
}
