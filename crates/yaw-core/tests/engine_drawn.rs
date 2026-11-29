#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Drawn pictures and colors in the engine (DESIGN.md §5.3): a display whose look differs from
//! Windows' look, and a color beside other values, is drawn at the display's size into one of its two
//! drawn files and set as that display's picture; the lead picture sets Windows' look; HDR pictures
//! and one value on every display stay native; a display without a picture is covered first; drawn
//! files are never taken for the user's pictures.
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
use yaw_core::config::{Background, Config, Interval, Spread};
use yaw_core::fakes::{Call, Op};
use yaw_core::interfaces::PictureFormat;
use yaw_core::problems::{Check, Problem};
use yaw_core::state::{AppliedBackground, DisplayKey, OwnBackground, State};

/// A display's own picture look, distinct from every shared look.
const A_FIT: Fit = Fit::Tile;
const A_FILL: Color = Color::rgb(0x50, 0x51, 0x52);
const RED: Color = Color::rgb(0xFF, 0, 0);
const BLUE: Color = Color::rgb(0, 0, 0xFF);
/// Night/c.jpg.
const X: &str = "C:/Users/you/Pictures/Night/c.jpg";
const MISSING: &str = "C:/Users/you/Pictures/Missing";
const SKY: &str = "C:/Users/you/Pictures/Single/sky.jxr";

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

/// Shared Light `shared` and these own Light settings.
fn cfg_of(shared: Background, own: &[(DisplayKey, Background)]) -> Config {
    own.iter().fold(
        set_bg(config(), Theme::Light, shared),
        |config, (display, background)| set_own(config, display, Theme::Light, Some(background.clone())),
    )
}

fn d_night() -> String {
    format!("{NIGHT}/d.jpg")
}

/// The last state write before the first change in `calls`, with its call-log index.
fn write_before_first_change(world: &World, calls: &[Call]) -> (usize, State) {
    let first = first_mutation(calls).unwrap_or_else(|| panic!("a change in {calls:?}"));
    world
        .state_writes()
        .into_iter()
        .rfind(|(index, _)| *index < first)
        .expect("a state write before the first change")
}

fn shows(world: &World, display: &DisplayKey) -> Option<std::path::PathBuf> {
    world.desktop().pictures.get(display).cloned().flatten()
}

#[test]
fn differing_own_look_is_drawn() {
    use yaw_core::engine::Message;

    let cfg = cfg_of(picture_bg(P), &[(a(), own_picture(X))]);
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    let mut engine = start!(world, at("12:00"));
    let calls = world.calls();
    assert_eq!(
        draws(&calls),
        vec![draw(
            &a(),
            drawn_picture(Path::new(X), A_FIT, A_FILL),
            Some(Path::new(U))
        )]
    );
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(PIC_FIT),
            Call::SetColor(PIC_FILL),
            set_picture(&a(), &slot_a(&a())),
            set_picture(&b(), &path(P)),
        ]
    );
    let (write, before) = write_before_first_change(&world, &calls);
    let drawn_at = first_op(&calls, Op::Draw).unwrap();
    assert!(drawn_at < write, "drawn before the marks are saved: {calls:?}");
    assert_eq!(before.last_applied.unfinished, BTreeSet::from([a(), b()]));
    let state = engine.state();
    assert_eq!(
        last_of(state, &a()),
        Some(applied_picture(&path(X), A_FIT, A_FILL))
    );
    assert_eq!(
        last_of(state, &b()),
        Some(applied_picture(&path(P), PIC_FIT, PIC_FILL))
    );
    assert!(state.last_applied.unfinished.is_empty());
    assert_eq!(state.own_background, Some(two_displays()));
    assert_eq!(shows(&world, &a()), Some(slot_a(&a())));
    assert_eq!(shows(&world, &b()), Some(path(P)));
    assert_eq!((world.desktop().fit, world.desktop().color), (PIC_FIT, PIC_FILL));
    world.take();

    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.calls();
    assert_eq!(count_op(&calls, Op::Current), 0, "nothing to read");
    assert_eq!(draws(&calls), Vec::<Call>::new());
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(world.state_writes(), Vec::new());
}

