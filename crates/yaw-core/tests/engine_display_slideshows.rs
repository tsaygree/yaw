#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! A display's own slideshows (DESIGN.md §6.3, §6.7): each has its own position, timer and round in
//! the display's slots, moves on its own deadline, on Next and on theme activation (also while
//! locked); a paused Next moves only slideshow displays and keeps the others' look; while a display
//! is held, Windows' fit and color stay and a display whose look differs
//! is drawn. One scan per folder and message serves every setting, and each setting gets its
//! own folder, HDR, WebP and skipped-picture problems.
//!
//! The engine is imported inside each test (its macros too). All data is synthetic.

#[macro_use]
mod engine_support;

use std::num::NonZeroU32;
use std::path::PathBuf;

use engine_support::*;
use yaw_core::appearance::{Color, Fit, Theme};
use yaw_core::config::{Background, Interval};
use yaw_core::contract::PictureCount;
use yaw_core::fakes::{Call, Op};
use yaw_core::interfaces::{Failure, FailureCause, WebpDecoder};
use yaw_core::problems::Problem;
use yaw_core::state::State;

const MISSING: &str = "C:/Users/you/Pictures/Missing";
const MIXED: &str = "C:/Users/you/Pictures/Mixed";
const RED: Color = Color::rgb(0xFF, 0x00, 0x00);

fn every(mut background: Background, minutes: u32) -> Background {
    background.picture_slideshow.interval_minutes = Interval::new(minutes).unwrap();
    background.color_slideshow.interval_minutes = Interval::new(minutes).unwrap();
    background
}

fn one() -> NonZeroU32 {
    NonZeroU32::MIN
}

fn mixed(name: &str) -> PathBuf {
    path(&format!("{MIXED}/{name}"))
}

fn missing(name: &str) -> PathBuf {
    path(&format!("{MISSING}/{name}"))
}

#[test]
fn own_picture_positions_and_timers_are_independent() {
    use yaw_core::engine::Message;

    let cfg = set_own(
        set_own(
            set_bg(config(), Theme::Light, slides_bg(SINGLE)),
            &a(),
            Theme::Light,
            Some(every(slides_bg(DAY), 2)),
        ),
        &b(),
        Theme::Light,
        Some(slides_bg(NIGHT)),
    );
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    let mut engine = start!(world, at("12:00"));
    assert_eq!(
        picture_slot(engine.state(), &a(), Theme::Light),
        Some(shown_since(day("a.jpg"), &at("12:00"))),
        "A's own slideshow position"
    );
    assert_eq!(
        picture_slot(engine.state(), &b(), Theme::Light),
        Some(shown_since(night("c.jpg"), &at("12:00")))
    );
    assert_eq!(shared_slot(engine.state(), Theme::Light), Default::default());
    assert_eq!(
        count(&world.take(), &scan(SINGLE, false)),
        0,
        "the shared slideshow isn't computed"
    );

    engine.handle(Message::Tick, &at("12:01:30"));
    assert_eq!(engine.next_check(), at("12:02").timestamp(), "A's deadline");
    world.take();

    engine.handle(Message::Tick, &at("12:02"));
    let calls = world.take();
    assert_eq!(set_pictures_of(&calls), vec![set_picture(&a(), &day("b.jpg"))]);
    assert_eq!(
        picture_slot(engine.state(), &a(), Theme::Light),
        Some(shown_since(day("b.jpg"), &at("12:02")))
    );
    assert_eq!(
        picture_slot(engine.state(), &b(), Theme::Light),
        Some(shown_since(night("c.jpg"), &at("12:00"))),
        "B's own timer is separate"
    );
    assert_eq!(count(&calls, &scan(SINGLE, false)), 0);
    assert_eq!(shared_slot(engine.state(), Theme::Light), Default::default());
    assert_eq!(&world.state_on_disk(), engine.state());
}

