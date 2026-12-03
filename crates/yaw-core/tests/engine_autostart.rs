#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! Start with Windows (DESIGN.md §4.4): once both files are read, the engine sets the per-user entry
//! whenever `startWithWindows` differs from what it last set successfully in this run. Every start
//! registers again or removes, the toggle and a hand edit take effect with the next message, and a
//! failure shows at the toggle (§4.5) and is retried with the next message.
//!
//! All data is synthetic.

#[macro_use]
mod engine_support;

use engine_support::*;
use jiff::ZonedDateTime;
use yaw_core::config::Config;
use yaw_core::contract::{Command, Request, request};
use yaw_core::engine::{Capabilities, Engine, Message, Platform};
use yaw_core::fakes::{FakeAutostart, FakePictureFolder, FakeSystemTheme, Op};
use yaw_core::interfaces::{Failure, FailureCause, StoreFile};
use yaw_core::problems::Problem;

type TestEngine = Engine<FakeSystemTheme, TestWallpaper, FakePictureFolder, TestStore, TestRandom>;

/// Start an engine on the world's fakes and `autostart` (a clone of the shared entry) at `now`.
fn start(world: &World, autostart: &FakeAutostart, now: &ZonedDateTime) -> TestEngine {
    Engine::start(
        Platform {
            theme: world.theme.clone(),
            wallpaper: world.wallpaper.clone(),
            folder: world.folder.clone(),
            store: world.store.clone(),
            autostart: Box::new(autostart.clone()),
        },
        world.random.clone(),
        Capabilities {
            hdr: world.hdr,
            ..Capabilities::default()
        },
        now,
    )
}

/// The base configuration with start with Windows turned off.
fn off() -> Config {
    Config {
        start_with_windows: false,
        ..config()
    }
}

/// The settings toggle: the UI's command, routed as the shell routes it.
fn toggle(engine: &mut TestEngine, on: bool, now: &ZonedDateTime) {
    let message = match request(Command::SetStartWithWindows { on }, engine.config()) {
        Request::Engine(message) => message,
        other => panic!("setStartWithWindows routes to the engine, not {other:?}"),
    };
    engine.handle(message, now);
}

fn lasting() -> Failure {
    Failure::lasting(FailureCause::AccessDenied)
}

fn short() -> Failure {
    Failure::short_lived(FailureCause::NotReady)
}

#[test]
fn first_run_registers() {
    let world = World::new(None, None, original_desktop());
    let autostart = FakeAutostart::new();
    let engine = start(&world, &autostart, &at("12:00"));

    assert_eq!(autostart.calls(), vec![true]);
    assert!(autostart.registered());
    assert!(!shown!(engine).contains(&Problem::StartWithWindowsFailed));
}

#[test]
fn every_start_registers_again() {
    let world = World::with(&config());
    let autostart = FakeAutostart::new();
    autostart.put(true);
    let t0 = at("12:00");

    let engine = start(&world, &autostart, &t0);
    assert_eq!(autostart.calls(), vec![true]);
    drop(engine);

    let _engine = start(&world, &autostart, &plus_mins(&t0, 1));
    assert_eq!(autostart.calls(), vec![true, true]);
}

#[test]
fn saved_off_removes_at_start() {
    let world = World::with(&off());
    let autostart = FakeAutostart::new();
    autostart.put(true);

    let _engine = start(&world, &autostart, &at("12:00"));
    assert_eq!(autostart.calls(), vec![false]);
    assert!(!autostart.registered());
}

#[test]
fn unchanged_messages_make_no_call() {
    let world = World::with(&config());
    let autostart = FakeAutostart::new();
    let t0 = at("12:00");
    let mut engine = start(&world, &autostart, &t0);
    assert_eq!(autostart.calls(), vec![true]);

    engine.handle(Message::Tick, &plus_mins(&t0, 1));
    engine.handle(Message::Woke, &plus_mins(&t0, 2));
    engine.handle(Message::DisplaysChanged, &plus_mins(&t0, 3));
    engine.handle(Message::Settings(config()), &plus_mins(&t0, 4));
    toggle(&mut engine, true, &plus_mins(&t0, 5));
    assert_eq!(autostart.calls(), vec![true]);
}

#[test]
fn toggle_removes_and_registers() {
    let world = World::with(&config());
    let autostart = FakeAutostart::new();
    let t0 = at("12:00");
    let mut engine = start(&world, &autostart, &t0);
    assert_eq!(autostart.calls(), vec![true]);

    toggle(&mut engine, false, &plus_mins(&t0, 1));
    assert_eq!(autostart.calls(), vec![true, false]);
    assert!(!autostart.registered());

    toggle(&mut engine, false, &plus_mins(&t0, 2));
    assert_eq!(autostart.calls(), vec![true, false]);

    toggle(&mut engine, true, &plus_mins(&t0, 3));
    assert_eq!(autostart.calls(), vec![true, false, true]);
    assert!(autostart.registered());
}

