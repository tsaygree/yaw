#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! The snapshot's Displays list (DESIGN.md §4.3, §6.7, §9.5): the engine reads the display layout at
//! the first message after the files are read, after each display change and until a read succeeds,
//! as the last platform call of the message; a snapshot calls nothing. Each listed display shows its
//! number, name, connection, size and, per theme, what it shows: its own settings' current, its
//! dealt card in a Different group, or the theme's shared current.
//!
//! The engine is imported inside each test (its macros too). All data is synthetic.

#[macro_use]
mod engine_support;
#[macro_use]
mod display_support;

use display_support::*;
use engine_support::*;
use yaw_core::appearance::Theme;
use yaw_core::config::{Config, Spread};
use yaw_core::fakes::{Call, Op};
use yaw_core::interfaces::{Failure, FailureCause, StoreFile};
use yaw_core::problems::Problem;
use yaw_core::state::{Pause, State};

fn layout_reads(calls: &[Call]) -> usize {
    count(calls, &Call::DisplayLayout)
}

fn two(config: &Config, state: &State) -> World {
    World::seeded(config, state, two_displays())
}

/// One connected display without a name on the default 1920 × 1080 row.
fn default_row(number: u32, name: &str) -> (u32, String, Option<String>, bool, Option<(u32, u32)>) {
    (number, name.to_string(), None, true, Some((1920, 1080)))
}

fn paused() -> State {
    State {
        pause: Some(Pause::UntilResumed),
        ..State::default()
    }
}

fn picture(name: &std::path::Path) -> yaw_core::contract::Current {
    yaw_core::contract::Current::Picture {
        path: name.to_path_buf(),
        fit: SLIDE_FIT,
        fill: SLIDE_FILL,
    }
}

#[test]
fn layout_is_read_at_start_after_displays_changed_and_until_a_read_succeeds() {
    use yaw_core::engine::Message;
    use yaw_core::manual_control::{Action, PauseKind};

    let world = two(&colors_config(), &State::default());
    let mut engine = start_raw!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(layout_reads(&calls), 1, "read once at start");
    assert_eq!(calls.last(), Some(&Call::DisplayLayout), "the last call");

    engine.handle(Message::Tick, &at("12:01"));
    assert_eq!(layout_reads(&world.take()), 0, "an ordinary Tick doesn't read");

    engine.handle(Message::DisplaysChanged, &at("12:02"));
    let calls = world.take();
    assert_eq!(layout_reads(&calls), 1, "a display change reads once");
    assert_eq!(calls.last(), Some(&Call::DisplayLayout), "the last call");

    let problems = shown!(engine);
    world.fail(Op::DisplayLayout, Failure::short_lived(FailureCause::NotReady));
    engine.handle(Message::DisplaysChanged, &at("12:03"));
    assert_eq!(layout_reads(&world.take()), 1, "a failed read");
    assert_eq!(
        listed(&engine.snapshot(&at("12:03"))),
        vec![default_row(1, "A"), default_row(2, "B")],
        "the previous layout is kept"
    );
    assert_eq!(shown!(engine), problems, "no problem recorded");

    engine.handle(Message::Tick, &at("12:04"));
    assert_eq!(layout_reads(&world.take()), 1, "retried at the next message");
    engine.handle(Message::Tick, &at("12:05"));
    assert_eq!(layout_reads(&world.take()), 0, "read once it succeeded");

    engine.handle(
        Message::Control(Action::Pause(PauseKind::UntilResumed)),
        &at("12:06"),
    );
    world.take();
    engine.handle(Message::DisplaysChanged, &at("12:07"));
    assert_eq!(layout_reads(&world.take()), 1, "read while paused");
}

#[test]
fn a_failed_first_read_lists_nothing_and_records_no_problem() {
    use yaw_core::engine::Message;

    let world = two(&colors_config(), &State::default());
    world.fail(Op::DisplayLayout, Failure::lasting(FailureCause::Other));
    let mut engine = start_raw!(world, at("12:00"));
    assert_eq!(engine.snapshot(&at("12:00")).displays, Vec::new());
    assert_eq!(shown!(engine), Vec::<Problem>::new());

    engine.handle(Message::Tick, &at("12:01"));
    assert_eq!(
        listed(&engine.snapshot(&at("12:01"))),
        vec![default_row(1, "A"), default_row(2, "B")]
    );
}