#[test]
fn lead_comes_from_followers_then_hdr_then_others() {
    // (a) The follower's picture leads; B's own look is drawn.
    let cfg = cfg_of(picture_bg(P), &[(b(), own_picture(X))]);
    let world = World::new(Some(&cfg), Some(&State::default()), three_displays());
    let _engine = start!(world, at("12:00"));
    let calls = world.calls();
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(PIC_FIT),
            Call::SetColor(PIC_FILL),
            set_picture(&a(), &path(P)),
            set_picture(&b(), &slot_a(&b())),
            set_picture(&c(), &path(P)),
        ],
        "(a)"
    );
    assert_eq!(
        draws(&calls),
        vec![draw(
            &b(),
            drawn_picture(Path::new(X), A_FIT, A_FILL),
            Some(Path::new(U2))
        )],
        "(a)"
    );

    // (b) Without followers, the HDR picture leads.
    let cfg = set_own(
        set_own(config(), &a(), Theme::Light, Some(picture_bg(P))),
        &b(),
        Theme::Light,
        Some(picture_look(SKY, Fit::Fill, Color::WHITE)),
    );
    let mut world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    world.hdr = true;
    world.folder.put(&path(SINGLE), vec![path(P), path(SKY)]);
    let engine = start!(world, at("12:00"));
    let calls = world.calls();
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(Fit::Fill),
            Call::SetColor(Color::WHITE),
            set_picture(&a(), &slot_a(&a())),
            set_picture(&b(), &path(SKY)),
        ],
        "(b)"
    );
    assert_eq!(
        draws(&calls),
        vec![draw(
            &a(),
            drawn_picture(Path::new(P), PIC_FIT, PIC_FILL),
            Some(Path::new(U))
        )],
        "(b)"
    );
    assert_eq!(
        last_of(engine.state(), &b()),
        Some(applied_picture(&path(SKY), Fit::Fill, Color::WHITE))
    );

    // (c) Otherwise the first display's picture leads.
    let cfg = set_own(
        set_own(config(), &a(), Theme::Light, Some(picture_bg(P))),
        &b(),
        Theme::Light,
        Some(own_picture(X)),
    );
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    let _engine = start!(world, at("12:00"));
    let calls = world.calls();
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(PIC_FIT),
            Call::SetColor(PIC_FILL),
            set_picture(&a(), &path(P)),
            set_picture(&b(), &slot_a(&b())),
        ],
        "(c)"
    );
    assert_eq!(
        draws(&calls),
        vec![draw(
            &b(),
            drawn_picture(Path::new(X), A_FIT, A_FILL),
            Some(Path::new(U2))
        )],
        "(c)"
    );
}

#[test]
fn one_value_keeps_v1_on_three_displays() {
    // GUARD: one value on every display keeps v1's calls and draws nothing.
    let world = World::new(
        Some(&set_bg(config(), Theme::Light, picture_bg(P))),
        Some(&State::default()),
        three_displays(),
    );
    let _engine = start!(world, at("12:00"));
    let calls = world.calls();
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(PIC_FIT),
            Call::SetColor(PIC_FILL),
            set_picture(&a(), &path(P)),
            set_picture(&b(), &path(P)),
            set_picture(&c(), &path(P)),
        ]
    );
    assert_eq!(draws(&calls), Vec::<Call>::new());

    let world = World::new(
        Some(&set_bg(config(), Theme::Light, color_bg(C_LIGHT))),
        Some(&State::default()),
        three_displays(),
    );
    let _engine = start!(world, at("12:00"));
    let calls = world.calls();
    assert_eq!(
        mutations(&calls),
        vec![
            clear_picture(&a()),
            clear_picture(&b()),
            clear_picture(&c()),
            Call::SetColor(C_LIGHT),
        ]
    );
    assert_eq!(draws(&calls), Vec::<Call>::new());

    let cfg = set_spread(
        set_bg(config(), Theme::Light, slides_bg(DAY)),
        Theme::Light,
        Spread::Same,
        Spread::Same,
    );
    let world = World::new(Some(&cfg), Some(&State::default()), three_displays());
    let _engine = start!(world, at("12:00"));
    let calls = world.calls();
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(SLIDE_FIT),
            Call::SetColor(SLIDE_FILL),
            set_picture(&a(), &day("a.jpg")),
            set_picture(&b(), &day("a.jpg")),
            set_picture(&c(), &day("a.jpg")),
        ]
    );
    assert_eq!(draws(&calls), Vec::<Call>::new());
}

