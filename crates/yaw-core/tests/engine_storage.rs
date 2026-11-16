#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! The storage notice (DESIGN.md §4.4, §4.5, §6.6): when YAW can't read or save config.json or
//! state.json, a notice at the top of the window says so and YAW keeps trying. Every failed store
//! call and every serialization failure of a message counts once for that message; a lasting one
//! shows at once. The notice clears when both files are read and nothing is left to save.
//!
//! The engine and the new problem kind are named inside each test. All data is synthetic.

#[macro_use]
mod engine_support;

use std::path::PathBuf;

use engine_support::*;
use serde_json::Value;
use yaw_core::appearance::{Color, Theme};
use yaw_core::config::Config;
use yaw_core::fakes::{Call, Op};
use yaw_core::interfaces::{Failure, FailureCause, StoreFile};
use yaw_core::problems::Problem;
use yaw_core::state::OwnBackground;

fn short() -> Failure {
    Failure::short_lived(FailureCause::Other)
}

fn lasting() -> Failure {
    Failure::lasting(FailureCause::AccessDenied)
}

const BROKEN: &[u8] = b"{ this is not json";

fn light_color(color: Color) -> Config {
    set_bg(config(), Theme::Light, color_bg(color))
}

/// A picture path that is not valid Unicode, so it can't be written as JSON.
#[cfg(unix)]
fn bad_path() -> PathBuf {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    PathBuf::from(OsStr::from_bytes(b"C:/Users/you/Own/bad\xFF.jpg"))
}

/// A picture path that is not valid Unicode, so it can't be written as JSON.
#[cfg(windows)]
fn bad_path() -> PathBuf {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    let mut wide: Vec<u16> = "C:/Users/you/Own/bad".encode_utf16().collect();
    wide.push(0xD800);
    wide.extend(".jpg".encode_utf16());
    PathBuf::from(OsString::from_wide(&wide))
}

#[test]
fn lasting_initial_reads_show_notice_before_initialization() {
    use yaw_core::engine::Message;
    use yaw_core::problems::Setting;

    for file in [StoreFile::Config, StoreFile::State] {
        let world = World::with(&light_color(C_LIGHT));
        let config_before = world.config_content();
        let state_before = world.store.fake.content(StoreFile::State);
        world.fail_store(Op::Read, file, lasting());
        let mut engine = start!(world, at("12:00"));

        let calls = world.take();
        assert_eq!(count_op(&calls, Op::Write), 0, "{file:?}");
        assert_eq!(count_op(&calls, Op::Displays), 0, "{file:?}");
        assert_eq!(themes(&calls), Vec::<Theme>::new(), "{file:?}");
        assert_eq!(shown!(engine), vec![Problem::FilesNotAccessible], "{file:?}");
        assert_eq!(Problem::FilesNotAccessible.setting(), Setting::Window);
        assert_eq!(notified!(engine), vec![Problem::FilesNotAccessible], "{file:?}");
        assert_eq!(world.config_content(), config_before, "{file:?}");
        assert_eq!(
            world.store.fake.content(StoreFile::State),
            state_before,
            "{file:?}"
        );

        engine.handle(Message::Tick, &at("12:01"));
        assert_eq!(shown!(engine), Vec::<Problem>::new(), "{file:?}");
        assert_eq!(world.desktop().color, C_LIGHT, "{file:?}");
        assert_eq!(world.theme.theme(), Some(Theme::Light), "{file:?}");
    }
}

#[test]
fn modified_errors_count_once_per_message() {
    use yaw_core::engine::Message;

    let world = World::with(&light_color(C_LIGHT));
    let mut engine = start!(world, at("12:00"));
    notified!(engine);
    world.take();

    for (time, expected) in [
        ("12:01", vec![]),
        ("12:02", vec![]),
        ("12:03", vec![Problem::FilesNotAccessible]),
    ] {
        world.fail_store(Op::Modified, StoreFile::Config, short());
        engine.handle(Message::Tick, &at(time));
        assert_eq!(
            count(&world.take(), &Call::Modified(StoreFile::Config)),
            1,
            "{time}"
        );
        assert_eq!(shown!(engine), expected, "{time}");
        assert_eq!(notified!(engine), expected, "{time}");
    }

    engine.handle(Message::Tick, &at("12:04"));
    assert_eq!(shown!(engine), Vec::<Problem>::new());
    assert_eq!(notified!(engine), Vec::<Problem>::new());
}

