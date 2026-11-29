#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! A shared slideshow on several displays (DESIGN.md §6.3, §6.7). With "Different" and two or more
//! displays following it, the shared position is the dealer and each display's card lives in its
//! slot, stamped with the deal instant: a full deal gives distinct cards while values remain; a
//! joining or returning display gets a late card at the same instant; cards survive restarts and
//! unrelated edits as they are, duplicates included, until the next step. The display already
//! showing the dealer's card keeps it at the first deal. A lasting refusal replaces only the
//! refused card; a short-lived failure changes nothing. "Same" and a single display keep v1.
//!
//! The engine is imported inside each test (its macros too). All data is synthetic.

#[macro_use]
mod engine_support;

use std::num::NonZeroU32;
use std::path::PathBuf;

use engine_support::*;
use yaw_core::appearance::{Fit, Theme};
use yaw_core::config::{Config, Interval, Spread};
use yaw_core::fakes::{Call, Op};
use yaw_core::interfaces::{Failure, FailureCause};
use yaw_core::problems::Problem;
use yaw_core::state::{AppliedBackground, DisplayKey, OwnBackground, Shown, SlideshowState, State};

fn short() -> Failure {
    Failure::short_lived(FailureCause::Other)
}

fn refused() -> Failure {
    Failure::lasting(FailureCause::Unsupported)
}

/// The shared Light picture slideshow of DAY (spread Different by default).
fn spread() -> Config {
    set_bg(config(), Theme::Light, slides_bg(DAY))
}

/// `config` on `desktop` with DAY holding a, b, c and d.
fn four(config: &Config, desktop: OwnBackground) -> World {
    let world = World::new(Some(config), Some(&State::default()), desktop);
    world.folder.put(
        &path(DAY),
        vec![day("a.jpg"), day("b.jpg"), day("c.jpg"), day("d.jpg")],
    );
    world
}

fn s(name: &str, time: &str) -> SlideshowState<PathBuf> {
    shown_since(day(name), &at(time))
}

fn slot(state: &State, display: &DisplayKey) -> Option<SlideshowState<PathBuf>> {
    picture_slot(state, display, Theme::Light)
}

fn dealer(state: &State) -> SlideshowState<PathBuf> {
    shared_slot(state, Theme::Light).picture
}

fn shows(world: &World, display: &DisplayKey) -> Option<PathBuf> {
    world.desktop().pictures.get(display).cloned().flatten()
}

/// The slideshow's look on `name`.
fn slide(name: &str) -> AppliedBackground {
    applied_picture(&day(name), SLIDE_FIT, SLIDE_FILL)
}

/// A desktop of these displays' Day pictures with the slideshow's look.
fn showing(entries: &[(DisplayKey, &str)]) -> OwnBackground {
    OwnBackground {
        pictures: entries
            .iter()
            .map(|(display, name)| (display.clone(), Some(day(name))))
            .collect(),
        fit: SLIDE_FIT,
        color: SLIDE_FILL,
        rotation: None,
    }
}

/// Restart on the same fakes at `time` and assert that nothing changes: state, desktop, no call
/// that changes the desktop and no state write.
fn assert_restart_keeps(world: &World, state: &State, time: &str) {
    let desktop = world.desktop();
    world.take();
    let engine = start!(world, at(time));
    let calls = world.take();
    assert_eq!(
        mutations(&calls),
        Vec::<Call>::new(),
        "restart at {time}: no change"
    );
    assert_eq!(world.state_writes(), Vec::new(), "restart at {time}: no write");
    assert_eq!(engine.state(), state, "restart at {time}");
    assert_eq!(world.desktop(), desktop, "restart at {time}");
}

#[test]
fn different_deals_two_and_three_followers() {
    use yaw_core::engine::Message;

    let world = four(&spread(), two_displays());
    let mut engine = start!(world, at("12:00"));
    assert_eq!(slot(engine.state(), &a()), Some(s("a.jpg", "12:00")), "A's card");
    assert_eq!(slot(engine.state(), &b()), Some(s("b.jpg", "12:00")));
    assert_eq!(
        dealer(engine.state()),
        s("b.jpg", "12:00"),
        "the dealer holds the last card"
    );
    assert_eq!(shows(&world, &a()), Some(day("a.jpg")));
    assert_eq!(shows(&world, &b()), Some(day("b.jpg")));
    engine.handle(Message::Tick, &at("12:04:30"));
    assert_eq!(engine.next_check(), at("12:05").timestamp(), "one group deadline");

    let world = four(&spread(), three_displays());
    let engine = start!(world, at("12:00"));
    assert_eq!(slot(engine.state(), &a()), Some(s("a.jpg", "12:00")), "A's card");
    assert_eq!(slot(engine.state(), &b()), Some(s("b.jpg", "12:00")));
    assert_eq!(slot(engine.state(), &c()), Some(s("c.jpg", "12:00")));
    assert_eq!(dealer(engine.state()), s("c.jpg", "12:00"));
    assert_eq!(shows(&world, &c()), Some(day("c.jpg")));
    let calls = world.take();
    assert_eq!(
        set_pictures_of(&calls),
        vec![
            set_picture(&a(), &day("a.jpg")),
            set_picture(&b(), &day("b.jpg")),
            set_picture(&c(), &day("c.jpg")),
        ]
    );
}

#[test]
fn unchanged_tick_and_restart_keep_the_deal() {
    use yaw_core::engine::Message;

    let world = four(&spread(), three_displays());
    let mut engine = start!(world, at("12:00"));
    assert_eq!(slot(engine.state(), &a()), Some(s("a.jpg", "12:00")), "A's card");
    let state = engine.state().clone();
    world.take();

    engine.handle(Message::Tick, &at("12:01"));
    assert_eq!(mutations(&world.take()), Vec::<Call>::new());
    assert_eq!(world.state_writes(), Vec::new());
    assert_eq!(engine.state(), &state);
    drop(engine);

    assert_restart_keeps(&world, &state, "12:01:30");
    assert_restart_keeps(&world, &state, "12:02");
}

#[test]
fn a_tick_before_the_deadline_neither_rescans_nor_asks_for_the_decoder() {
    use yaw_core::engine::Message;

    let world = four(&spread(), two_displays());
    let mut engine = start!(world, at("12:00"));
    world.take();

    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_eq!(count_op(&calls, Op::WebpDecoder), 0, "{calls:?}");
    assert_eq!(count_op(&calls, Op::Scan), 0, "{calls:?}");
}