#[test]
fn hdr_pictures_pass_through_unchanged() {
    use yaw_core::engine::Message;

    // (a) A JPEG XR picture by content keeps its own look natively.
    let renamed = "C:/Users/you/Pictures/Single/renamed.jpg";
    let cfg = cfg_of(picture_bg(P), &[(a(), own_picture(renamed))]);
    let mut world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    world.hdr = true;
    world.set_check(&path(renamed), Ok(PictureFormat::JpegXr));
    let engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(draws(&calls), Vec::<Call>::new(), "(a)");
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(PIC_FIT),
            Call::SetColor(PIC_FILL),
            set_picture(&a(), &path(renamed)),
            set_picture(&b(), &path(P)),
        ],
        "(a)"
    );
    assert_eq!(
        last_of(engine.state(), &a()),
        Some(applied_picture(&path(renamed), A_FIT, A_FILL))
    );

    let mut engine = engine;
    let mut edited = engine.config().clone();
    edited.light.background.picture.fit = Fit::Fill;
    edited.light.background.picture.fill = Color::WHITE;
    engine.handle(Message::Settings(edited), &at("12:01"));
    let calls = world.take();
    assert_eq!(draws(&calls), Vec::<Call>::new(), "the shared look changes");
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(Fit::Fill),
            Call::SetColor(Color::WHITE),
            set_picture(&b(), &path(P)),
        ]
    );
    drop(engine);

    let mut engine = start!(world, at("12:02"));
    engine.handle(Message::DisplaysChanged, &at("12:03"));
    let calls = world.take();
    assert_eq!(draws(&calls), Vec::<Call>::new(), "restart and display change");
    assert_eq!(mutations(&calls), Vec::<Call>::new());

    // (b) Beside a held display, an HDR picture is set natively and records the actual look.
    let cfg = cfg_of(
        slides_bg(MISSING),
        &[(a(), picture_look(SKY, Fit::Fill, Color::WHITE))],
    );
    let mut world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    world.hdr = true;
    world.folder.put(&path(SINGLE), vec![path(P), path(SKY)]);
    let engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(draws(&calls), Vec::<Call>::new(), "(b)");
    assert_eq!(mutations(&calls), vec![set_picture(&a(), &path(SKY))], "(b)");
    assert_eq!(
        last_of(engine.state(), &a()),
        Some(applied_picture(&path(SKY), Fit::Center, ORIG_COLOR))
    );
}

#[test]
fn colors_are_native_only_when_every_display_shows_the_same() {
    // (a) Two different colors: both drawn; Windows' color stays.
    let cfg = cfg_of(color_bg(C_LIGHT), &[(a(), color_bg(C_NEW))]);
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    let engine = start!(world, at("12:00"));
    let calls = world.calls();
    assert_eq!(
        draws(&calls),
        vec![
            draw(&a(), drawn_color(C_NEW), Some(Path::new(U))),
            draw(&b(), drawn_color(C_LIGHT), Some(Path::new(U2))),
        ],
        "(a)"
    );
    assert_eq!(
        mutations(&calls),
        vec![set_picture(&a(), &slot_a(&a())), set_picture(&b(), &slot_a(&b())),],
        "(a)"
    );
    assert_eq!(world.desktop().color, ORIG_COLOR);
    assert_eq!(last_of(engine.state(), &a()), Some(applied_color(C_NEW)));
    assert_eq!(last_of(engine.state(), &b()), Some(applied_color(C_LIGHT)));

    // (b) A color beside a picture: drawn before Windows' color changes.
    let cfg = cfg_of(picture_bg(P), &[(a(), color_bg(C_NEW))]);
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    let _engine = start!(world, at("12:00"));
    let calls = world.calls();
    assert_eq!(
        draws(&calls),
        vec![draw(&a(), drawn_color(C_NEW), Some(Path::new(U)))],
        "(b)"
    );
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(PIC_FIT),
            set_picture(&a(), &slot_a(&a())),
            Call::SetColor(PIC_FILL),
            set_picture(&b(), &path(P)),
        ],
        "(b)"
    );

    // (c) A color beside "Don't change".
    let cfg = cfg_of(own_bg(), &[(a(), color_bg(C_NEW))]);
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    let engine = start!(world, at("12:00"));
    let calls = world.calls();
    assert_eq!(
        draws(&calls),
        vec![draw(&a(), drawn_color(C_NEW), Some(Path::new(U)))],
        "(c)"
    );
    assert_eq!(mutations(&calls), vec![set_picture(&a(), &slot_a(&a()))], "(c)");
    assert_eq!(last_of(engine.state(), &b()), Some(AppliedBackground::Own));
    assert_eq!(engine.state().own_background, Some(two_displays()));

    // (d) The same color on every display: native.
    let cfg = cfg_of(color_bg(C_LIGHT), &[(a(), color_bg(C_LIGHT))]);
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    let _engine = start!(world, at("12:00"));
    let calls = world.calls();
    assert_eq!(
        mutations(&calls),
        vec![clear_picture(&a()), clear_picture(&b()), Call::SetColor(C_LIGHT),],
        "(d)"
    );
    assert_eq!(draws(&calls), Vec::<Call>::new(), "(d)");

    // (e) A color beside a held display.
    let cfg = cfg_of(slides_bg(MISSING), &[(a(), color_bg(C_NEW))]);
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    let _engine = start!(world, at("12:00"));
    let calls = world.calls();
    assert_eq!(
        draws(&calls),
        vec![draw(&a(), drawn_color(C_NEW), Some(Path::new(U)))],
        "(e)"
    );
    assert_eq!(mutations(&calls), vec![set_picture(&a(), &slot_a(&a()))], "(e)");
}