#[test]
fn unread_files_defer_the_layout_read() {
    use yaw_core::engine::Message;

    let world = two(&colors_config(), &State::default());
    world.fail_store(
        Op::Read,
        StoreFile::Config,
        Failure::short_lived(FailureCause::NotReady),
    );
    let mut engine = start_raw!(world, at("12:00"));
    assert_eq!(layout_reads(&world.take()), 0, "no read before the files");

    engine.handle(Message::Tick, &at("12:01"));
    assert_eq!(layout_reads(&world.take()), 1, "read once the files are read");
}

#[test]
fn engines_on_the_wrapped_fakes_list_no_displays() {
    use yaw_core::engine::Message;

    let world = two(&colors_config(), &State::default());
    let mut engine = start!(world, at("12:00"));
    assert_eq!(engine.snapshot(&at("12:00")).displays, Vec::new());
    let calls = world.take();
    assert_eq!(layout_reads(&calls), 0);
    assert_eq!(count(&calls, &Call::DisplayNames), 0);

    engine.handle(Message::DisplaysChanged, &at("12:01"));
    assert_eq!(engine.snapshot(&at("12:01")).displays, Vec::new());
    let calls = world.take();
    assert_eq!(layout_reads(&calls), 0);
    assert_eq!(count(&calls, &Call::DisplayNames), 0);
}

#[test]
fn connected_then_not_connected_with_names_and_sizes() {
    let cfg = set_name(colors_config(), &b(), "Stored B");
    let cfg = set_name(
        set_own(cfg, &c(), Theme::Light, Some(color_bg(C_NEW))),
        &c(),
        "Stored C",
    );
    let cfg = set_name(cfg, &d(), "Stored D");
    let world = two(&cfg, &State::default());
    place(&world, &a(), 0, 0, 2560, 1440);
    place(&world, &b(), 2560, 0, 2560, 1440);
    names(&world, &[(a(), IPS)]);
    let engine = start_raw!(world, at("12:00"));

    assert_eq!(
        listed(&engine.snapshot(&at("12:00"))),
        vec![
            (
                1,
                "A".to_string(),
                Some(IPS.to_string()),
                true,
                Some((2560, 1440))
            ),
            (
                2,
                "B".to_string(),
                Some("Stored B".to_string()),
                true,
                Some((2560, 1440))
            ),
            (3, "C".to_string(), Some("Stored C".to_string()), false, None),
        ]
    );
}

#[test]
fn own_settings_show_their_own_current_and_count() {
    use yaw_core::contract::{Current, DisplayThemeView, PictureCount};

    let cfg = set_own(colors_config(), &b(), Theme::Light, Some(slides_bg(DAY)));
    let cfg = set_own(cfg, &b(), Theme::Dark, Some(color_bg(C_NEW)));
    let world = two(&cfg, &State::default());
    let engine = start_raw!(world, at("12:00"));
    let snapshot = engine.snapshot(&at("12:00"));

    assert_eq!(
        view(&snapshot, &b()).light,
        DisplayThemeView {
            current: picture(&day("a.jpg")),
            pictures: Some(PictureCount { pictures: 2, hdr: 0 }),
        }
    );
    assert_eq!(
        view(&snapshot, &b()).dark,
        DisplayThemeView {
            current: Current::Color { value: C_NEW },
            pictures: None,
        }
    );
    let a_view = view(&snapshot, &a());
    assert_eq!(a_view.light.current, Current::Color { value: C_LIGHT });
    assert_eq!(a_view.light.current, snapshot.light.current);
    assert_eq!(a_view.dark.current, Current::Color { value: C_DARK });
    assert_eq!(a_view.light.pictures, None);
    assert_eq!(a_view.dark.pictures, None);
}