#[test]
fn multiple_short_failures_do_not_accelerate_threshold() {
    use yaw_core::engine::Message;

    let world = World::with(&light_color(C_LIGHT));
    let mut engine = start!(world, at("12:00"));
    notified!(engine);
    world.take();

    // Each message changes both files and both writes fail short-lived.
    for (time, color) in [("12:01", C_NEW), ("12:02", C_OTHER), ("12:03", C_DARK)] {
        world.fail_store(Op::Write, StoreFile::Config, short());
        world.fail_store(Op::Write, StoreFile::State, short());
        engine.handle(Message::Settings(light_color(color)), &at(time));
        let calls = world.take();
        assert_eq!(count(&calls, &Call::Write(StoreFile::Config)), 1, "{time}");
        assert!(count(&calls, &Call::Write(StoreFile::State)) >= 1, "{time}");
        let notified = notified!(engine);
        if time == "12:03" {
            assert_eq!(notified, vec![Problem::FilesNotAccessible], "{time}");
            assert_eq!(shown!(engine), vec![Problem::FilesNotAccessible], "{time}");
        } else {
            assert_eq!(notified, Vec::<Problem>::new(), "{time}");
            assert_eq!(shown!(engine), Vec::<Problem>::new(), "{time}");
        }
    }

    // A clean message saves everything and clears the notice.
    engine.handle(Message::Tick, &at("12:04"));
    assert_eq!(world.config_on_disk(), light_color(C_DARK));
    assert_eq!(&world.state_on_disk(), engine.state());
    assert_eq!(world.desktop().color, C_DARK);
    assert_eq!(shown!(engine), Vec::<Problem>::new());
    assert_eq!(notified!(engine), Vec::<Problem>::new());
}

#[test]
fn lasting_failure_dominates_short_failure() {
    use yaw_core::engine::Message;

    let world = World::with(&light_color(C_LIGHT));
    let mut engine = start!(world, at("12:00"));
    notified!(engine);
    world.take();

    world.fail_store(Op::Modified, StoreFile::Config, short());
    world.fail_store(Op::Write, StoreFile::State, lasting());
    engine.handle(Message::Settings(light_color(C_NEW)), &at("12:01"));
    let calls = world.take();
    assert!(count(&calls, &Call::Write(StoreFile::State)) >= 1);
    // The state write before the change failed: no wallpaper call; the work is kept for later.
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(engine.config(), &light_color(C_NEW));
    assert!(engine.state().last_applied.unfinished.contains(&a()));
    assert_eq!(shown!(engine), vec![Problem::FilesNotAccessible]);
    assert_eq!(notified!(engine), vec![Problem::FilesNotAccessible]);
}

#[test]
fn later_success_in_same_message_does_not_erase_failure() {
    use yaw_core::engine::Message;

    let world = World::with(&light_color(C_LIGHT));
    world.fail_store(Op::Write, StoreFile::State, lasting());
    let mut engine = start!(world, at("12:00"));
    let calls = world.take();
    assert!(count(&calls, &Call::Write(StoreFile::State)) >= 2);
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    // The later retry caught the file up, but the message had a failure.
    assert_eq!(&world.state_on_disk(), engine.state());
    assert_eq!(shown!(engine), vec![Problem::FilesNotAccessible]);
    assert_eq!(notified!(engine), vec![Problem::FilesNotAccessible]);

    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_eq!(
        mutations(&calls),
        vec![clear_picture(&a()), Call::SetColor(C_LIGHT)]
    );
    assert_eq!(shown!(engine), Vec::<Problem>::new());
}

#[test]
fn set_aside_failure_notice_preserves_config_notice() {
    use yaw_core::engine::Message;

    let world = World::with(&config());
    world.put_config_bytes(BROKEN);
    world.fail(Op::SetAsideConfig, lasting());
    let mut engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(count(&calls, &Call::SetAsideConfig), 1);
    assert_eq!(count(&calls, &Call::Write(StoreFile::Config)), 0);
    assert_eq!(
        shown!(engine),
        vec![Problem::ConfigUnreadable, Problem::FilesNotAccessible]
    );

    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_in_order(&calls, &[Call::SetAsideConfig, Call::Write(StoreFile::Config)]);
    assert_eq!(world.store.fake.broken(), Some(BROKEN.to_vec()));
    assert_eq!(world.config_on_disk(), Config::default());
    assert_eq!(shown!(engine), vec![Problem::ConfigUnreadable]);
}