#[test]
fn a_folder_edit_deals_the_new_folder_at_once() {
    use yaw_core::engine::Message;

    let world = four(&spread(), two_displays());
    let mut engine = start!(world, at("12:00"));
    let mut edited = engine.config().clone();
    edited.light.background.picture_slideshow.folder = Some(path(NIGHT));
    engine.handle(Message::Settings(edited), &at("12:01"));
    assert_eq!(
        slot(engine.state(), &a()),
        Some(shown_since(night("c.jpg"), &at("12:01")))
    );
    assert_eq!(
        slot(engine.state(), &b()),
        Some(shown_since(night("d.jpg"), &at("12:01")))
    );
}

#[test]
fn a_locked_return_to_an_overdue_different_theme_deals_again() {
    use yaw_core::engine::Message;

    let world = four(&set_bg(spread(), Theme::Dark, color_bg(C_DARK)), two_displays());
    let mut engine = start!(world, at("16:50"));
    assert_eq!(slot(engine.state(), &a()), Some(s("a.jpg", "16:50")));

    engine.handle(Message::Tick, &at("17:00"));
    engine.handle(Message::Locked, &at("17:01"));
    engine.handle(Message::Tick, &next_day("08:00"));
    assert_eq!(
        slot(engine.state(), &a()),
        Some(shown_since(day("c.jpg"), &next_day("08:00")))
    );
}

#[test]
fn the_picture_deadline_steps_the_deal_while_a_color_position_is_unexpired() {
    use yaw_core::engine::Message;

    let mut cfg = spread();
    cfg.light.background.color_slideshow.interval_minutes = Interval::new(1440).unwrap();
    let mut state = State::default();
    state.slideshows.shared.light.color = shown_since(C_LIGHT, &at("12:00"));
    let world = World::seeded(&cfg, &state, two_displays());
    world.folder.put(
        &path(DAY),
        vec![day("a.jpg"), day("b.jpg"), day("c.jpg"), day("d.jpg")],
    );
    let mut engine = start!(world, at("12:00"));
    assert_eq!(slot(engine.state(), &a()), Some(s("a.jpg", "12:00")));

    engine.handle(Message::Tick, &at("12:05"));
    assert_eq!(slot(engine.state(), &a()), Some(s("c.jpg", "12:05")));
    assert_eq!(slot(engine.state(), &b()), Some(s("d.jpg", "12:05")));
}

#[test]
fn insufficient_values_and_duplicate_colors_survive_restarts() {
    use yaw_core::engine::Message;

    // Two pictures for three displays: a, b, then a again.
    let world = World::new(Some(&spread()), Some(&State::default()), three_displays());
    let mut engine = start!(world, at("12:00"));
    assert_eq!(slot(engine.state(), &a()), Some(s("a.jpg", "12:00")), "A's card");
    assert_eq!(slot(engine.state(), &b()), Some(s("b.jpg", "12:00")));
    assert_eq!(slot(engine.state(), &c()), Some(s("a.jpg", "12:00")));
    assert_eq!(dealer(engine.state()), s("a.jpg", "12:00"));
    engine.handle(Message::Tick, &at("12:01"));
    let state = engine.state().clone();
    drop(engine);
    assert_restart_keeps(&world, &state, "12:01:30");
    assert_restart_keeps(&world, &state, "12:02");

    // A color list with a repeat, spread Different: two colors for three displays.
    let cfg = set_spread(
        set_bg(
            config(),
            Theme::Light,
            color_slides_bg(&[C_LIGHT, C_NEW, C_LIGHT]),
        ),
        Theme::Light,
        Spread::Different,
        Spread::Different,
    );
    let world = World::new(Some(&cfg), Some(&State::default()), three_displays());
    let mut engine = start!(world, at("12:00"));
    let state = engine.state();
    assert_eq!(
        color_slot(state, &a(), Theme::Light),
        Some(shown_since(C_LIGHT, &at("12:00"))),
        "A's card"
    );
    assert_eq!(
        color_slot(state, &b(), Theme::Light),
        Some(shown_since(C_NEW, &at("12:00")))
    );
    assert_eq!(
        color_slot(state, &c(), Theme::Light),
        Some(shown_since(C_LIGHT, &at("12:00")))
    );
    assert_eq!(
        shared_slot(state, Theme::Light).color,
        shown_since(C_LIGHT, &at("12:00"))
    );
    assert_eq!(last_of(state, &a()), Some(applied_color(C_LIGHT)));
    assert_eq!(last_of(state, &b()), Some(applied_color(C_NEW)));
    assert_eq!(last_of(state, &c()), Some(applied_color(C_LIGHT)));
    engine.handle(Message::Tick, &at("12:01"));
    let state = engine.state().clone();
    drop(engine);
    assert_restart_keeps(&world, &state, "12:01:30");
    assert_restart_keeps(&world, &state, "12:02");
}

#[test]
fn shuffle_bag_survives_restart() {
    let mut shuffled = slides_bg(DAY);
    shuffled.picture_slideshow.shuffle = true;
    let world = four(&set_bg(config(), Theme::Light, shuffled), three_displays());
    // The world's randomness is zero: the round is [b, c, d, a].
    let engine = start!(world, at("12:00"));
    assert_eq!(slot(engine.state(), &a()), Some(s("b.jpg", "12:00")), "A's card");
    assert_eq!(slot(engine.state(), &b()), Some(s("c.jpg", "12:00")));
    assert_eq!(slot(engine.state(), &c()), Some(s("d.jpg", "12:00")));
    assert_eq!(
        dealer(engine.state()),
        SlideshowState {
            current: Some(Shown {
                item: day("d.jpg"),
                at: at("12:00").timestamp(),
            }),
            bag: vec![day("a.jpg")],
        }
    );
    let state = engine.state().clone();
    drop(engine);
    assert_restart_keeps(&world, &state, "12:01");
    assert_restart_keeps(&world, &state, "12:02");
}