#[test]
fn an_own_position_outside_its_folder_shows_nothing() {
    use yaw_core::contract::{Current, DisplayThemeView};

    let cfg = set_own(colors_config(), &b(), Theme::Light, Some(slides_bg(DAY)));
    let mut state = paused();
    state.slideshows.displays.entry(b()).or_default().light.picture =
        shown_since(path("C:/Users/you/Pictures/Elsewhere/x.jpg"), &at("11:00"));
    let world = two(&cfg, &state);
    let engine = start_raw!(world, at("12:00"));

    assert_eq!(
        view(&engine.snapshot(&at("12:00")), &b()).light,
        DisplayThemeView {
            current: Current::Nothing,
            pictures: None,
        }
    );
}

#[test]
fn followers_of_the_same_spread_show_the_shared_current() {
    let cfg = set_spread(
        set_bg(colors_config(), Theme::Light, slides_bg(DAY)),
        Theme::Light,
        Spread::Same,
        Spread::Same,
    );
    let world = two(&cfg, &State::default());
    let engine = start_raw!(world, at("12:00"));
    let snapshot = engine.snapshot(&at("12:00"));

    assert_eq!(snapshot.light.current, picture(&day("a.jpg")));
    assert_eq!(view(&snapshot, &a()).light.current, picture(&day("a.jpg")));
    assert_eq!(view(&snapshot, &b()).light.current, picture(&day("a.jpg")));
}

#[test]
fn followers_of_the_different_spread_show_their_cards() {
    use yaw_core::contract::Current;

    // (a) Pictures.
    let cfg = set_spread(
        set_bg(colors_config(), Theme::Light, slides_bg(DAY)),
        Theme::Light,
        Spread::Different,
        Spread::Same,
    );
    let world = two(&cfg, &State::default());
    let engine = start_raw!(world, at("12:00"));
    let snapshot = engine.snapshot(&at("12:00"));
    assert_eq!(view(&snapshot, &a()).light.current, picture(&day("a.jpg")));
    assert_eq!(view(&snapshot, &b()).light.current, picture(&day("b.jpg")));
    assert_eq!(snapshot.light.current, picture(&day("b.jpg")));
    let desktop = world.desktop();
    assert_eq!(desktop.pictures.get(&a()), Some(&Some(day("a.jpg"))));
    assert_eq!(desktop.pictures.get(&b()), Some(&Some(day("b.jpg"))));

    // (b) Colors.
    let cfg = set_spread(
        set_bg(
            colors_config(),
            Theme::Light,
            color_slides_bg(&[C_LIGHT, C_NEW, C_OTHER]),
        ),
        Theme::Light,
        Spread::Same,
        Spread::Different,
    );
    let world = two(&cfg, &State::default());
    let engine = start_raw!(world, at("12:00"));
    let snapshot = engine.snapshot(&at("12:00"));
    assert_eq!(
        view(&snapshot, &a()).light.current,
        Current::Color { value: C_LIGHT }
    );
    assert_eq!(
        view(&snapshot, &b()).light.current,
        Current::Color { value: C_NEW }
    );
    assert_eq!(snapshot.light.current, Current::Color { value: C_NEW });
}

/// Light a picture slideshow of Day, spread Different, paused; the shared position shows b.jpg since
/// 11:00 and B's card a.jpg since 11:00; A's slot is `a_slot`.
fn paused_different(cfg: &Config, a_slot: yaw_core::state::SlideshowState<std::path::PathBuf>) -> World {
    let mut state = paused();
    state.slideshows.shared.light.picture = shown_since(day("b.jpg"), &at("11:00"));
    state.slideshows.displays.entry(b()).or_default().light.picture = shown_since(day("a.jpg"), &at("11:00"));
    state.slideshows.displays.entry(a()).or_default().light.picture = a_slot;
    two(cfg, &state)
}

fn different_day() -> Config {
    set_spread(
        set_bg(colors_config(), Theme::Light, slides_bg(DAY)),
        Theme::Light,
        Spread::Different,
        Spread::Same,
    )
}