#[test]
fn own_color_positions_restart_independently() {
    use yaw_core::engine::Message;

    let cfg = set_own(
        set_own(
            set_own(
                config(),
                &a(),
                Theme::Light,
                Some(every(color_slides_bg(&[C_LIGHT, C_NEW]), 3)),
            ),
            &b(),
            Theme::Light,
            Some(color_slides_bg(&[C_DARK, C_OTHER])),
        ),
        &a(),
        Theme::Dark,
        Some(color_slides_bg(&[C_OTHER, C_DARK])),
    );
    let cfg = set_own(cfg, &b(), Theme::Dark, Some(color_bg(C_NEW)));
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    let mut engine = start!(world, at("12:00"));
    assert_eq!(
        color_slot(engine.state(), &a(), Theme::Light),
        Some(shown_since(C_LIGHT, &at("12:00"))),
        "A's own color position"
    );
    assert_eq!(
        color_slot(engine.state(), &b(), Theme::Light),
        Some(shown_since(C_DARK, &at("12:00")))
    );
    assert_eq!(last_of(engine.state(), &a()), Some(applied_color(C_LIGHT)));
    assert_eq!(last_of(engine.state(), &b()), Some(applied_color(C_DARK)));
    assert_eq!(
        world.desktop().color,
        ORIG_COLOR,
        "different colors are drawn; Windows' color stays"
    );
    assert_eq!(count_op(&world.take(), Op::Scan), 0);

    engine.handle(Message::NextBackground, &at("12:01"));
    assert_eq!(
        color_slot(engine.state(), &a(), Theme::Light),
        Some(shown_since(C_NEW, &at("12:01")))
    );
    assert_eq!(
        color_slot(engine.state(), &b(), Theme::Light),
        Some(shown_since(C_OTHER, &at("12:01")))
    );
    assert_eq!(last_of(engine.state(), &a()), Some(applied_color(C_NEW)));
    assert_eq!(last_of(engine.state(), &b()), Some(applied_color(C_OTHER)));
    assert_eq!(
        world.desktop().color,
        ORIG_COLOR,
        "different colors are drawn; Windows' color stays"
    );
    assert_eq!(count_op(&world.take(), Op::Scan), 0);
    let before = engine.state().clone();
    drop(engine);

    // A restart before the deadlines changes nothing.
    let mut engine = start!(world, at("12:02"));
    let calls = world.take();
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(world.state_writes(), Vec::new());
    assert_eq!(engine.state(), &before);
    assert_eq!(count_op(&calls, Op::Scan), 0);

    // Dark activation uses A's own Dark slot.
    engine.handle(Message::Tick, &at("17:00"));
    assert_eq!(
        color_slot(engine.state(), &a(), Theme::Dark),
        Some(shown_since(C_OTHER, &at("17:00")))
    );
    assert_eq!(
        color_slot(engine.state(), &a(), Theme::Light),
        Some(shown_since(C_NEW, &at("12:01"))),
        "the Light position stays"
    );
    assert_eq!(last_of(engine.state(), &a()), Some(applied_color(C_OTHER)));
    assert_eq!(last_of(engine.state(), &b()), Some(applied_color(C_NEW)));
    assert_eq!(
        world.desktop().color,
        ORIG_COLOR,
        "different colors are drawn; Windows' color stays"
    );
    assert_eq!(count_op(&world.take(), Op::Scan), 0);
}

#[test]
fn next_steps_each_connected_slideshow_only() {
    use yaw_core::engine::Message;

    let d = key("D");
    let cfg = set_own(
        set_own(
            set_own(
                set_bg(config(), Theme::Light, slides_bg(NIGHT)),
                &a(),
                Theme::Light,
                Some(slides_bg(DAY)),
            ),
            &c(),
            Theme::Light,
            Some(picture_bg(P)),
        ),
        &d,
        Theme::Light,
        Some(slides_bg(DAY)),
    );
    let cfg = set_own(cfg, &a(), Theme::Dark, Some(slides_bg(NIGHT)));
    let mut state = State::default();
    state
        .slideshows
        .displays
        .entry(d.clone())
        .or_default()
        .light
        .picture = shown_since(day("b.jpg"), &at("11:00"));
    let d_slot = display_slot(&state, &d, Theme::Light);
    let world = World::seeded(&cfg, &state, three_displays());
    let mut engine = start!(world, at("12:00"));
    assert_eq!(
        picture_slot(engine.state(), &a(), Theme::Light),
        Some(shown_since(day("a.jpg"), &at("12:00"))),
        "A's own slideshow position"
    );
    assert_eq!(
        shared_slot(engine.state(), Theme::Light).picture,
        shown_since(night("c.jpg"), &at("12:00"))
    );
    assert_eq!(
        last_of(engine.state(), &c()),
        Some(applied_picture(&path(P), PIC_FIT, PIC_FILL))
    );
    world.take();

    engine.handle(Message::NextBackground, &at("12:01"));
    let calls = world.take();
    assert_eq!(
        set_pictures_of(&calls),
        vec![
            set_picture(&a(), &day("b.jpg")),
            set_picture(&b(), &night("d.jpg")),
        ]
    );
    assert_eq!(calls_on(&calls, &c()), Vec::<Call>::new(), "C has no slideshow");
    assert_eq!(
        picture_slot(engine.state(), &a(), Theme::Light),
        Some(shown_since(day("b.jpg"), &at("12:01")))
    );
    assert_eq!(
        shared_slot(engine.state(), Theme::Light).picture,
        shown_since(night("d.jpg"), &at("12:01"))
    );
    assert_eq!(
        display_slot(engine.state(), &d, Theme::Light),
        d_slot,
        "disconnected D stays"
    );
    assert_eq!(
        display_slot(engine.state(), &a(), Theme::Dark).map(|slot| slot.picture),
        Some(Default::default()),
        "A's Dark slideshow isn't in use"
    );
}

