#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! The runner's unwind boundary (DESIGN.md §4.5): every message and report runs inside it; a panic
//! drops the message, rebuilds the engine from disk with a fresh factory product and records one
//! "recovered" notice; three panics within ten minutes stop all changes with one Stopped update;
//! a remembered lock is restored after the rebuild's ordinary start check.
//!
//! The runner is imported inside each test. Panics are injected by the factory, the report hook or
//! a store wrapper that panics before the armed operation. The fakes are shared by every engine a
//! runner builds, the way the files on disk are.

#[macro_use]
mod support;

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use support::*;
use yaw_core::appearance::Color;
use yaw_core::config::Config;
use yaw_core::engine::Message;
use yaw_core::fakes::{Call, Op};
use yaw_core::interfaces::StoreFile;
use yaw_core::manual_control::{Action, PauseKind};
use yaw_core::state::{Pause, Shown, SlideshowState, State};

fn pause_until_resumed() -> Message {
    Message::Control(Action::Pause(PauseKind::UntilResumed))
}

fn color_at(color: Color, time: &str) -> SlideshowState<Color> {
    SlideshowState {
        current: Some(Shown {
            item: color,
            at: at(time).timestamp(),
        }),
        bag: Vec::new(),
    }
}

fn reads(calls: &[Call], file: StoreFile) -> usize {
    calls.iter().filter(|call| **call == Call::Read(file)).count()
}

/// The three-color, five-minute Light color slideshow of the lock tests: C_LIGHT, C_NEW, C_OTHER.
fn slides() -> Config {
    color_slides_config(&[C_LIGHT, C_NEW, C_OTHER])
}

#[test]
fn start_and_inbox_style_messages_publish_snapshots() {
    use yaw_core::engine::Capabilities;
    use yaw_shell::runner::{Runner, Update};

    let fakes = Fakes::with(&colors_config());
    let reports: Recorder<Update> = Recorder::new();
    let mut runner = Runner::start(
        fakes.factory(),
        Capabilities::default(),
        reports.sink(),
        &at("12:00"),
    );
    assert_eq!(reports.count(), 1, "start reports one snapshot");
    let started = last_snapshot!(reports);
    assert_eq!(started.config, colors_config());
    assert_eq!(fakes.wallpaper.desktop().color, C_LIGHT);
    assert!(!runner.is_stopped());

    let changed = colors_config_with(C_NEW);
    runner.handle(Message::Settings(changed.clone()), &at("12:01"));
    assert_eq!(reports.count(), 2, "one report per message");
    assert_eq!(last_snapshot!(reports).config, changed);
    assert_eq!(fakes.wallpaper.desktop().color, C_NEW);

    runner.handle(Message::Tick, &at("12:02"));
    assert_eq!(reports.count(), 3);
    let ticked = last_snapshot!(reports);
    assert_eq!(ticked.config, changed);
    assert_eq!(
        ticked.time,
        yaw_core::config::TimeOfDay::new(12, 2).unwrap(),
        "the snapshot is made at the message's time"
    );
    assert_eq!(
        runner.next_check(),
        Some(at("12:03").timestamp()),
        "the engine's safety check one minute ahead"
    );
    assert!(!runner.is_stopped());
    assert_eq!(fakes.builds.get(), 1);
}