#[test]
fn departure_duplicate_survives_restarts() {
    use yaw_core::engine::Message;

    let world = World::new(Some(&spread()), Some(&State::default()), three_displays());
    let mut engine = start!(world, at("12:00"));
    assert_eq!(slot(engine.state(), &a()), Some(s("a.jpg", "12:00")), "A's card");
    assert_eq!(slot(engine.state(), &b()), Some(s("b.jpg", "12:00")));
    assert_eq!(slot(engine.state(), &c()), Some(s("a.jpg", "12:00")));
    world.take();

    // B leaves: A and C keep the same picture.
    let mut desktop = world.desktop();
    desktop.pictures.remove(&b());
    world.set_desktop(desktop);
    engine.handle(Message::DisplaysChanged, &at("12:01"));
    let calls = world.take();
    assert_eq!(set_pictures_of(&calls), Vec::<Call>::new());
    assert_eq!(slot(engine.state(), &a()), Some(s("a.jpg", "12:00")));
    assert_eq!(slot(engine.state(), &c()), Some(s("a.jpg", "12:00")));
    let state = engine.state().clone();
    assert_eq!(slot(&state, &b()), Some(s("b.jpg", "12:00")), "B's slot stays");
    drop(engine);

    assert_restart_keeps(&world, &state, "12:02");
    assert_restart_keeps(&world, &state, "12:03");

    // The next step deals distinct cards again.
    let mut engine = start!(world, at("12:04"));
    world.take();
    engine.handle(Message::Tick, &at("12:05"));
    let calls = world.take();
    assert_eq!(slot(engine.state(), &a()), Some(s("b.jpg", "12:05")));
    assert_eq!(slot(engine.state(), &c()), Some(s("a.jpg", "12:05")));
    assert_eq!(dealer(engine.state()), s("a.jpg", "12:05"));
    assert_eq!(slot(engine.state(), &b()), Some(s("b.jpg", "12:00")));
    assert_eq!(set_pictures_of(&calls), vec![set_picture(&a(), &day("b.jpg"))]);
}

#[test]
fn hand_made_duplicate_stays_until_next_step() {
    use yaw_core::engine::Message;

    // state.json made by hand: A and B hold the same card at the deal instant.
    let mut state = State::default();
    state.slideshows.shared.light.picture = s("a.jpg", "12:00");
    for display in [a(), b()] {
        state
            .slideshows
            .displays
            .entry(display.clone())
            .or_default()
            .light
            .picture = s("a.jpg", "12:00");
        state.last_applied.backgrounds.insert(display, slide("a.jpg"));
    }
    state.last_applied.theme = Some(Theme::Light);
    state.own_background = Some(two_displays());
    let world = World::seeded(&spread(), &state, showing(&[(a(), "a.jpg"), (b(), "a.jpg")]));
    world.folder.put(
        &path(DAY),
        vec![day("a.jpg"), day("b.jpg"), day("c.jpg"), day("d.jpg")],
    );
    let mut engine = start!(world, at("12:01"));
    let calls = world.take();
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(world.state_writes(), Vec::new());
    assert_eq!(engine.state(), &state);

    engine.handle(Message::Tick, &at("12:02"));
    assert_eq!(mutations(&world.take()), Vec::<Call>::new());
    assert_eq!(world.state_writes(), Vec::new());
    assert_eq!(engine.state(), &state);

    // Next deals distinct cards.
    engine.handle(Message::NextBackground, &at("12:03"));
    let calls = world.take();
    assert_eq!(
        slot(engine.state(), &a()),
        Some(s("b.jpg", "12:03")),
        "A's new card"
    );
    assert_eq!(slot(engine.state(), &b()), Some(s("c.jpg", "12:03")));
    assert_eq!(dealer(engine.state()), s("c.jpg", "12:03"));
    assert_eq!(
        set_pictures_of(&calls),
        vec![set_picture(&a(), &day("b.jpg")), set_picture(&b(), &day("c.jpg")),]
    );
}

#[test]
fn joining_display_gets_late_card() {
    use yaw_core::engine::Message;

    let world = four(&spread(), two_displays());
    let mut engine = start!(world, at("12:00"));
    assert_eq!(slot(engine.state(), &a()), Some(s("a.jpg", "12:00")), "A's card");
    world.take();

    let mut desktop = world.desktop();
    desktop.pictures.insert(c(), Some(path(U3)));
    world.set_desktop(desktop);
    engine.handle(Message::DisplaysChanged, &at("12:01"));
    let calls = world.take();
    assert_eq!(slot(engine.state(), &a()), Some(s("a.jpg", "12:00")));
    assert_eq!(slot(engine.state(), &b()), Some(s("b.jpg", "12:00")));
    assert_eq!(
        slot(engine.state(), &c()),
        Some(s("c.jpg", "12:00")),
        "a late card, same instant"
    );
    assert_eq!(dealer(engine.state()), s("c.jpg", "12:00"));
    assert_eq!(set_pictures_of(&calls), vec![set_picture(&c(), &day("c.jpg"))]);
}

#[derive(Debug, Clone, Copy)]
enum Edit {
    Fit,
    Interval,
}

fn shared_edit(config: &Config, edit: Edit) -> Config {
    let mut edited = config.clone();
    match edit {
        Edit::Fit => edited.light.background.picture_slideshow.fit = Fit::Tile,
        Edit::Interval => {
            edited.light.background.picture_slideshow.interval_minutes = Interval::new(6).unwrap();
        }
    }
    edited
}

/// Three displays dealt a, b, c at the first time; A leaves (`leave`), the shared settings change,
/// A comes back (`back`): B and C keep b and c at the deal instant, A gets d.
fn leave_and_return(
    times: [&str; 4],
    edit: Edit,
    leave: impl Fn(&World, &Config) -> Option<Config>,
    back: impl Fn(&World, &Config) -> Option<Config>,
) {
    use yaw_core::engine::Message;

    let label = format!("{times:?} {edit:?}");
    let t0 = times[0];
    let world = four(&spread(), three_displays());
    let mut engine = start!(world, at(t0));
    assert_eq!(
        slot(engine.state(), &a()),
        Some(s("a.jpg", t0)),
        "{label}: A's card"
    );
    assert_eq!(dealer(engine.state()), s("c.jpg", t0));

    let message = match leave(&world, engine.config()) {
        Some(config) => Message::Settings(config),
        None => Message::DisplaysChanged,
    };
    engine.handle(message, &at(times[1]));
    assert_eq!(slot(engine.state(), &b()), Some(s("b.jpg", t0)), "{label}");
    assert_eq!(slot(engine.state(), &c()), Some(s("c.jpg", t0)), "{label}");

    let edited = shared_edit(engine.config(), edit);
    engine.handle(Message::Settings(edited), &at(times[2]));
    assert_eq!(slot(engine.state(), &b()), Some(s("b.jpg", t0)), "{label}");
    assert_eq!(slot(engine.state(), &c()), Some(s("c.jpg", t0)), "{label}");

    let message = match back(&world, engine.config()) {
        Some(config) => Message::Settings(config),
        None => Message::DisplaysChanged,
    };
    engine.handle(message, &at(times[3]));
    assert_eq!(
        slot(engine.state(), &a()),
        Some(s("d.jpg", t0)),
        "{label}: A gets a late card"
    );
    assert_eq!(slot(engine.state(), &b()), Some(s("b.jpg", t0)), "{label}");
    assert_eq!(slot(engine.state(), &c()), Some(s("c.jpg", t0)), "{label}");
    assert_eq!(dealer(engine.state()), s("d.jpg", t0), "{label}");
    assert_eq!(shows(&world, &a()), Some(day("d.jpg")), "{label}");
}