#[test]
fn post_write_modified_failure_is_reported() {
    use std::cell::Cell;
    use std::rc::Rc;
    use yaw_core::engine::{Capabilities, Engine, Message, Platform};
    use yaw_core::fakes::CallLog;
    use yaw_core::interfaces::Store;

    /// Forwards to the world's store; once armed, fails the Modified right after a successful
    /// config.json write.
    #[derive(Clone)]
    struct Armed {
        inner: TestStore,
        log: CallLog,
        armed: Rc<Cell<bool>>,
    }

    impl Store for Armed {
        fn read(&mut self, file: StoreFile) -> Result<Option<Vec<u8>>, Failure> {
            self.inner.read(file)
        }
        fn write(&mut self, file: StoreFile, content: &[u8]) -> Result<(), Failure> {
            let result = self.inner.write(file, content);
            if result.is_ok() && file == StoreFile::Config && self.armed.replace(false) {
                self.log
                    .fail_next(Op::Modified, Failure::lasting(FailureCause::Other));
            }
            result
        }
        fn modified(&mut self, file: StoreFile) -> Result<Option<jiff::Timestamp>, Failure> {
            self.inner.modified(file)
        }
        fn set_aside_config(&mut self) -> Result<(), Failure> {
            self.inner.set_aside_config()
        }
    }

    // A config.json with an invalid value.
    let valid = light_color(C_LIGHT);
    let mut json: Value = serde_json::from_slice(&config_bytes(&valid)).unwrap();
    *json.pointer_mut("/light/background/color/value").unwrap() = Value::from("nope");
    let world = World::with(&config());
    world.put_config_bytes(&serde_json::to_vec_pretty(&json).unwrap());
    let armed = Rc::new(Cell::new(false));
    let store = Armed {
        inner: world.store.clone(),
        log: world.log.clone(),
        armed: armed.clone(),
    };
    let mut engine = Engine::start(
        Platform {
            theme: world.theme.clone(),
            wallpaper: world.wallpaper.clone(),
            folder: world.folder.clone(),
            store,
            autostart: Box::new(yaw_core::fakes::FakeAutostart::new()),
        },
        world.random.clone(),
        Capabilities {
            hdr: false,
            ..Capabilities::default()
        },
        &at("12:00"),
    );
    let invalid = Problem::InvalidValue("/light/background/color/value".to_string());
    assert_eq!(shown!(engine), vec![invalid]);
    notified!(engine);
    world.take();

    armed.set(true);
    let new = light_color(C_NEW);
    engine.handle(Message::Settings(new.clone()), &at("12:01"));
    let calls = world.take();
    assert_in_order(
        &calls,
        &[
            Call::Modified(StoreFile::Config),
            Call::Write(StoreFile::Config),
            Call::Modified(StoreFile::Config),
        ],
    );
    assert_eq!(world.config_on_disk(), new);
    assert_eq!(world.desktop().color, C_NEW);
    assert_eq!(shown!(engine), vec![Problem::FilesNotAccessible]);
    assert_eq!(notified!(engine), vec![Problem::FilesNotAccessible]);

    // The next message acknowledges YAW's own bytes: no write, no change; the notice clears.
    engine.handle(Message::Tick, &at("12:02"));
    let calls = world.take();
    assert_eq!(count(&calls, &Call::Read(StoreFile::Config)), 1);
    assert_eq!(count(&calls, &Call::Write(StoreFile::Config)), 0);
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(engine.config(), &new);
    assert_eq!(shown!(engine), Vec::<Problem>::new());
}