#[test]
fn paused_next_keeps_the_actual_look() {
    use yaw_core::engine::Message;
    use yaw_core::manual_control::{Action, PauseKind};

    let mut own_a = picture_bg(P);
    own_a.picture.fit = Fit::Fit;
    own_a.picture.fill = RED;
    let mut shared = slides_bg(DAY);
    shared.picture_slideshow.fit = Fit::Fill;
    shared.picture_slideshow.fill = Color::WHITE;
    let cfg = set_own(
        set_bg(config(), Theme::Light, shared),
        &a(),
        Theme::Light,
        Some(own_a),
    );
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    let mut engine = start!(world, at("12:00"));
    let a_applied = applied_picture(&path(P), Fit::Fit, RED);
    assert_eq!(
        last_of(engine.state(), &a()),
        Some(a_applied.clone()),
        "A shows its own picture"
    );
    assert_eq!(
        (world.desktop().fit, world.desktop().color),
        (Fit::Fill, Color::WHITE)
    );
    let a_shows = world.desktop().pictures.get(&a()).cloned();
    world.take();

    engine.handle(
        Message::Control(Action::Pause(PauseKind::UntilResumed)),
        &at("12:01"),
    );
    let mut edited_a = picture_bg(&format!("{NIGHT}/d.jpg"));
    edited_a.picture.fit = Fit::Tile;
    edited_a.picture.fill = C_OTHER;
    let edited = set_own(engine.config().clone(), &a(), Theme::Light, Some(edited_a));
    engine.handle(Message::Settings(edited), &at("12:02"));
    assert_eq!(
        mutations(&world.take()),
        Vec::<Call>::new(),
        "paused: nothing applies"
    );

    engine.handle(Message::NextBackground, &at("12:03"));
    let calls = world.take();
    assert_eq!(set_pictures_of(&calls), vec![set_picture(&b(), &day("b.jpg"))]);
    assert_eq!(global_calls(&calls), Vec::<Call>::new(), "no fit or color change");
    assert_eq!(
        (world.desktop().fit, world.desktop().color),
        (Fit::Fill, Color::WHITE)
    );
    assert_eq!(
        world.desktop().pictures.get(&a()).cloned(),
        a_shows,
        "A keeps what it shows"
    );
    assert_eq!(
        last_of(engine.state(), &a()),
        Some(a_applied),
        "A's pending edit waits"
    );
    assert_eq!(
        last_of(engine.state(), &b()),
        Some(applied_picture(&day("b.jpg"), Fit::Fill, Color::WHITE))
    );
    assert!(engine.state().last_applied.unfinished.is_empty());

    engine.handle(Message::Control(Action::Resume), &at("12:04"));
    let calls = world.take();
    let pictures = set_pictures_of(&calls);
    assert!(
        matches!(pictures.as_slice(), [Call::SetPicture { display, picture }] if *display == a() && *picture != night("d.jpg")),
        "A's own Tile look is drawn: {pictures:?}"
    );
    assert_eq!(
        last_of(engine.state(), &a()),
        Some(applied_picture(&night("d.jpg"), Fit::Tile, C_OTHER))
    );
}