const NORMAL: [&str; 4] = ["12:00", "12:01", "12:02", "12:03"];
const SAME: [&str; 4] = ["12:00", "12:00", "12:00", "12:00"];

#[test]
fn leave_edit_and_return_preserves_membership() {
    for times in [NORMAL, SAME] {
        for edit in [Edit::Fit, Edit::Interval] {
            leave_and_return(
                times,
                edit,
                |world, _| {
                    let mut desktop = world.desktop();
                    desktop.pictures.remove(&a());
                    world.set_desktop(desktop);
                    None
                },
                |world, _| {
                    let mut desktop = world.desktop();
                    desktop.pictures.insert(a(), Some(day("a.jpg")));
                    world.set_desktop(desktop);
                    None
                },
            );
        }
    }
}

#[test]
fn customize_edit_and_return_preserves_membership() {
    for times in [NORMAL, SAME] {
        for edit in [Edit::Fit, Edit::Interval] {
            leave_and_return(
                times,
                edit,
                |_, config| Some(set_own(config.clone(), &a(), Theme::Light, Some(picture_bg(P)))),
                |_, config| Some(set_own(config.clone(), &a(), Theme::Light, None)),
            );
        }
    }
}

#[test]
fn failed_late_card_attempt_does_not_add_joiner() {
    use yaw_core::engine::Message;

    for op in [Op::Scan, Op::Check] {
        let world = four(&spread(), three_displays());
        let mut engine = start!(world, at("12:00"));
        assert_eq!(
            slot(engine.state(), &a()),
            Some(s("a.jpg", "12:00")),
            "{op:?}: A's card"
        );

        let mut desktop = world.desktop();
        desktop.pictures.remove(&a());
        world.set_desktop(desktop.clone());
        engine.handle(Message::DisplaysChanged, &at("12:01"));
        world.take();

        // A comes back while the shared slideshow fails short-lived.
        desktop.pictures.insert(a(), Some(day("a.jpg")));
        world.set_desktop(desktop);
        world.fail(op, short());
        engine.handle(Message::DisplaysChanged, &at("12:02"));
        let calls = world.take();
        assert_eq!(mutations(&calls), Vec::<Call>::new(), "{op:?}");
        assert_eq!(
            slot(engine.state(), &a()),
            Some(s("a.jpg", "12:00")),
            "{op:?}: nothing dealt"
        );
        assert_eq!(slot(engine.state(), &b()), Some(s("b.jpg", "12:00")), "{op:?}");
        assert_eq!(slot(engine.state(), &c()), Some(s("c.jpg", "12:00")), "{op:?}");
        assert_eq!(dealer(engine.state()), s("c.jpg", "12:00"), "{op:?}");

        // The retry deals A a late card, not its stale one.
        engine.handle(Message::Tick, &at("12:03"));
        let calls = world.take();
        assert_eq!(slot(engine.state(), &a()), Some(s("d.jpg", "12:00")), "{op:?}");
        assert_eq!(slot(engine.state(), &b()), Some(s("b.jpg", "12:00")), "{op:?}");
        assert_eq!(slot(engine.state(), &c()), Some(s("c.jpg", "12:00")), "{op:?}");
        assert_eq!(dealer(engine.state()), s("d.jpg", "12:00"), "{op:?}");
        assert_eq!(
            set_pictures_of(&calls),
            vec![set_picture(&a(), &day("d.jpg"))],
            "{op:?}"
        );
    }
}

#[test]
fn first_deal_keeps_the_displayed_dealer_card() {
    use yaw_core::engine::Message;

    // One display, then two.
    let world = four(&spread(), original_desktop());
    let mut engine = start!(world, at("12:00"));
    assert_eq!(dealer(engine.state()), s("a.jpg", "12:00"));
    world.take();
    let mut desktop = world.desktop();
    desktop.pictures.insert(b(), Some(path(U2)));
    world.set_desktop(desktop);
    engine.handle(Message::DisplaysChanged, &at("12:01"));
    assert_first_deal(&world, &engine.state().clone(), "one display, then two");
    drop(engine);
    assert_restart_keeps(&world, &world.state_on_disk(), "12:02");

    // Same, then Different.
    let same = set_spread(spread(), Theme::Light, Spread::Same, Spread::Same);
    let world = four(&same, two_displays());
    let mut engine = start!(world, at("12:00"));
    assert_eq!(dealer(engine.state()), s("a.jpg", "12:00"));
    world.take();
    let different = set_spread(
        engine.config().clone(),
        Theme::Light,
        Spread::Different,
        Spread::Same,
    );
    engine.handle(Message::Settings(different), &at("12:01"));
    assert_first_deal(&world, &engine.state().clone(), "Same, then Different");
    drop(engine);
    assert_restart_keeps(&world, &world.state_on_disk(), "12:02");

    // A v1 (or Same) state without display slots, started with Different.
    let mut state = State::default();
    state.slideshows.shared.light.picture = s("a.jpg", "12:00");
    for display in [a(), b()] {
        state.last_applied.backgrounds.insert(display, slide("a.jpg"));
    }
    state.last_applied.theme = Some(Theme::Light);
    state.own_background = Some(two_displays());
    let world = World::seeded(&spread(), &state, showing(&[(a(), "a.jpg"), (b(), "a.jpg")]));
    world.folder.put(
        &path(DAY),
        vec![day("a.jpg"), day("b.jpg"), day("c.jpg"), day("d.jpg")],
    );
    let engine = start!(world, at("12:01"));
    assert_first_deal(&world, &engine.state().clone(), "v1 state");
    drop(engine);
    assert_restart_keeps(&world, &world.state_on_disk(), "12:02");
}

/// A keeps the dealer's card a with its timer; B gets b at the same instant.
fn assert_first_deal(world: &World, state: &State, label: &str) {
    assert_eq!(
        slot(state, &a()),
        Some(s("a.jpg", "12:00")),
        "{label}: A keeps the shown card"
    );
    assert_eq!(slot(state, &b()), Some(s("b.jpg", "12:00")), "{label}");
    assert_eq!(dealer(state), s("b.jpg", "12:00"), "{label}: the timer stays");
    let calls = world.take();
    assert_eq!(
        set_pictures_of(&calls),
        vec![set_picture(&b(), &day("b.jpg"))],
        "{label}"
    );
    assert_eq!(shows(world, &a()), Some(day("a.jpg")), "{label}");
}