#[test]
fn a_card_that_is_unstamped_or_unlisted_shows_the_shared_current() {
    // (a) A's card carries an older instant than the shared position.
    let world = paused_different(&different_day(), shown_since(day("a.jpg"), &at("10:00")));
    let engine = start_raw!(world, at("12:00"));
    let snapshot = engine.snapshot(&at("12:00"));
    assert_eq!(view(&snapshot, &b()).light.current, picture(&day("a.jpg")));
    assert_eq!(view(&snapshot, &a()).light.current, picture(&day("b.jpg")));

    // (b) A's card isn't in the slideshow's folder.
    let world = paused_different(&different_day(), shown_since(night("c.jpg"), &at("11:00")));
    let engine = start_raw!(world, at("12:00"));
    let snapshot = engine.snapshot(&at("12:00"));
    assert_eq!(view(&snapshot, &b()).light.current, picture(&day("a.jpg")));
    assert_eq!(view(&snapshot, &a()).light.current, picture(&day("b.jpg")));
}

#[test]
fn a_single_connected_follower_shows_the_shared_current() {
    let cfg = set_own(different_day(), &b(), Theme::Light, Some(color_bg(C_NEW)));
    let world = paused_different(&cfg, shown_since(day("a.jpg"), &at("11:00")));
    let engine = start_raw!(world, at("12:00"));
    let snapshot = engine.snapshot(&at("12:00"));
    assert_eq!(view(&snapshot, &a()).light.current, picture(&day("b.jpg")));
}

#[test]
fn a_display_without_own_settings_for_a_theme_shows_the_shared_current_there() {
    use yaw_core::contract::Current;

    let cfg = set_own(colors_config(), &c(), Theme::Light, Some(color_bg(C_NEW)));
    let world = two(&cfg, &State::default());
    let engine = start_raw!(world, at("12:00"));
    let snapshot = engine.snapshot(&at("12:00"));
    let c_view = view(&snapshot, &c());
    assert!(!c_view.connected);
    assert_eq!(c_view.light.current, Current::Color { value: C_NEW });
    assert_eq!(c_view.dark.current, snapshot.dark.current);
}

#[test]
fn a_same_column_after_a_restart_shows_the_column_current() {
    use yaw_core::engine::Message;
    use yaw_core::manual_control::Action;

    let cfg = set_bg(
        set_bg(config(), Theme::Light, slides_bg(DAY)),
        Theme::Dark,
        color_bg(C_DARK),
    );
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    world.folder.put(
        &path(DAY),
        vec![day("a.jpg"), day("b.jpg"), day("c.jpg"), day("d.jpg")],
    );
    let mut engine = start_raw!(world, at("12:00"));
    assert_eq!(
        picture_slot(engine.state(), &a(), Theme::Light)
            .and_then(|slot| slot.current)
            .map(|shown| shown.item),
        Some(day("a.jpg")),
        "A's card"
    );

    // Light, not on screen, turns Same; then YAW restarts.
    engine.handle(Message::Control(Action::SwitchNow(Theme::Dark)), &at("12:01"));
    let same = set_spread(engine.config().clone(), Theme::Light, Spread::Same, Spread::Same);
    engine.handle(Message::Settings(same), &at("12:02"));
    drop(engine);
    let engine = start_raw!(world, at("12:03"));
    let snapshot = engine.snapshot(&at("12:03"));
    assert_eq!(view(&snapshot, &a()).light.current, snapshot.light.current);
    assert_eq!(snapshot.light.current, picture(&day("b.jpg")));
}