/// What `display` shows.
fn shows(world: &World, display: &yaw_core::state::DisplayKey) -> Option<PathBuf> {
    world.desktop().pictures.get(display).cloned().flatten()
}

#[test]
fn paused_next_holds_a_follower_of_a_shared_single_picture() {
    use yaw_core::engine::Message;
    use yaw_core::manual_control::{Action, PauseKind};

    let mut own_a = slides_bg(DAY);
    own_a.picture_slideshow.fit = PIC_FIT;
    own_a.picture_slideshow.fill = PIC_FILL;
    let cfg = set_own(
        set_bg(config(), Theme::Light, picture_bg(P)),
        &a(),
        Theme::Light,
        Some(own_a),
    );
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    let mut engine = start!(world, at("12:00"));
    assert_eq!(shows(&world, &a()), Some(day("a.jpg")));
    assert_eq!(shows(&world, &b()), Some(path(P)));
    world.take();

    engine.handle(
        Message::Control(Action::Pause(PauseKind::UntilResumed)),
        &at("12:01"),
    );
    let edited = set_bg(
        engine.config().clone(),
        Theme::Light,
        picture_bg(&format!("{NIGHT}/c.jpg")),
    );
    engine.handle(Message::Settings(edited), &at("12:02"));
    assert_eq!(
        mutations(&world.take()),
        Vec::<Call>::new(),
        "paused: nothing applies"
    );

    // Next moves A's slideshow only; B, following the shared single picture, is held.
    engine.handle(Message::NextBackground, &at("12:03"));
    let calls = world.take();
    assert_eq!(
        set_pictures_of(&calls),
        vec![set_picture(&a(), &day("b.jpg"))],
        "{calls:?}"
    );
    assert_eq!(shows(&world, &b()), Some(path(P)), "B held");
    assert_eq!(
        last_of(engine.state(), &b()),
        Some(applied_picture(&path(P), PIC_FIT, PIC_FILL))
    );

    engine.handle(Message::Control(Action::Resume), &at("12:04"));
    let calls = world.take();
    assert_eq!(
        set_pictures_of(&calls),
        vec![set_picture(&b(), &night("c.jpg"))],
        "resume applies the edit"
    );
}

/// A's own slideshow of DAY and B's shared slideshow of NIGHT, both with the slideshow look.
fn deferred_look() -> World {
    let cfg = set_own(
        set_bg(config(), Theme::Light, slides_bg(NIGHT)),
        &a(),
        Theme::Light,
        Some(slides_bg(DAY)),
    );
    World::new(Some(&cfg), Some(&State::default()), two_displays())
}

/// The shared fit and fill become Tile/C_OTHER; A's own interval becomes six minutes, so A
/// refreshes (and fails while DAY is gone).
fn shared_look_edit(config: &yaw_core::config::Config) -> yaw_core::config::Config {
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

    let world = deferred_look();
    let mut engine = start!(world, at("12:00"));
    assert_eq!(
        picture_slot(engine.state(), &a(), Theme::Light),
        Some(shown_since(day("a.jpg"), &at("12:00"))),
        "A's own slideshow position"
    );
    let slide_b = applied_picture(&night("c.jpg"), SLIDE_FIT, SLIDE_FILL);
    assert_eq!(last_of(engine.state(), &b()), Some(slide_b.clone()));
    world.take();

    world.folder.remove(&path(DAY));
    let edited = shared_look_edit(engine.config());
    engine.handle(Message::Settings(edited), &at("12:01"));
    let calls = world.take();
    assert_eq!(
        global_calls(&calls),
        Vec::<Call>::new(),
        "no fit or color while A is held"
    );
    let on_b = calls_on(&calls, &b());
    assert!(
        matches!(on_b.as_slice(), [Call::SetPicture { picture, .. }] if *picture != night("c.jpg")),
        "B's new look is drawn: {on_b:?}"
    );
    assert_eq!(
        last_of(engine.state(), &b()),
        Some(applied_picture(&night("c.jpg"), Fit::Tile, C_OTHER))
    );
    assert!(shown!(engine).contains(&Problem::FolderMissing(own_setting(&a(), Theme::Light))));

    engine.handle(Message::NextBackground, &at("12:02"));
    let calls = world.take();
    let on_b = calls_on(&calls, &b());
    assert!(
        matches!(on_b.as_slice(), [Call::SetPicture { picture, .. }] if *picture != night("d.jpg")),
        "B's next picture is drawn: {on_b:?}"
    );
    assert_eq!(global_calls(&calls), Vec::<Call>::new());
    assert_eq!(
        last_of(engine.state(), &b()),
        Some(applied_picture(&night("d.jpg"), Fit::Tile, C_OTHER)),
        "recorded with its own look"
    );
    assert_eq!(
        last_of(engine.state(), &a()),
        Some(applied_picture(&day("a.jpg"), SLIDE_FIT, SLIDE_FILL))
    );
    assert_eq!(
        (world.desktop().fit, world.desktop().color),
        (SLIDE_FIT, SLIDE_FILL)
    );

    world.folder.put(&path(DAY), vec![day("a.jpg"), day("b.jpg")]);
    engine.handle(Message::Tick, &at("12:03"));
    let calls = world.take();
    assert_eq!(mutations(&calls), Vec::<Call>::new(), "nothing is waiting");
    assert_eq!(
        last_of(&world.state_on_disk(), &b()),
        Some(applied_picture(&night("d.jpg"), Fit::Tile, C_OTHER))
    );
    assert!(!shown!(engine).contains(&Problem::FolderMissing(own_setting(&a(), Theme::Light))));
}