/// A shared Light color slideshow of `colors`, both spreads Different.
fn color_different(colors: &[yaw_core::appearance::Color]) -> Config {
    set_spread(
        set_bg(config(), Theme::Light, color_slides_bg(colors)),
        Theme::Light,
        Spread::Different,
        Spread::Different,
    )
}

#[test]
fn first_color_deal_keeps_the_displayed_dealer_color() {
    use yaw_core::engine::Message;

    // One display, then two.
    let cfg = color_different(&[C_LIGHT, C_DARK, C_NEW, C_OTHER]);
    let world = World::new(Some(&cfg), Some(&State::default()), original_desktop());
    let mut engine = start!(world, at("12:00"));
    assert_eq!(
        shared_slot(engine.state(), Theme::Light).color,
        shown_since(C_LIGHT, &at("12:00"))
    );
    let mut desktop = world.desktop();
    desktop.pictures.insert(b(), Some(path(U2)));
    world.set_desktop(desktop);
    engine.handle(Message::DisplaysChanged, &at("12:01"));
    assert_eq!(
        color_slot(engine.state(), &a(), Theme::Light),
        Some(shown_since(C_LIGHT, &at("12:00"))),
        "A keeps"
    );
    assert_eq!(
        color_slot(engine.state(), &b(), Theme::Light),
        Some(shown_since(C_DARK, &at("12:00"))),
        "B late card"
    );
}

#[test]
fn overdue_activation_steps_group_while_locked() {
    use yaw_core::engine::Message;

    let cfg = set_bg(spread(), Theme::Dark, slides_bg(NIGHT));
    let mut state = State::default();
    state.slideshows.shared.dark.picture = shown_since(night("d.jpg"), &at("15:00"));
    state.slideshows.displays.entry(a()).or_default().dark.picture =
        shown_since(night("c.jpg"), &at("15:00"));
    state.slideshows.displays.entry(b()).or_default().dark.picture =
        shown_since(night("d.jpg"), &at("15:00"));
    let world = World::seeded(&cfg, &state, two_displays());
    world.folder.put(
        &path(DAY),
        vec![day("a.jpg"), day("b.jpg"), day("c.jpg"), day("d.jpg")],
    );
    let mut engine = start!(world, at("16:50"));
    assert_eq!(slot(engine.state(), &a()), Some(s("a.jpg", "16:50")), "A's card");
    assert_eq!(slot(engine.state(), &b()), Some(s("b.jpg", "16:50")));
    engine.handle(Message::Locked, &at("16:51"));
    world.take();

    engine.handle(Message::Tick, &at("16:56"));
    assert_eq!(
        mutations(&world.take()),
        Vec::<Call>::new(),
        "locked: the due group waits"
    );
    assert_eq!(slot(engine.state(), &a()), Some(s("a.jpg", "16:50")));
    assert_eq!(dealer(engine.state()), s("b.jpg", "16:50"));

    engine.handle(Message::Tick, &at("17:00"));
    let dark = |display: &DisplayKey| picture_slot(engine.state(), display, Theme::Dark);
    assert_eq!(dark(&a()), Some(shown_since(night("c.jpg"), &at("17:00"))));
    assert_eq!(dark(&b()), Some(shown_since(night("d.jpg"), &at("17:00"))));
    assert_eq!(
        shared_slot(engine.state(), Theme::Dark).picture,
        shown_since(night("d.jpg"), &at("17:00")),
        "one full deal at activation"
    );
    assert_eq!(
        slot(engine.state(), &a()),
        Some(s("a.jpg", "16:50")),
        "Light stays"
    );
    world.take();

    engine.handle(Message::Tick, &at("17:06"));
    assert_eq!(mutations(&world.take()), Vec::<Call>::new());
    assert_eq!(
        shared_slot(engine.state(), Theme::Dark).picture,
        shown_since(night("d.jpg"), &at("17:00"))
    );
}

#[test]
fn lasting_refusal_replaces_only_affected_card() {
    use yaw_core::engine::Message;

    for header in [true, false] {
        let world = four(&spread(), two_displays());
        let mut engine = start!(world, at("12:00"));
        assert_eq!(slot(engine.state(), &a()), Some(s("a.jpg", "12:00")), "A's card");
        world.take();

        if header {
            world.set_check(&day("c.jpg"), Err(refused()));
        } else {
            world.fail_set_picture_on(&c(), refused());
        }
        let mut desktop = world.desktop();
        desktop.pictures.insert(c(), Some(path(U3)));
        world.set_desktop(desktop);
        engine.handle(Message::DisplaysChanged, &at("12:01"));
        let calls = world.take();
        let label = if header { "header" } else { "set_picture" };
        assert_eq!(slot(engine.state(), &c()), Some(s("d.jpg", "12:00")), "{label}");
        assert_eq!(slot(engine.state(), &a()), Some(s("a.jpg", "12:00")), "{label}");
        assert_eq!(slot(engine.state(), &b()), Some(s("b.jpg", "12:00")), "{label}");
        assert_eq!(
            dealer(engine.state()),
            s("d.jpg", "12:00"),
            "{label}: the deal instant stays"
        );
        assert_eq!(
            calls_on(&calls, &a()),
            Vec::<Call>::new(),
            "{label}: A isn't applied again"
        );
        assert_eq!(calls_on(&calls, &b()), Vec::<Call>::new(), "{label}");
        let expected = if header {
            vec![set_picture(&c(), &day("d.jpg"))]
        } else {
            vec![set_picture(&c(), &day("c.jpg")), set_picture(&c(), &day("d.jpg"))]
        };
        assert_eq!(set_pictures_of(&calls), expected, "{label}");
        assert_eq!(shows(&world, &c()), Some(day("d.jpg")), "{label}");
        assert!(
            shown!(engine).contains(&Problem::PicturesSkipped(light(), NonZeroU32::MIN)),
            "{label}: {:?}",
            shown!(engine)
        );
    }
}