#[test]
fn a_disconnected_follower_shows_the_column_current() {
    use yaw_core::engine::Message;
    use yaw_core::manual_control::Action;

    let cfg = set_bg(
        set_bg(config(), Theme::Light, slides_bg(DAY)),
        Theme::Dark,
        color_bg(C_DARK),
    );
    let world = World::new(Some(&cfg), Some(&State::default()), three_displays());
    world.folder.put(
        &path(DAY),
        vec![day("a.jpg"), day("b.jpg"), day("c.jpg"), day("d.jpg")],
    );
    let mut engine = start_raw!(world, at("12:00"));

    // On Dark, A gets its own Dark settings and is then disconnected.
    engine.handle(Message::Control(Action::SwitchNow(Theme::Dark)), &at("12:01"));
    let own = set_own(
        engine.config().clone(),
        &a(),
        Theme::Dark,
        Some(color_bg(C_LIGHT)),
    );
    engine.handle(Message::Settings(own), &at("12:02"));
    let mut desktop = world.desktop();
    desktop.pictures.remove(&a());
    world.set_desktop(desktop);
    engine.handle(Message::DisplaysChanged, &at("12:03"));
    let snapshot = engine.snapshot(&at("12:03"));
    assert!(!view(&snapshot, &a()).connected);
    assert_eq!(view(&snapshot, &a()).light.current, snapshot.light.current);
    assert_eq!(snapshot.light.current, picture(&day("c.jpg")));
}

#[test]
fn a_removed_color_card_shows_the_column_current() {
    use yaw_core::contract::Current;
    use yaw_core::engine::Message;
    use yaw_core::manual_control::Action;

    let colors = set_bg(
        config(),
        Theme::Light,
        color_slides_bg(&[C_LIGHT, C_NEW, C_OTHER]),
    );
    let cfg = set_spread(
        set_bg(colors, Theme::Dark, color_bg(C_DARK)),
        Theme::Light,
        Spread::Different,
        Spread::Different,
    );
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    let mut engine = start_raw!(world, at("12:00"));
    assert_eq!(
        view(&engine.snapshot(&at("12:00")), &a()).light.current,
        Current::Color { value: C_LIGHT }
    );

    // On Dark, A's Light color leaves the list.
    engine.handle(Message::Control(Action::SwitchNow(Theme::Dark)), &at("12:01"));
    let mut edited = engine.config().clone();
    edited.light.background.color_slideshow.colors = vec![C_NEW, C_OTHER];
    engine.handle(Message::Settings(edited), &at("12:02"));
    let snapshot = engine.snapshot(&at("12:02"));
    assert_eq!(view(&snapshot, &a()).light.current, snapshot.light.current);
    assert_eq!(snapshot.light.current, Current::Color { value: C_NEW });
}

#[test]
fn displays_changed_updates_the_list() {
    use yaw_core::engine::Message;

    // (a) B has own settings: it stays listed, not connected.
    let cfg = set_own(colors_config(), &b(), Theme::Light, Some(color_bg(C_NEW)));
    let world = two(&cfg, &State::default());
    let mut engine = start_raw!(world, at("12:00"));
    assert_eq!(
        listed(&engine.snapshot(&at("12:00"))),
        vec![default_row(1, "A"), default_row(2, "B")]
    );
    world.set_desktop(original_desktop());
    engine.handle(Message::DisplaysChanged, &at("12:01"));
    assert_eq!(
        listed(&engine.snapshot(&at("12:01"))),
        vec![default_row(1, "A"), (2, "B".to_string(), None, false, None)]
    );

    // (b) Without own settings B leaves the list.
    let world = two(&colors_config(), &State::default());
    let mut engine = start_raw!(world, at("12:00"));
    world.set_desktop(original_desktop());
    engine.handle(Message::DisplaysChanged, &at("12:01"));
    assert_eq!(listed(&engine.snapshot(&at("12:01"))), vec![default_row(1, "A")]);
}

#[test]
fn taking_a_snapshot_calls_nothing() {
    let world = two(&colors_config(), &State::default());
    let engine = start_raw!(world, at("12:00"));
    world.take();
    let first = engine.snapshot(&at("12:00:10"));
    let second = engine.snapshot(&at("12:00:20"));
    assert_eq!(world.calls(), Vec::<Call>::new());
    assert_eq!(first.displays, second.displays);
}

#[test]
fn no_names_are_read_without_entries() {
    use yaw_core::engine::Message;

    let world = two(&colors_config(), &State::default());
    let mut engine = start_raw!(world, at("12:00"));
    engine.handle(Message::DisplaysChanged, &at("12:01"));
    engine.handle(Message::Tick, &at("12:02"));
    assert_eq!(count(&world.calls(), &Call::DisplayNames), 0);
}