#[test]
fn drawn_look_survives_restart() {
    use yaw_core::engine::Message;

    let world = deferred_look();
    let mut engine = start!(world, at("12:00"));
    assert_eq!(
        picture_slot(engine.state(), &a(), Theme::Light),
        Some(shown_since(day("a.jpg"), &at("12:00"))),
        "A's own slideshow position"
    );
    world.folder.remove(&path(DAY));
    let edited = shared_look_edit(engine.config());
    engine.handle(Message::Settings(edited), &at("12:01"));
    engine.handle(Message::NextBackground, &at("12:02"));
    let drawn = applied_picture(&night("d.jpg"), Fit::Tile, C_OTHER);
    assert_eq!(last_of(engine.state(), &b()), Some(drawn.clone()));
    let desktop = world.desktop();
    drop(engine);
    world.take();

    // A restart while A is still held: no fit or color call, nothing written.
    let mut engine = start!(world, at("12:02:30"));
    let calls = world.take();
    assert_eq!(global_calls(&calls), Vec::<Call>::new());
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(world.state_writes(), Vec::new());
    assert_eq!(last_of(engine.state(), &b()), Some(drawn));
    assert_eq!(world.desktop(), desktop);

    world.folder.put(&path(DAY), vec![day("a.jpg"), day("b.jpg")]);
    engine.handle(Message::Tick, &at("12:03"));
    let calls = world.take();
    assert_eq!(
        mutations(&calls),
        Vec::<Call>::new(),
        "B already shows its own look"
    );
    assert_eq!(
        last_of(&world.state_on_disk(), &b()),
        Some(applied_picture(&night("d.jpg"), Fit::Tile, C_OTHER))
    );
}