#[test]
fn short_lived_check_commits_no_allocation() {
    use yaw_core::engine::Message;

    let world = four(&spread(), two_displays());
    let mut engine = start!(world, at("12:00"));
    assert_eq!(slot(engine.state(), &a()), Some(s("a.jpg", "12:00")), "A's card");
    let state = engine.state().clone();
    world.take();

    world.fail(Op::Check, short());
    engine.handle(Message::NextBackground, &at("12:01"));
    assert_eq!(mutations(&world.take()), Vec::<Call>::new());
    assert_eq!(slot(engine.state(), &a()), Some(s("a.jpg", "12:00")));
    assert_eq!(slot(engine.state(), &b()), Some(s("b.jpg", "12:00")));
    assert_eq!(dealer(engine.state()), s("b.jpg", "12:00"));
    assert_eq!(engine.state().slideshows, state.slideshows);

    engine.handle(Message::Tick, &at("12:02"));
    assert_eq!(mutations(&world.take()), Vec::<Call>::new());
    assert_eq!(engine.state().slideshows, state.slideshows);

    engine.handle(Message::NextBackground, &at("12:03"));
    let calls = world.take();
    assert_eq!(slot(engine.state(), &a()), Some(s("c.jpg", "12:03")));
    assert_eq!(slot(engine.state(), &b()), Some(s("d.jpg", "12:03")));
    assert_eq!(dealer(engine.state()), s("d.jpg", "12:03"));
    assert_eq!(
        set_pictures_of(&calls),
        vec![set_picture(&a(), &day("c.jpg")), set_picture(&b(), &day("d.jpg")),]
    );
}

#[test]
fn spread_switches_keep_then_share_dealer() {
    use yaw_core::engine::Message;

    let world = four(&spread(), two_displays());
    let mut engine = start!(world, at("12:00"));
    assert_eq!(slot(engine.state(), &a()), Some(s("a.jpg", "12:00")), "A's card");
    world.take();

    let same = set_spread(engine.config().clone(), Theme::Light, Spread::Same, Spread::Same);
    engine.handle(Message::Settings(same), &at("12:01"));
    let calls = world.take();
    assert_eq!(
        set_pictures_of(&calls),
        vec![set_picture(&a(), &day("b.jpg"))],
        "every display shows the dealer"
    );
    assert_eq!(
        slot(engine.state(), &a()),
        Some(s("a.jpg", "12:00")),
        "slots aren't rewritten"
    );
    assert_eq!(slot(engine.state(), &b()), Some(s("b.jpg", "12:00")));
    assert_eq!(dealer(engine.state()), s("b.jpg", "12:00"));
    assert_eq!(shows(&world, &a()), Some(day("b.jpg")));

    let different = set_spread(
        engine.config().clone(),
        Theme::Light,
        Spread::Different,
        Spread::Same,
    );
    engine.handle(Message::Settings(different), &at("12:02"));
    let calls = world.take();
    assert_eq!(
        slot(engine.state(), &a()),
        Some(s("b.jpg", "12:00")),
        "A keeps what it shows"
    );
    assert_eq!(slot(engine.state(), &b()), Some(s("c.jpg", "12:00")));
    assert_eq!(dealer(engine.state()), s("c.jpg", "12:00"));
    assert_eq!(set_pictures_of(&calls), vec![set_picture(&b(), &day("c.jpg"))]);
}

#[test]
fn guards_same_and_sole_follower() {
    // GUARD: Same on two displays.
    let same = set_spread(spread(), Theme::Light, Spread::Same, Spread::Same);
    let world = World::new(Some(&same), Some(&State::default()), two_displays());
    let engine = start!(world, at("12:00"));
    assert_eq!(
        mutations(&world.calls()),
        vec![
            Call::SetFit(SLIDE_FIT),
            Call::SetColor(SLIDE_FILL),
            set_picture(&a(), &day("a.jpg")),
            set_picture(&b(), &day("a.jpg")),
        ]
    );
    assert_eq!(dealer(engine.state()), s("a.jpg", "12:00"));
    assert!(engine.state().slideshows.displays.is_empty());

    // GUARD: Different with one display.
    let world = World::new(Some(&spread()), Some(&State::default()), original_desktop());
    let engine = start!(world, at("12:00"));
    assert_eq!(
        mutations(&world.calls()),
        vec![
            Call::SetFit(SLIDE_FIT),
            Call::SetColor(SLIDE_FILL),
            set_picture(&a(), &day("a.jpg")),
        ]
    );
    assert_eq!(dealer(engine.state()), s("a.jpg", "12:00"));
    assert!(engine.state().slideshows.displays.is_empty());

    // GUARD: the default spread of a color slideshow is Same.
    let colors = set_bg(config(), Theme::Light, color_slides_bg(&[C_LIGHT, C_NEW]));
    let world = World::new(Some(&colors), Some(&State::default()), two_displays());
    let engine = start!(world, at("12:00"));
    assert_eq!(
        mutations(&world.calls()),
        vec![clear_picture(&a()), clear_picture(&b()), Call::SetColor(C_LIGHT),]
    );
    assert_eq!(
        shared_slot(engine.state(), Theme::Light).color,
        shown_since(C_LIGHT, &at("12:00"))
    );
    assert!(engine.state().slideshows.displays.is_empty());
}

#[test]
fn header_refusal_in_full_deal_keeps_other_cards() {
    use yaw_core::engine::Message;

    let world = four(&spread(), two_displays());
    let mut engine = start!(world, at("12:00"));
    assert_eq!(slot(engine.state(), &a()), Some(s("a.jpg", "12:00")), "A's card");
    assert_eq!(slot(engine.state(), &b()), Some(s("b.jpg", "12:00")));
    world.take();

    // Next deals c (A) and d (B); c's header is refused.
    world.set_check(&day("c.jpg"), Err(refused()));
    engine.handle(Message::NextBackground, &at("12:01"));
    let calls = world.take();
    assert_eq!(
        slot(engine.state(), &b()),
        Some(s("d.jpg", "12:01")),
        "B keeps its dealt card"
    );
    assert_eq!(
        slot(engine.state(), &a()),
        Some(s("a.jpg", "12:01")),
        "A's late card, at the deal instant"
    );
    assert_eq!(
        dealer(engine.state()),
        s("a.jpg", "12:01"),
        "the dealer holds the replacement"
    );
    assert_eq!(set_pictures_of(&calls), vec![set_picture(&b(), &day("d.jpg"))]);
    assert_eq!(shows(&world, &a()), Some(day("a.jpg")));
    assert_eq!(shows(&world, &b()), Some(day("d.jpg")));
    assert!(
        shown!(engine).contains(&Problem::PicturesSkipped(light(), NonZeroU32::MIN)),
        "{:?}",
        shown!(engine)
    );
}