#[test]
fn panic_drops_message_and_reloads_config_and_state() {
    use yaw_core::engine::Capabilities;
    use yaw_shell::runner::{Runner, Update};

    let fakes = Fakes::with(&colors_config());
    let reports: Recorder<Update> = Recorder::new();
    let mut runner = Runner::start(
        fakes.factory(),
        Capabilities::default(),
        reports.sink(),
        &at("12:00"),
    );
    runner.handle(pause_until_resumed(), &at("12:01"));
    assert!(last_snapshot!(reports).status.paused);
    assert_eq!(fakes.state_on_disk().pause, Some(Pause::UntilResumed));

    // Someone saves another valid config; then the next message panics before it is evaluated.
    let on_disk = colors_config_with(C_OTHER);
    fakes
        .store
        .put(StoreFile::Config, &config_bytes(&on_disk))
        .unwrap();
    fakes.take();
    fakes.trigger.arm(Op::Modified);
    runner.handle(Message::Settings(colors_config_with(C_NEW)), &at("12:02"));

    assert_eq!(fakes.builds.get(), 2, "a fresh factory product");
    assert_eq!(reports.count(), 3, "the recovered snapshot is reported");
    let recovered_snapshot = last_snapshot!(reports);
    assert_eq!(
        recovered_snapshot.config, on_disk,
        "config.json is reloaded; the message is dropped"
    );
    assert!(recovered_snapshot.status.paused, "state.json is reloaded");
    assert_eq!(recovered(&recovered_snapshot), 1);
    let calls = fakes.take();
    assert!(reads(&calls, StoreFile::Config) >= 1, "config.json is read again");
    assert!(reads(&calls, StoreFile::State) >= 1, "state.json is read again");
    assert_eq!(
        fakes.config_content(),
        Some(config_bytes(&on_disk)),
        "the dropped settings were never written"
    );
    assert!(!runner.is_stopped());

    runner.handle(Message::Tick, &at("12:03"));
    assert_eq!(reports.count(), 4);
    let next = last_snapshot!(reports);
    assert_eq!(next.config, on_disk);
    assert_eq!(recovered(&next), 1, "the notice stays single");
    assert_eq!(fakes.builds.get(), 2);
}

#[cfg(windows)]
#[test]
fn recovery_from_file_store_reads_persisted_models() {
    use std::fs;
    use yaw_core::config::LoadOutcome;
    use yaw_core::engine::{Capabilities, Platform};
    use yaw_shell::runner::{Runner, Update};
    use yaw_shell::store::FileStore;

    let dir = TempDir::new();
    let folder = dir.join("Yaw");
    let fakes = Fakes::new(None, None);
    let make = {
        let (theme, wallpaper, pictures) =
            (fakes.theme.clone(), fakes.wallpaper.clone(), fakes.folder.clone());
        let (trigger, builds, folder) = (fakes.trigger.clone(), fakes.builds.clone(), folder.clone());
        move || {
            builds.add();
            (
                Platform {
                    theme: theme.clone(),
                    wallpaper: wallpaper.clone(),
                    folder: pictures.clone(),
                    store: PanicStore {
                        inner: FileStore::new(folder.clone()),
                        trigger: trigger.clone(),
                    },
                    autostart: Box::new(yaw_core::fakes::FakeAutostart::new()),
                },
                TestRandom,
            )
        }
    };
    let reports: Recorder<Update> = Recorder::new();
    let mut runner = Runner::start(make, Capabilities::default(), reports.sink(), &at("12:00"));
    let saved = colors_config_with(C_NEW);
    runner.handle(Message::Settings(saved.clone()), &at("12:01"));
    runner.handle(pause_until_resumed(), &at("12:02"));
    assert_eq!(fakes.builds.get(), 1);

    fakes.trigger.arm(Op::Modified);
    runner.handle(Message::Tick, &at("12:03"));

    assert_eq!(fakes.builds.get(), 2, "the rebuild makes a new file store");
    let snapshot = last_snapshot!(reports);
    assert_eq!(snapshot.config, saved);
    assert!(snapshot.status.paused);
    assert_eq!(recovered(&snapshot), 1);
    let config = Config::load(Some(&fs::read(folder.join("config.json")).unwrap()));
    assert_eq!(config.outcome, LoadOutcome::Loaded);
    assert_eq!(config.config, saved);
    let state = State::load(Some(&fs::read(folder.join("state.json")).unwrap()));
    assert_eq!(state.notice, None);
    assert_eq!(state.state.pause, Some(Pause::UntilResumed));
    for invented in ["config.broken.json", "config.json.tmp", "state.json.tmp"] {
        assert!(!folder.join(invented).exists(), "no {invented}");
    }
    assert!(!runner.is_stopped());
}

#[test]
fn panic_in_first_factory_is_recovered() {
    use yaw_core::engine::Capabilities;
    use yaw_shell::runner::{Runner, Update};

    let fakes = Fakes::with(&colors_config());
    fakes.make_panics.set(1);
    let reports: Recorder<Update> = Recorder::new();
    let runner = Runner::start(
        fakes.factory(),
        Capabilities::default(),
        reports.sink(),
        &at("12:00"),
    );

    assert!(!runner.is_stopped());
    assert_eq!(fakes.builds.get(), 2);
    assert_eq!(reports.count(), 1, "only the recovered engine reports");
    let snapshot = last_snapshot!(reports);
    assert_eq!(recovered(&snapshot), 1);
    assert_eq!(snapshot.config, colors_config());
    assert!(runner.next_check().is_some());
}