#[test]
fn one_operation_per_display_by_precedence() {
    let d = key("D");
    let screen = desktop_of(
        &[(a(), None), (b(), None), (c(), None), (d.clone(), None)],
        ORIG_FIT,
        RED,
    );
    let saved = desktop_of(
        &[
            (a(), Some(U)),
            (b(), Some(U2)),
            (c(), Some(U3)),
            (d.clone(), None),
        ],
        ORIG_FIT,
        ORIG_COLOR,
    );
    let mut state = State {
        own_background: Some(saved.clone()),
        ..State::default()
    };
    state.last_applied.theme = Some(Theme::Light);
    for display in [a(), b(), c(), d.clone()] {
        state.last_applied.backgrounds.insert(display, applied_color(RED));
    }
    let cfg = cfg_of(
        color_bg(RED),
        &[
            (a(), color_bg(BLUE)),
            (b(), picture_look(P, Fit::Center, RED)),
            (d.clone(), slides_bg(MISSING)),
        ],
    );
    let world = World::seeded(&cfg, &state, screen);
    let engine = start!(world, at("12:00"));
    let calls = world.calls();
    assert_eq!(
        draws(&calls),
        vec![
            draw(&a(), drawn_color(BLUE), None),
            draw(&c(), drawn_color(RED), None),
            draw(&d, drawn_color(RED), None),
        ]
    );
    assert_eq!(
        mutations(&calls),
        vec![
            set_picture(&a(), &slot_a(&a())),
            set_picture(&c(), &slot_a(&c())),
            set_picture(&d, &slot_a(&d)),
            set_picture(&b(), &path(P)),
        ]
    );
    let (_, before) = write_before_first_change(&world, &calls);
    assert_eq!(before.last_applied.unfinished, BTreeSet::from([a(), b()]));
    let state = engine.state();
    assert_eq!(last_of(state, &a()), Some(applied_color(BLUE)));
    assert_eq!(
        last_of(state, &b()),
        Some(applied_picture(&path(P), Fit::Center, RED))
    );
    assert_eq!(last_of(state, &c()), Some(applied_color(RED)));
    assert_eq!(last_of(state, &d), Some(applied_color(RED)));
    assert!(state.last_applied.unfinished.is_empty());
    assert_eq!(state.own_background, Some(saved));
    assert!(
        shown!(engine).contains(&Problem::FolderMissing(own_setting(&d, Theme::Light))),
        "{:?}",
        shown!(engine)
    );
}