#[test]
fn config_serialization_failure_is_lasting() {
    use yaw_core::engine::Message;

    let world = World::with(&light_color(C_LIGHT));
    let mut engine = start!(world, at("12:00"));
    notified!(engine);
    let saved = world.config_content();
    world.take();

    let mut background = picture_bg(P);
    background.picture.path = Some(bad_path());
    let unwritable = set_bg(config(), Theme::Light, background);
    engine.handle(Message::Settings(unwritable.clone()), &at("12:01"));
    let calls = world.take();
    assert_eq!(count(&calls, &Call::Write(StoreFile::Config)), 0);
    assert_eq!(world.config_content(), saved);
    assert_eq!(engine.config(), &unwritable);
    assert!(shown!(engine).contains(&Problem::FilesNotAccessible));
    assert!(notified!(engine).contains(&Problem::FilesNotAccessible));

    // Still unwritable: tried again, no new notification.
    engine.handle(Message::Tick, &at("12:02"));
    let calls = world.take();
    assert_eq!(count(&calls, &Call::Write(StoreFile::Config)), 0);
    assert!(shown!(engine).contains(&Problem::FilesNotAccessible));
    assert!(!notified!(engine).contains(&Problem::FilesNotAccessible));

    // Valid settings are written and the notice clears.
    engine.handle(Message::Settings(light_color(C_NEW)), &at("12:03"));
    let calls = world.take();
    assert_eq!(count(&calls, &Call::Write(StoreFile::Config)), 1);
    assert_eq!(world.config_on_disk(), light_color(C_NEW));
    assert!(!shown!(engine).contains(&Problem::FilesNotAccessible));
}

#[test]
fn state_serialization_failure_blocks_wallpaper_and_reports() {
    let desktop = OwnBackground {
        pictures: std::collections::BTreeMap::from([(a(), Some(bad_path()))]),
        ..original_desktop()
    };
    let world = World::new(
        Some(&light_color(C_LIGHT)),
        Some(&yaw_core::state::State::default()),
        desktop.clone(),
    );
    let state_before = world.store.fake.content(StoreFile::State);
    let mut engine = start!(world, at("12:00"));

    let calls = world.take();
    assert_eq!(count(&calls, &Call::Write(StoreFile::State)), 0);
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(world.desktop(), desktop);
    assert_eq!(world.store.fake.content(StoreFile::State), state_before);
    // The snapshot and the marks stay in memory for the retry.
    assert_eq!(engine.state().own_background, Some(desktop));
    assert!(engine.state().last_applied.unfinished.contains(&a()));
    assert_eq!(shown!(engine), vec![Problem::FilesNotAccessible]);
    assert_eq!(notified!(engine), vec![Problem::FilesNotAccessible]);
}

#[test]
fn open_window_consumes_storage_notification() {
    use yaw_core::engine::Message;

    let world = World::with(&light_color(C_LIGHT));
    let mut engine = start!(world, at("12:00"));
    notified!(engine);

    world.fail_store(Op::Modified, StoreFile::Config, lasting());
    engine.handle(Message::Tick, &at("12:01"));
    assert_eq!(engine.take_notifications(true), Vec::<Problem>::new());
    assert_eq!(shown!(engine), vec![Problem::FilesNotAccessible]);
    assert_eq!(notified!(engine), Vec::<Problem>::new());

    engine.handle(Message::Tick, &at("12:02"));
    assert_eq!(shown!(engine), Vec::<Problem>::new());

    // A new failure is a new appearance.
    world.fail_store(Op::Modified, StoreFile::Config, lasting());
    engine.handle(Message::Tick, &at("12:03"));
    assert_eq!(notified!(engine), vec![Problem::FilesNotAccessible]);
}

#[test]
fn invalid_json_is_not_a_storage_failure() {
    use yaw_core::engine::Message;

    let world = World::with(&config());
    world.put_config_bytes(BROKEN);
    let mut engine = start!(world, at("12:00"));
    assert_eq!(world.store.fake.broken(), Some(BROKEN.to_vec()));
    assert_eq!(world.config_on_disk(), Config::default());
    assert_eq!(shown!(engine), vec![Problem::ConfigUnreadable]);
    assert!(!shown!(engine).contains(&Problem::FilesNotAccessible));

    // A store error in the same run does show the notice.
    world.fail_store(Op::Modified, StoreFile::Config, lasting());
    engine.handle(Message::Tick, &at("12:01"));
    assert_eq!(
        shown!(engine),
        vec![Problem::ConfigUnreadable, Problem::FilesNotAccessible]
    );
}