#[test]
fn locked_movement_deadlines_and_activation() {
    use yaw_core::engine::Message;

    let cfg = set_own(
        set_own(
            set_bg(
                set_bg(config(), Theme::Light, slides_bg(NIGHT)),
                Theme::Dark,
                color_bg(C_DARK),
            ),
            &a(),
            Theme::Light,
            Some(slides_bg(DAY)),
        ),
        &a(),
        Theme::Dark,
        Some(slides_bg(NIGHT)),
    );
    let mut state = State::default();
    state.slideshows.displays.entry(a()).or_default().dark.picture =
        shown_since(night("c.jpg"), &at("16:00"));
    let world = World::seeded(&cfg, &state, two_displays());
    let mut engine = start!(world, at("16:50"));
    assert_eq!(
        picture_slot(engine.state(), &a(), Theme::Light),
        Some(shown_since(day("a.jpg"), &at("16:50"))),
        "A's own Light position"
    );
    let shared_light = shared_slot(engine.state(), Theme::Light);
    assert_eq!(shared_light.picture, shown_since(night("c.jpg"), &at("16:50")));
    engine.handle(Message::Locked, &at("16:51"));
    world.take();

    // Locked: due slideshows don't move, and their deadlines don't wake YAW.
    engine.handle(Message::Tick, &at("16:56"));
    assert_eq!(mutations(&world.take()), Vec::<Call>::new());
    assert_eq!(
        picture_slot(engine.state(), &a(), Theme::Light),
        Some(shown_since(day("a.jpg"), &at("16:50")))
    );
    assert_eq!(shared_slot(engine.state(), Theme::Light), shared_light);
    assert_eq!(engine.next_check(), at("16:57").timestamp());

    // Next still moves both.
    engine.handle(Message::NextBackground, &at("16:57"));
    let calls = world.take();
    assert_eq!(
        set_pictures_of(&calls),
        vec![
            set_picture(&a(), &day("b.jpg")),
            set_picture(&b(), &night("d.jpg")),
        ]
    );
    assert_eq!(
        picture_slot(engine.state(), &a(), Theme::Light),
        Some(shown_since(day("b.jpg"), &at("16:57")))
    );

    // Dark activation while locked steps A's overdue own Dark slideshow.
    engine.handle(Message::Tick, &at("17:00"));
    assert_eq!(
        picture_slot(engine.state(), &a(), Theme::Dark),
        Some(shown_since(night("d.jpg"), &at("17:00")))
    );
    assert_eq!(
        picture_slot(engine.state(), &a(), Theme::Light),
        Some(shown_since(day("b.jpg"), &at("16:57")))
    );
    assert_eq!(last_of(engine.state(), &b()), Some(applied_color(C_DARK)));
    world.take();

    engine.handle(Message::Tick, &at("17:04:30"));
    assert_eq!(
        engine.next_check(),
        at("17:05:30").timestamp(),
        "locked: the safety check"
    );
    engine.handle(Message::Unlocked, &at("17:04:30"));
    assert_eq!(engine.next_check(), at("17:05").timestamp(), "A's own deadline");
    assert!(engine.next_check() > at("17:04:30").timestamp());
    engine.handle(Message::Locked, &at("17:04:40"));
    world.take();

    engine.handle(Message::Tick, &at("17:06"));
    assert_eq!(mutations(&world.take()), Vec::<Call>::new());
    assert_eq!(
        picture_slot(engine.state(), &a(), Theme::Dark),
        Some(shown_since(night("d.jpg"), &at("17:00"))),
        "an ordinary locked Tick doesn't move the active slideshow"
    );
}

#[test]
fn shared_and_own_scan_cache_share_success() {
    use yaw_core::engine::Message;

    let cfg = set_own(
        set_bg(config(), Theme::Light, slides_bg(DAY)),
        &a(),
        Theme::Light,
        Some(slides_bg(DAY)),
    );
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    let mut engine = start!(world, at("12:00"));
    assert_eq!(
        picture_slot(engine.state(), &a(), Theme::Light),
        Some(shown_since(day("a.jpg"), &at("12:00"))),
        "A's own slideshow position"
    );
    let calls = world.take();
    assert_eq!(count(&calls, &scan(DAY, false)), 1, "one scan for both settings");
    assert_eq!(
        count(&calls, &Call::Check(day("a.jpg"))),
        1,
        "one check per picture"
    );
    assert_eq!(
        shared_slot(engine.state(), Theme::Light).picture,
        shown_since(day("a.jpg"), &at("12:00"))
    );

    engine.handle(Message::NextBackground, &at("12:01"));
    let calls = world.take();
    assert_eq!(count(&calls, &scan(DAY, false)), 1);
    assert_eq!(count(&calls, &Call::Check(day("b.jpg"))), 1);
    assert_eq!(
        picture_slot(engine.state(), &a(), Theme::Light),
        Some(shown_since(day("b.jpg"), &at("12:01")))
    );
    assert_eq!(
        shared_slot(engine.state(), Theme::Light).picture,
        shown_since(day("b.jpg"), &at("12:01"))
    );
}