#[test]
fn first_mixed_snapshot_covers_a_bare_own_display() {
    let screen = desktop_of(&[(a(), None), (b(), Some(U2))], ORIG_FIT, ORIG_COLOR);
    let cfg = cfg_of(picture_bg(P), &[(a(), own_bg())]);
    let world = World::new(Some(&cfg), Some(&State::default()), screen.clone());
    let engine = start!(world, at("12:00"));
    let calls = world.calls();
    assert_eq!(draws(&calls), vec![draw(&a(), drawn_color(ORIG_COLOR), None)]);
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(PIC_FIT),
            set_picture(&a(), &slot_a(&a())),
            Call::SetColor(PIC_FILL),
            set_picture(&b(), &path(P)),
        ]
    );
    assert_eq!(last_of(engine.state(), &a()), Some(AppliedBackground::Own));
    assert!(!engine.state().last_applied.unfinished.contains(&a()));
    assert_eq!(engine.state().own_background, Some(screen));
    let own_a = own_setting(&a(), Theme::Light);
    assert!(
        !shown!(engine)
            .iter()
            .any(|problem| problem.check() == Check::OwnBackground(own_a.clone())),
        "{:?}",
        shown!(engine)
    );
    let (_, before) = write_before_first_change(&world, &calls);
    assert_eq!(before.last_applied.unfinished, BTreeSet::from([a(), b()]));
}

/// The shared fit and fill become Tile/C_OTHER; A's own interval becomes six minutes, so A
/// refreshes (and fails while DAY is gone).
fn shared_look_edit(config: &Config) -> Config {
    let mut edited = config.clone();
    edited.light.background.picture_slideshow.fit = Fit::Tile;
    edited.light.background.picture_slideshow.fill = C_OTHER;
    let own = edited
        .displays
        .get_mut(&a())
        .and_then(|entry| entry.light.as_mut())
        .unwrap();
    own.background.picture_slideshow.interval_minutes = Interval::new(6).unwrap();
    edited
}

#[test]
fn held_display_draws_a_differing_look() {
    use yaw_core::engine::Message;

    let cfg = cfg_of(slides_bg(NIGHT), &[(a(), slides_bg(DAY))]);
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    let mut engine = start!(world, at("12:00"));
    world.take();

    world.folder.remove(&path(DAY));
    let edited = shared_look_edit(engine.config());
    engine.handle(Message::Settings(edited), &at("12:01"));
    let calls = world.take();
    assert_eq!(
        draws(&calls),
        vec![draw(
            &b(),
            drawn_picture(Path::new(X), Fit::Tile, C_OTHER),
            Some(Path::new(X))
        )]
    );
    assert_eq!(mutations(&calls), vec![set_picture(&b(), &slot_a(&b()))]);
    assert_eq!(
        last_of(engine.state(), &b()),
        Some(applied_picture(&path(X), Fit::Tile, C_OTHER))
    );

    engine.handle(Message::NextBackground, &at("12:02"));
    let calls = world.take();
    assert_eq!(
        draws(&calls),
        vec![draw(
            &b(),
            drawn_picture(&night("d.jpg"), Fit::Tile, C_OTHER),
            Some(&slot_a(&b()))
        )]
    );
    assert_eq!(mutations(&calls), vec![set_picture(&b(), &slot_b(&b()))]);

    world.folder.put(&path(DAY), vec![day("a.jpg"), day("b.jpg")]);
    engine.handle(Message::Tick, &at("12:03"));
    let calls = world.take();
    assert_eq!(draws(&calls), Vec::<Call>::new());
    assert_eq!(mutations(&calls), Vec::<Call>::new());
}

#[test]
fn drawn_files_are_used_in_turn() {
    use yaw_core::engine::Message;

    let cfg = cfg_of(picture_bg(P), &[(a(), own_picture(X))]);
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    let mut engine = start!(world, at("12:00"));
    world.take();

    let edited = set_own(
        engine.config().clone(),
        &a(),
        Theme::Light,
        Some(own_picture(&d_night())),
    );
    engine.handle(Message::Settings(edited), &at("12:01"));
    let calls = world.take();
    assert_eq!(
        draws(&calls),
        vec![draw(
            &a(),
            drawn_picture(&night("d.jpg"), A_FIT, A_FILL),
            Some(&slot_a(&a()))
        )]
    );
    assert_eq!(mutations(&calls), vec![set_picture(&a(), &slot_b(&a()))]);

    let back = set_own(engine.config().clone(), &a(), Theme::Light, Some(own_picture(X)));
    engine.handle(Message::Settings(back), &at("12:02"));
    let calls = world.take();
    assert_eq!(
        draws(&calls),
        vec![draw(
            &a(),
            drawn_picture(Path::new(X), A_FIT, A_FILL),
            Some(&slot_b(&a()))
        )]
    );
    assert_eq!(mutations(&calls), vec![set_picture(&a(), &slot_a(&a()))]);
}