#[test]
fn panic_in_report_is_recovered() {
    use yaw_core::engine::Capabilities;
    use yaw_shell::runner::{Runner, Update};

    let fakes = Fakes::with(&colors_config());
    let reports: Recorder<Update> = Recorder::new();
    let mut runner = Runner::start(
        fakes.factory(),
        Capabilities::default(),
        reports.sink_panicking(1),
        &at("12:00"),
    );

    assert!(!runner.is_stopped());
    assert_eq!(
        fakes.builds.get(),
        2,
        "the engine is rebuilt with a fresh factory product"
    );
    assert_eq!(reports.calls(), 2);
    assert_eq!(reports.count(), 1);
    assert_eq!(recovered(&last_snapshot!(reports)), 1);

    runner.handle(Message::Settings(colors_config_with(C_NEW)), &at("12:01"));
    assert_eq!(reports.count(), 2);
    assert_eq!(last_snapshot!(reports).config, colors_config_with(C_NEW));
    assert_eq!(fakes.builds.get(), 2);
}

#[test]
fn rebuilding_panics_count_toward_stop() {
    use yaw_core::engine::Capabilities;
    use yaw_shell::runner::{Runner, Update};

    let fakes = Fakes::with(&colors_config());
    let reports: Recorder<Update> = Recorder::new();
    let mut runner = Runner::start(
        fakes.factory(),
        Capabilities::default(),
        reports.sink(),
        &at("12:00"),
    );
    assert_eq!(fakes.builds.get(), 1);

    // The message panics, and so does every rebuild: three panics in all.
    fakes.make_panics.set(ALWAYS);
    fakes.trigger.arm(Op::Modified);
    runner.handle(Message::Tick, &at("12:01"));

    assert!(runner.is_stopped());
    assert_eq!(runner.next_check(), None);
    assert_eq!(fakes.builds.get(), 3, "the first build and two failed rebuilds");
    let updates = reports.take_all();
    assert_eq!(updates.len(), 2, "the start's snapshot, then Stopped");
    assert!(is_stopped_update!(&updates[1]));
}

#[test]
fn third_close_panic_stops_and_later_inputs_do_nothing() {
    use yaw_core::engine::Capabilities;
    use yaw_shell::runner::{Runner, Update};

    let fakes = Fakes::with(&colors_config());
    let reports: Recorder<Update> = Recorder::new();
    let mut runner = Runner::start(
        fakes.factory(),
        Capabilities::default(),
        reports.sink(),
        &at("12:00"),
    );

    for (time, builds) in [("12:01", 2), ("12:02", 3)] {
        fakes.trigger.arm(Op::Modified);
        runner.handle(Message::Tick, &at(time));
        assert!(!runner.is_stopped(), "recovered at {time}");
        assert_eq!(fakes.builds.get(), builds);
        assert_eq!(recovered(&last_snapshot!(reports)), 1);
    }
    fakes.trigger.arm(Op::Modified);
    runner.handle(Message::Tick, &at("12:03"));

    assert!(runner.is_stopped());
    assert_eq!(runner.next_check(), None);
    let builds = fakes.builds.get();
    assert_eq!(builds, 3, "no rebuild after the third panic");
    let calls = fakes.log.calls().len();
    let count = reports.count();
    let config = fakes.config_content();
    let state = fakes.state_content();
    let stopped = |updates: &[Update]| updates.iter().filter(|update| is_stopped_update!(update)).count();
    assert_eq!(stopped(&reports.take_all()), 1, "one Stopped update");

    runner.handle(Message::Settings(colors_config_with(C_NEW)), &at("12:04"));
    runner.handle(Message::Tick, &at("12:05"));
    runner.handle(Message::Unlocked, &at("12:06"));

    assert_eq!(fakes.builds.get(), builds, "no factory call");
    assert_eq!(fakes.log.calls().len(), calls, "no platform call");
    assert_eq!(reports.count(), 0, "no report");
    assert_eq!(reports.calls() as usize, count, "the report hook is not called");
    assert_eq!(fakes.config_content(), config);
    assert_eq!(fakes.state_content(), state);
    assert!(runner.is_stopped());
    assert_eq!(runner.next_check(), None);
}