#[test]
fn different_folders_scan_separately() {
    let mut with_subfolders = slides_bg(DAY);
    with_subfolders.picture_slideshow.include_subfolders = true;
    let cfg = set_own(
        set_own(
            set_bg(config(), Theme::Light, slides_bg(NIGHT)),
            &a(),
            Theme::Light,
            Some(slides_bg(DAY)),
        ),
        &c(),
        Theme::Light,
        Some(with_subfolders),
    );
    let world = World::new(Some(&cfg), Some(&State::default()), three_displays());
    let engine = start!(world, at("12:00"));
    assert_eq!(
        picture_slot(engine.state(), &a(), Theme::Light),
        Some(shown_since(day("a.jpg"), &at("12:00"))),
        "A's own slideshow position"
    );
    let calls = world.take();
    assert_eq!(count(&calls, &scan(DAY, false)), 1);
    assert_eq!(count(&calls, &scan(NIGHT, false)), 1);
    assert_eq!(count(&calls, &scan(DAY, true)), 1);
    assert_eq!(count_op(&calls, Op::Scan), 3);
    assert_eq!(
        picture_slot(engine.state(), &c(), Theme::Light),
        Some(shown_since(day("a.jpg"), &at("12:00")))
    );
}

#[test]
fn scan_cache_failure_is_published_at_each_setting() {
    use yaw_core::engine::Message;

    let cfg = set_own(
        set_bg(config(), Theme::Light, slides_bg(MISSING)),
        &a(),
        Theme::Light,
        Some(slides_bg(MISSING)),
    );
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    let mut engine = start!(world, at("12:00"));
    let own_missing = Problem::FolderMissing(own_setting(&a(), Theme::Light));
    assert!(shown!(engine).contains(&own_missing), "{:?}", shown!(engine));
    assert!(shown!(engine).contains(&Problem::FolderMissing(light())));
    let calls = world.take();
    assert_eq!(count(&calls, &scan(MISSING, false)), 1, "one failed scan");
    assert_eq!(mutations(&calls), Vec::<Call>::new());

    world.folder.put(&path(MISSING), vec![missing("x.jpg")]);
    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_eq!(count(&calls, &scan(MISSING, false)), 1);
    assert!(!shown!(engine).contains(&own_missing));
    assert!(!shown!(engine).contains(&Problem::FolderMissing(light())));
    assert_eq!(
        set_pictures_of(&calls),
        vec![
            set_picture(&a(), &missing("x.jpg")),
            set_picture(&b(), &missing("x.jpg")),
        ]
    );
}

#[test]
fn own_counts_and_skips_do_not_pollute_shared() {
    let cfg = set_own(
        set_bg(config(), Theme::Light, slides_bg(NIGHT)),
        &a(),
        Theme::Light,
        Some(slides_bg(MIXED)),
    );
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    world.folder.put(
        &path(MIXED),
        vec![
            mixed("b_refused.jpg"),
            mixed("e.jpg"),
            mixed("f.jxr"),
            mixed("g.webp"),
        ],
    );
    world.set_check(
        &mixed("b_refused.jpg"),
        Err(Failure::lasting(FailureCause::Unsupported)),
    );
    world.folder.set_webp_decoder(Ok(WebpDecoder::Missing));
    let engine = start!(world, at("12:00"));
    let at_a = own_setting(&a(), Theme::Light);
    let shown = shown!(engine);
    assert!(
        shown.contains(&Problem::HdrNeedsNewerWindows(at_a.clone(), one())),
        "{shown:?}"
    );
    assert!(shown.contains(&Problem::WebpDecoderMissing(at_a.clone(), one())));
    assert!(shown.contains(&Problem::PicturesSkipped(at_a, one())));
    for problem in &shown {
        assert_ne!(
            problem.setting(),
            yaw_core::problems::Setting::Background(light()),
            "nothing at the shared setting: {problem:?}"
        );
    }
    assert_eq!(
        picture_slot(engine.state(), &a(), Theme::Light).and_then(|slot| slot.current.map(|s| s.item)),
        Some(mixed("e.jpg"))
    );
    assert_eq!(world.desktop().pictures.get(&a()), Some(&Some(mixed("e.jpg"))));
    let calls = world.take();
    assert_eq!(count(&calls, &Call::Check(mixed("e.jpg"))), 1, "probed once");
    assert_eq!(
        shared_slot(engine.state(), Theme::Light).picture,
        shown_since(night("c.jpg"), &at("12:00"))
    );
    assert_eq!(
        engine.snapshot(&at("12:00")).light.pictures,
        Some(PictureCount { pictures: 2, hdr: 0 }),
        "the shared count is NIGHT's"
    );
    assert_eq!(
        last_of(engine.state(), &b()),
        Some(applied_picture(&night("c.jpg"), SLIDE_FIT, SLIDE_FILL))
    );
}