#[test]
fn hand_edit_takes_effect_on_the_next_message() {
    let world = World::with(&config());
    let autostart = FakeAutostart::new();
    let t0 = at("12:00");
    let mut engine = start(&world, &autostart, &t0);
    assert_eq!(autostart.calls(), vec![true]);

    world.put_config(&off());
    engine.handle(Message::Tick, &plus_mins(&t0, 1));
    assert_eq!(autostart.calls(), vec![true, false]);
    assert!(!autostart.registered());

    world.put_config(&config());
    engine.handle(Message::Tick, &plus_mins(&t0, 2));
    assert_eq!(autostart.calls(), vec![true, false, true]);
    assert!(autostart.registered());
}

#[test]
fn no_call_while_the_files_are_unread() {
    let world = World::with(&config());
    world.fail_store(Op::Read, StoreFile::Config, short());
    let autostart = FakeAutostart::new();
    let t0 = at("12:00");

    let mut engine = start(&world, &autostart, &t0);
    assert!(autostart.calls().is_empty());

    engine.handle(Message::Tick, &plus_mins(&t0, 1));
    assert_eq!(autostart.calls(), vec![true]);
}

#[test]
fn lasting_failure_shows_at_once_notifies_once_and_retries() {
    let world = World::with(&config());
    let autostart = FakeAutostart::new();
    autostart.fail_next(lasting());
    autostart.fail_next(lasting());
    let t0 = at("12:00");

    let mut engine = start(&world, &autostart, &t0);
    assert_eq!(autostart.calls(), vec![true]);
    assert!(!autostart.registered());
    assert_eq!(shown!(engine), vec![Problem::StartWithWindowsFailed]);
    assert_eq!(notified!(engine), vec![Problem::StartWithWindowsFailed]);

    engine.handle(Message::Tick, &plus_mins(&t0, 1));
    assert_eq!(autostart.calls(), vec![true, true]);
    assert_eq!(shown!(engine), vec![Problem::StartWithWindowsFailed]);
    assert_eq!(notified!(engine), Vec::<Problem>::new());

    engine.handle(Message::Tick, &plus_mins(&t0, 2));
    assert_eq!(autostart.calls(), vec![true, true, true]);
    assert!(autostart.registered());
    assert_eq!(shown!(engine), Vec::<Problem>::new());

    engine.handle(Message::Tick, &plus_mins(&t0, 3));
    assert_eq!(autostart.calls(), vec![true, true, true]);
}

#[test]
fn short_lived_failures_show_after_three_in_a_row() {
    let world = World::with(&config());
    let autostart = FakeAutostart::new();
    autostart.fail_next(short());
    autostart.fail_next(short());
    autostart.fail_next(short());
    let t0 = at("12:00");

    let mut engine = start(&world, &autostart, &t0);
    assert_eq!(shown!(engine), Vec::<Problem>::new());
    assert_eq!(notified!(engine), Vec::<Problem>::new());

    engine.handle(Message::Tick, &plus_mins(&t0, 1));
    assert_eq!(shown!(engine), Vec::<Problem>::new());
    assert_eq!(notified!(engine), Vec::<Problem>::new());

    engine.handle(Message::Tick, &plus_mins(&t0, 2));
    assert_eq!(shown!(engine), vec![Problem::StartWithWindowsFailed]);
    assert_eq!(notified!(engine), vec![Problem::StartWithWindowsFailed]);

    engine.handle(Message::Tick, &plus_mins(&t0, 3));
    assert_eq!(autostart.calls(), vec![true, true, true, true]);
    assert!(autostart.registered());
    assert_eq!(shown!(engine), Vec::<Problem>::new());
}

#[test]
fn failed_removal_then_on_retries_and_clears() {
    let world = World::with(&config());
    let autostart = FakeAutostart::new();
    let t0 = at("12:00");
    let mut engine = start(&world, &autostart, &t0);
    assert_eq!(autostart.calls(), vec![true]);

    autostart.fail_next(lasting());
    toggle(&mut engine, false, &plus_mins(&t0, 1));
    assert_eq!(autostart.calls(), vec![true, false]);
    assert!(autostart.registered());
    assert_eq!(shown!(engine), vec![Problem::StartWithWindowsFailed]);

    toggle(&mut engine, true, &plus_mins(&t0, 2));
    assert_eq!(autostart.calls(), vec![true, false, true]);
    assert!(autostart.registered());
    assert_eq!(shown!(engine), Vec::<Problem>::new());
}