#[test]
fn panics_at_ten_minute_intervals_keep_recovering() {
    use yaw_core::engine::Capabilities;
    use yaw_shell::runner::{Runner, Update};

    let fakes = Fakes::with(&colors_config());
    let reports: Recorder<Update> = Recorder::new();
    let mut runner = Runner::start(
        fakes.factory(),
        Capabilities::default(),
        reports.sink(),
        &at("12:00"),
    );

    // Each panic is exactly ten minutes after the previous one, which then no longer counts.
    for (time, builds) in [("12:01", 2), ("12:11", 3), ("12:21", 4)] {
        fakes.trigger.arm(Op::Modified);
        runner.handle(Message::Tick, &at(time));
        assert!(!runner.is_stopped(), "recovered at {time}");
        assert_eq!(fakes.builds.get(), builds);
    }

    runner.handle(Message::Settings(colors_config_with(C_NEW)), &at("12:22"));
    assert!(!runner.is_stopped());
    let snapshot = last_snapshot!(reports);
    assert_eq!(snapshot.config, colors_config_with(C_NEW));
    assert_eq!(recovered(&snapshot), 1);
    let updates = reports.take_all();
    assert!(
        !updates.iter().any(|update| is_stopped_update!(update)),
        "never stopped"
    );
}

#[test]
fn stopped_reporter_panic_is_ignored() {
    use std::cell::Cell;
    use std::rc::Rc;
    use yaw_core::engine::Capabilities;
    use yaw_shell::runner::{Runner, Update};

    let fakes = Fakes::with(&colors_config());
    let snapshots = Rc::new(Cell::new(0_u32));
    let stops = Rc::new(Cell::new(0_u32));
    let report = {
        let (snapshots, stops) = (snapshots.clone(), stops.clone());
        move |update: Update| {
            if is_stopped_update!(&update) {
                stops.set(stops.get() + 1);
                panic!("injected Stopped report panic");
            }
            snapshots.set(snapshots.get() + 1);
            panic!("injected snapshot report panic");
        }
    };
    let mut runner = Runner::start(fakes.factory(), Capabilities::default(), report, &at("12:00"));

    assert!(runner.is_stopped(), "three failed reports stop the runner");
    assert_eq!(runner.next_check(), None);
    assert_eq!(snapshots.get(), 3);
    assert_eq!(stops.get(), 1, "Stopped is reported once");
    assert_eq!(fakes.builds.get(), 3);

    runner.handle(Message::Tick, &at("12:01"));
    assert_eq!(snapshots.get(), 3);
    assert_eq!(stops.get(), 1);
    assert_eq!(fakes.builds.get(), 3);
}

#[test]
fn panicking_payload_is_not_dropped() {
    use yaw_core::engine::Capabilities;
    use yaw_shell::runner::{Runner, Update};

    let fakes = Fakes::with(&colors_config());
    let reports: Recorder<Update> = Recorder::new();
    let mut runner = Runner::start(
        fakes.factory(),
        Capabilities::default(),
        reports.sink(),
        &at("12:00"),
    );

    let drops = Arc::new(AtomicU32::new(0));
    fakes.trigger.arm_bomb(Op::Modified, drops.clone());
    runner.handle(Message::Tick, &at("12:01"));

    assert_eq!(
        drops.load(Ordering::SeqCst),
        0,
        "the caught payload is forgotten, not dropped"
    );
    assert!(!runner.is_stopped());
    assert_eq!(fakes.builds.get(), 2);
    assert_eq!(recovered(&last_snapshot!(reports)), 1);
}