#[test]
fn header_refusal_in_shuffled_deal_draws_no_new_round() {
    use yaw_core::engine::Message;

    let mut shuffled = slides_bg(DAY);
    shuffled.picture_slideshow.shuffle = true;
    let cfg = set_bg(config(), Theme::Light, shuffled);
    // A saved deal: A=a and B=c at 12:00; the dealer holds c with d left in its round.
    let mut state = State::default();
    state.slideshows.shared.light.picture = SlideshowState {
        current: Some(Shown {
            item: day("c.jpg"),
            at: at("12:00").timestamp(),
        }),
        bag: vec![day("d.jpg")],
    };
    for (display, name) in [(a(), "a.jpg"), (b(), "c.jpg")] {
        state
            .slideshows
            .displays
            .entry(display.clone())
            .or_default()
            .light
            .picture = s(name, "12:00");
        state.last_applied.backgrounds.insert(display, slide(name));
    }
    state.last_applied.theme = Some(Theme::Light);
    state.own_background = Some(two_displays());
    let world = World::seeded(&cfg, &state, showing(&[(a(), "a.jpg"), (b(), "c.jpg")]));
    world.folder.put(
        &path(DAY),
        vec![day("a.jpg"), day("b.jpg"), day("c.jpg"), day("d.jpg")],
    );
    let mut engine = start!(world, at("12:01"));
    assert_eq!(
        mutations(&world.take()),
        Vec::<Call>::new(),
        "the saved deal stays"
    );
    assert_eq!(engine.state(), &state);

    // Next deals d from the saved round (A), then b from a new round [b, c, d, a] (zero
    // randomness, B); d's header is refused.
    world.set_check(&day("d.jpg"), Err(refused()));
    engine.handle(Message::NextBackground, &at("12:02"));
    let calls = world.take();
    assert_eq!(
        slot(engine.state(), &b()),
        Some(s("b.jpg", "12:02")),
        "B keeps its dealt card"
    );
    assert_eq!(
        slot(engine.state(), &a()),
        Some(s("c.jpg", "12:02")),
        "A's late card comes from the deal's round"
    );
    assert_eq!(
        dealer(engine.state()),
        SlideshowState {
            current: Some(Shown {
                item: day("c.jpg"),
                at: at("12:02").timestamp(),
            }),
            bag: vec![day("a.jpg")],
        },
        "the rest of the deal's round, no new round"
    );
    assert_eq!(
        set_pictures_of(&calls),
        vec![set_picture(&a(), &day("c.jpg")), set_picture(&b(), &day("b.jpg"))]
    );
    assert!(
        shown!(engine).contains(&Problem::PicturesSkipped(light(), NonZeroU32::MIN)),
        "{:?}",
        shown!(engine)
    );
}

#[test]
fn refused_replacement_is_replaced_again() {
    let world = World::new(Some(&spread()), Some(&State::default()), three_displays());
    world.folder.put(
        &path(DAY),
        ["a.jpg", "b.jpg", "c.jpg", "d.jpg", "e.jpg", "f.jpg"]
            .into_iter()
            .map(day)
            .collect(),
    );
    world.set_check(&day("a.jpg"), Err(refused()));
    world.set_check(&day("d.jpg"), Err(refused()));

    // The first deal gives a, b, c; a is refused, then A's late card d, then e.
    let engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(
        slot(engine.state(), &b()),
        Some(s("b.jpg", "12:00")),
        "B keeps its dealt card"
    );
    assert_eq!(slot(engine.state(), &c()), Some(s("c.jpg", "12:00")));
    assert_eq!(
        slot(engine.state(), &a()),
        Some(s("e.jpg", "12:00")),
        "A's second late card"
    );
    assert_eq!(dealer(engine.state()), s("e.jpg", "12:00"));
    assert_eq!(
        set_pictures_of(&calls),
        vec![
            set_picture(&a(), &day("e.jpg")),
            set_picture(&b(), &day("b.jpg")),
            set_picture(&c(), &day("c.jpg")),
        ]
    );
    assert!(
        shown!(engine).contains(&Problem::PicturesSkipped(light(), NonZeroU32::new(2).unwrap())),
        "{:?}",
        shown!(engine)
    );
}

#[test]
fn refused_late_card_keeps_the_other_late_card() {
    use yaw_core::engine::Message;

    // One display shows a; then B and C join.
    let world = four(&spread(), original_desktop());
    let mut engine = start!(world, at("12:00"));
    assert_eq!(dealer(engine.state()), s("a.jpg", "12:00"));
    world.take();

    // A keeps a; the late cards are b (B) and c (C); b's header is refused.
    world.set_check(&day("b.jpg"), Err(refused()));
    let mut desktop = world.desktop();
    desktop.pictures.insert(b(), Some(path(U2)));
    desktop.pictures.insert(c(), Some(path(U3)));
    world.set_desktop(desktop);
    engine.handle(Message::DisplaysChanged, &at("12:01"));
    let calls = world.take();
    assert_eq!(
        slot(engine.state(), &c()),
        Some(s("c.jpg", "12:00")),
        "C keeps its late card"
    );
    assert_eq!(
        slot(engine.state(), &a()),
        Some(s("a.jpg", "12:00")),
        "A keeps the shown card"
    );
    assert_eq!(
        slot(engine.state(), &b()),
        Some(s("d.jpg", "12:00")),
        "B's replacement, same instant"
    );
    assert_eq!(dealer(engine.state()), s("d.jpg", "12:00"));
    assert_eq!(
        set_pictures_of(&calls),
        vec![set_picture(&b(), &day("d.jpg")), set_picture(&c(), &day("c.jpg"))]
    );
    assert!(
        shown!(engine).contains(&Problem::PicturesSkipped(light(), NonZeroU32::MIN)),
        "{:?}",
        shown!(engine)
    );
}

#[test]
fn refused_kept_card_keeps_the_late_card() {
    use yaw_core::engine::Message;

    let world = four(&spread(), three_displays());
    let mut engine = start!(world, at("12:00"));
    assert_eq!(slot(engine.state(), &a()), Some(s("a.jpg", "12:00")), "A's card");
    assert_eq!(dealer(engine.state()), s("c.jpg", "12:00"));

    // C leaves.
    let mut desktop = world.desktop();
    desktop.pictures.remove(&c());
    world.set_desktop(desktop.clone());
    engine.handle(Message::DisplaysChanged, &at("12:01"));
    world.take();

    // C comes back and gets the late card d; A's kept card a is refused by its header now.
    world.set_check(&day("a.jpg"), Err(refused()));
    desktop.pictures.insert(c(), Some(day("c.jpg")));
    world.set_desktop(desktop);
    engine.handle(Message::DisplaysChanged, &at("12:02"));
    let calls = world.take();
    assert_eq!(
        slot(engine.state(), &c()),
        Some(s("d.jpg", "12:00")),
        "C keeps its late card"
    );
    assert_eq!(
        slot(engine.state(), &b()),
        Some(s("b.jpg", "12:00")),
        "B keeps its card"
    );
    assert_eq!(
        slot(engine.state(), &a()),
        Some(s("c.jpg", "12:00")),
        "A's late card, same instant"
    );
    assert_eq!(dealer(engine.state()), s("c.jpg", "12:00"));
    assert_eq!(
        set_pictures_of(&calls),
        vec![set_picture(&a(), &day("c.jpg")), set_picture(&c(), &day("d.jpg"))]
    );
    assert!(
        shown!(engine).contains(&Problem::PicturesSkipped(light(), NonZeroU32::MIN)),
        "{:?}",
        shown!(engine)
    );
}