#[test]
fn drawn_files_are_never_the_users() {
    use yaw_core::engine::Message;

    // (a) "Don't change" after a drawn picture restores the user's saved picture.
    let cfg = cfg_of(picture_bg(P), &[(a(), own_picture(X))]);
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    let mut engine = start!(world, at("12:00"));
    world.take();
    let own = set_own(engine.config().clone(), &a(), Theme::Light, Some(own_bg()));
    engine.handle(Message::Settings(own), &at("12:01"));
    let calls = world.take();
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(PIC_FIT),
            Call::SetColor(PIC_FILL),
            set_picture(&a(), &path(U)),
        ],
        "(a)"
    );
    assert_eq!(draws(&calls), Vec::<Call>::new(), "(a)");
    assert_eq!(engine.state().own_background, Some(two_displays()));
    assert_eq!(last_of(engine.state(), &a()), Some(AppliedBackground::Own));

    // (b) A drawn file on screen is never saved as the user's picture.
    let drawn = slot_a(&a()).to_string_lossy().into_owned();
    let screen = desktop_of(&[(a(), Some(&drawn)), (b(), Some(U2))], ORIG_FIT, ORIG_COLOR);
    let cfg = cfg_of(picture_bg(P), &[(a(), own_bg())]);
    let world = World::new(Some(&cfg), Some(&State::default()), screen);
    let engine = start!(world, at("12:00"));
    let calls = world.calls();
    assert_eq!(
        engine.state().own_background,
        Some(OwnBackground {
            pictures: std::collections::BTreeMap::from([(b(), Some(path(U2)))]),
            fit: ORIG_FIT,
            color: ORIG_COLOR,
            rotation: None,
        }),
        "(b)"
    );
    assert_eq!(last_of(engine.state(), &a()), Some(AppliedBackground::Own));
    assert_eq!(
        draws(&calls),
        vec![draw(&a(), drawn_color(ORIG_COLOR), Some(&slot_a(&a())))],
        "(b)"
    );
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(PIC_FIT),
            set_picture(&a(), &slot_b(&a())),
            Call::SetColor(PIC_FILL),
            set_picture(&b(), &path(P)),
        ],
        "(b)"
    );
}

#[test]
fn a_changed_picture_drawn_under_a_look_change_stays_a_change() {
    use yaw_core::engine::Message;
    use yaw_core::interfaces::{Failure, FailureCause};

    const MOON: &str = "C:/Users/you/Pictures/Single/moon.jpg";
    let cfg = cfg_of(slides_bg(DAY), &[(b(), picture_look(P, SLIDE_FIT, SLIDE_FILL))]);
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    world.folder.put(
        &path(DAY),
        vec![day("a.jpg"), day("b.jpg"), day("c.jpg"), day("d.jpg")],
    );
    let mut engine = start!(world, at("12:00"));
    assert_eq!(shows(&world, &b()), Some(path(P)), "B native");
    let b_last = last_of(engine.state(), &b());

    // One edit changes the shared fit and B's picture; B's drawing then fails at output.
    world.set_check(&path(MOON), Ok(PictureFormat::Jpeg));
    let mut edited = engine.config().clone();
    edited.light.background.picture_slideshow.fit = Fit::Fill;
    let own_b = edited.displays.get_mut(&b()).unwrap().light.as_mut().unwrap();
    own_b.background.picture.path = Some(path(MOON));
    world.take();
    world.fail(Op::Draw, Failure::short_lived(FailureCause::Other));
    engine.handle(Message::Settings(edited), &at("12:01"));
    let calls = world.take();
    assert_eq!(
        draws(&calls),
        vec![draw(
            &b(),
            drawn_picture(&path(MOON), SLIDE_FIT, SLIDE_FILL),
            Some(&path(P))
        )]
    );
    assert!(
        engine.state().last_applied.unfinished.is_empty(),
        "a failed change stays finished: {:?}",
        engine.state().last_applied.unfinished
    );
    assert_eq!(last_of(engine.state(), &b()), b_last);
}