#[test]
fn due_rebuild_steps_once_then_restores_locked() {
    use yaw_core::engine::Capabilities;
    use yaw_shell::runner::{Runner, Update};

    let fakes = Fakes::with(&slides());
    let reports: Recorder<Update> = Recorder::new();
    let mut runner = Runner::start(
        fakes.factory(),
        Capabilities::default(),
        reports.sink(),
        &at("12:00"),
    );
    assert_eq!(
        fakes.state_on_disk().slideshows.shared.light.color,
        color_at(C_LIGHT, "12:00")
    );
    runner.handle(Message::Locked, &at("12:01"));
    fakes.take();

    // The slideshow is due at 12:05. A panic at 12:06: the rebuild's start check steps it once,
    // like a restart, and then the lock is restored.
    fakes.trigger.arm(Op::Modified);
    runner.handle(Message::Tick, &at("12:06"));
    assert_eq!(fakes.builds.get(), 2);
    assert_eq!(set_colors(&fakes.take()), vec![Call::SetColor(C_NEW)]);
    assert_eq!(
        fakes.state_on_disk().slideshows.shared.light.color,
        color_at(C_NEW, "12:06")
    );

    runner.handle(Message::Tick, &at("12:12"));
    runner.handle(Message::Tick, &at("12:20"));
    assert_eq!(mutations(&fakes.take()), Vec::<Call>::new(), "still locked");
    assert_eq!(
        fakes.state_on_disk().slideshows.shared.light.color,
        color_at(C_NEW, "12:06")
    );

    runner.handle(Message::Unlocked, &at("12:21"));
    assert_eq!(
        set_colors(&fakes.take()),
        vec![Call::SetColor(C_OTHER)],
        "one step, no catch-up"
    );
    assert_eq!(
        fakes.state_on_disk().slideshows.shared.light.color,
        color_at(C_OTHER, "12:21")
    );
    assert!(!runner.is_stopped());
}

#[test]
fn not_due_rebuild_restores_locked_before_later_ticks() {
    use yaw_core::engine::Capabilities;
    use yaw_shell::runner::{Runner, Update};

    let fakes = Fakes::with(&slides());
    let reports: Recorder<Update> = Recorder::new();
    let mut runner = Runner::start(
        fakes.factory(),
        Capabilities::default(),
        reports.sink(),
        &at("12:00"),
    );
    runner.handle(Message::Locked, &at("12:01"));
    fakes.take();

    fakes.trigger.arm(Op::Modified);
    runner.handle(Message::Tick, &at("12:03"));
    assert_eq!(fakes.builds.get(), 2);
    assert_eq!(
        mutations(&fakes.take()),
        Vec::<Call>::new(),
        "nothing is due at the rebuild"
    );
    assert_eq!(
        fakes.state_on_disk().slideshows.shared.light.color,
        color_at(C_LIGHT, "12:00")
    );

    runner.handle(Message::Tick, &at("12:10"));
    assert_eq!(
        mutations(&fakes.take()),
        Vec::<Call>::new(),
        "the restored lock holds the slideshow"
    );
    assert_eq!(
        fakes.state_on_disk().slideshows.shared.light.color,
        color_at(C_LIGHT, "12:00")
    );

    runner.handle(Message::Unlocked, &at("12:11"));
    assert_eq!(set_colors(&fakes.take()), vec![Call::SetColor(C_NEW)]);
    assert_eq!(
        fakes.state_on_disk().slideshows.shared.light.color,
        color_at(C_NEW, "12:11")
    );
}

#[test]
fn lock_message_is_remembered_even_when_it_panics() {
    use yaw_core::engine::Capabilities;
    use yaw_shell::runner::{Runner, Update};

    let fakes = Fakes::with(&slides());
    let reports: Recorder<Update> = Recorder::new();
    let mut runner = Runner::start(
        fakes.factory(),
        Capabilities::default(),
        reports.sink(),
        &at("12:00"),
    );

    // The Locked message itself panics; the runner remembered it before handing it over.
    fakes.trigger.arm(Op::Modified);
    runner.handle(Message::Locked, &at("12:01"));
    assert_eq!(fakes.builds.get(), 2);
    fakes.take();

    runner.handle(Message::Tick, &at("12:10"));
    assert_eq!(mutations(&fakes.take()), Vec::<Call>::new(), "locked: no step");
    assert_eq!(
        fakes.state_on_disk().slideshows.shared.light.color,
        color_at(C_LIGHT, "12:00")
    );

    runner.handle(Message::Unlocked, &at("12:11"));
    assert_eq!(set_colors(&fakes.take()), vec![Call::SetColor(C_NEW)]);
    assert_eq!(
        fakes.state_on_disk().slideshows.shared.light.color,
        color_at(C_NEW, "12:11")
    );
}