#[test]
fn a_refused_replacement_keeps_the_returning_display_late_card() {
    use yaw_core::engine::Message;

    let world = four(&spread(), three_displays());
    let mut engine = start!(world, at("12:00"));
    assert_eq!(dealer(engine.state()), s("c.jpg", "12:00"));

    // C leaves.
    let mut desktop = world.desktop();
    desktop.pictures.remove(&c());
    world.set_desktop(desktop.clone());
    engine.handle(Message::DisplaysChanged, &at("12:01"));
    world.take();

    // C comes back and gets the late card d; A's kept card a and its replacement c are refused.
    world.set_check(&day("a.jpg"), Err(refused()));
    world.set_check(&day("c.jpg"), Err(refused()));
    desktop.pictures.insert(c(), Some(day("c.jpg")));
    world.set_desktop(desktop);
    engine.handle(Message::DisplaysChanged, &at("12:02"));
    let state = engine.state().clone();
    assert_eq!(slot(&state, &b()), Some(s("b.jpg", "12:00")), "B keeps");
    assert_eq!(
        slot(&state, &c()),
        Some(s("d.jpg", "12:00")),
        "C keeps its late card"
    );
    assert_eq!(
        slot(&state, &a()),
        Some(s("d.jpg", "12:00")),
        "A's second replacement: only b and d are usable"
    );
}

#[test]
fn a_color_removed_from_the_list_leaves_its_display() {
    use yaw_core::engine::Message;

    let cfg = color_different(&[C_LIGHT, C_DARK, C_NEW, C_OTHER]);
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    let mut engine = start!(world, at("12:00"));
    assert_eq!(
        color_slot(engine.state(), &a(), Theme::Light),
        Some(shown_since(C_LIGHT, &at("12:00")))
    );
    assert_eq!(
        color_slot(engine.state(), &b(), Theme::Light),
        Some(shown_since(C_DARK, &at("12:00")))
    );

    let mut edited = engine.config().clone();
    edited.light.background.color_slideshow.colors = vec![C_LIGHT, C_NEW, C_OTHER];
    engine.handle(Message::Settings(edited), &at("12:01"));
    assert_eq!(
        color_slot(engine.state(), &a(), Theme::Light),
        Some(shown_since(C_LIGHT, &at("12:00"))),
        "A keeps"
    );
    assert_eq!(
        color_slot(engine.state(), &b(), Theme::Light),
        Some(shown_since(C_NEW, &at("12:00"))),
        "B's removed color replaced"
    );
}

#[test]
fn a_skipped_picture_under_same_keeps_one_shared_picture() {
    let same = set_spread(spread(), Theme::Light, Spread::Same, Spread::Same);
    let world = four(&same, two_displays());
    world.fail(Op::SetPicture, refused());
    let engine = start!(world, at("12:00"));
    assert_eq!(shows(&world, &a()), Some(day("b.jpg")), "A shows b.jpg");
    assert_eq!(shows(&world, &b()), Some(day("b.jpg")), "B shows b.jpg");
    assert_eq!(
        picture_slot(engine.state(), &a(), Theme::Light),
        None,
        "no per-display slot"
    );
    assert_eq!(
        picture_slot(engine.state(), &b(), Theme::Light),
        None,
        "no per-display slot"
    );
    assert_eq!(
        dealer(engine.state()).current.map(|shown| shown.item),
        Some(day("b.jpg"))
    );
}

#[test]
fn a_mode_round_trip_deals_again() {
    use yaw_core::config::Mode;
    use yaw_core::engine::Message;
    use yaw_core::manual_control::Action;

    let world = four(&set_bg(spread(), Theme::Dark, color_bg(C_DARK)), two_displays());
    let mut engine = start!(world, at("12:00"));
    engine.handle(Message::Control(Action::SwitchNow(Theme::Dark)), &at("12:01"));
    let mut single = engine.config().clone();
    single.light.background.mode = Mode::Single;
    engine.handle(Message::Settings(single), &at("12:02"));
    let mut slideshow = engine.config().clone();
    slideshow.light.background.mode = Mode::Slideshow;
    engine.handle(Message::Settings(slideshow), &at("12:03"));
    engine.handle(Message::Control(Action::BackToSchedule), &at("12:04"));

    assert_eq!(
        slot(engine.state(), &a()),
        Some(shown_since(day("c.jpg"), &at("12:04")))
    );
    assert_eq!(
        slot(engine.state(), &b()),
        Some(shown_since(day("d.jpg"), &at("12:04")))
    );
    assert_eq!(shows(&world, &a()), Some(day("c.jpg")));
    assert_eq!(shows(&world, &b()), Some(day("d.jpg")));
}

#[test]
fn a_source_round_trip_deals_again() {
    use yaw_core::config::Source;
    use yaw_core::engine::Message;

    let mut background = slides_bg(DAY);
    background.color_slideshow.colors = vec![C_LIGHT, C_DARK, C_NEW, C_OTHER];
    background.color_slideshow.interval_minutes = Interval::new(5).unwrap();
    let cfg = set_spread(
        set_bg(config(), Theme::Light, background),
        Theme::Light,
        Spread::Different,
        Spread::Different,
    );
    let world = four(&cfg, two_displays());
    let mut engine = start!(world, at("12:00"));
    let mut color = engine.config().clone();
    color.light.background.source = Source::Color;
    engine.handle(Message::Settings(color), &at("12:01"));
    let mut picture = engine.config().clone();
    picture.light.background.source = Source::Picture;
    engine.handle(Message::Settings(picture), &at("12:02"));

    assert_eq!(
        slot(engine.state(), &a()),
        Some(shown_since(day("c.jpg"), &at("12:02")))
    );
}
