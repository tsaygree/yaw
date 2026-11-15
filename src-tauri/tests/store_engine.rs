#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(windows)]

//! The engine on the real file store (DESIGN.md §4.4): a first run writes both files without a
//! notice, a broken config is set aside before the defaults replace it, and a hand edit is loaded
//! at the next check without being rewritten. Theme, wallpaper and pictures are the core's fakes.
//!
//! The store is imported inside each test. Everything happens in a test-owned temporary folder.

#[macro_use]
mod support;

use std::fs;
use std::path::Path;

use jiff::SignedDuration;
use support::*;
use yaw_core::config::{Config, LoadOutcome};
use yaw_core::contract::ProblemKind;
use yaw_core::state::State;

fn no_tmp(folder: &Path) {
    assert!(!folder.join("config.json.tmp").exists(), "no config.json.tmp");
    assert!(!folder.join("state.json.tmp").exists(), "no state.json.tmp");
}

fn load_config(folder: &Path) -> (Config, LoadOutcome) {
    let bytes = fs::read(folder.join("config.json")).expect("config.json exists");
    let loaded = Config::load(Some(&bytes));
    (loaded.config, loaded.outcome)
}

fn load_state(folder: &Path) -> State {
    let bytes = fs::read(folder.join("state.json")).expect("state.json exists");
    let loaded = State::load(Some(&bytes));
    assert_eq!(loaded.notice, None, "state.json loads");
    loaded.state
}

#[test]
fn first_run_writes_files_without_reset_notice() {
    use yaw_core::engine::{Capabilities, Engine, Platform};
    use yaw_shell::store::FileStore;

    let dir = TempDir::new();
    let folder = dir.join("Yaw");
    let fakes = Fakes::new(None, None);
    let engine = Engine::start(
        Platform {
            theme: fakes.theme.clone(),
            wallpaper: fakes.wallpaper.clone(),
            folder: fakes.folder.clone(),
            store: FileStore::new(folder.clone()),
            autostart: Box::new(yaw_core::fakes::FakeAutostart::new()),
        },
        TestRandom,
        Capabilities::default(),
        &at("12:00"),
    );

    let (config, outcome) = load_config(&folder);
    assert_eq!(outcome, LoadOutcome::Loaded, "config.json loads");
    assert_eq!(&config, engine.config());
    assert_eq!(&load_state(&folder), engine.state());
    let kinds = problem_kinds(&engine.snapshot(&at("12:00")));
    assert!(!kinds.contains(&ProblemKind::StateReset), "no state reset notice");
    assert!(
        !kinds.contains(&ProblemKind::ConfigUnreadable),
        "no unreadable-config notice"
    );
    assert!(!folder.join("config.broken.json").exists());
    no_tmp(&folder);
}

#[test]
fn broken_config_is_moved_before_defaults_replace_it() {
    use yaw_core::engine::{Capabilities, Engine, Message, Platform};
    use yaw_core::interfaces::StoreFile;
    use yaw_shell::store::FileStore;

    let broken: &[u8] = b"{ this is not json";
    let dir = TempDir::new();
    let folder = dir.join("Yaw");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("config.json"), broken).unwrap();

    let fakes = Fakes::new(None, None);
    let mut engine = Engine::start(
        Platform {
            theme: fakes.theme.clone(),
            wallpaper: fakes.wallpaper.clone(),
            folder: fakes.folder.clone(),
            store: FileStore::new(folder.clone()),
            autostart: Box::new(yaw_core::fakes::FakeAutostart::new()),
        },
        TestRandom,
        Capabilities::default(),
        &at("12:00"),
    );

    assert_eq!(fs::read(folder.join("config.broken.json")).unwrap(), broken);
    let (config, outcome) = load_config(&folder);
    assert_eq!(outcome, LoadOutcome::Loaded, "the defaults replace config.json");
    assert_eq!(config, Config::default());
    assert!(folder.join("state.json").exists());
    no_tmp(&folder);
    let started = problem_kinds(&engine.snapshot(&at("12:00")));
    assert!(started.contains(&ProblemKind::ConfigUnreadable));

    engine.handle(Message::Tick, &at("12:01"));
    let ticked = problem_kinds(&engine.snapshot(&at("12:01")));
    assert_eq!(fs::read(folder.join("config.broken.json")).unwrap(), broken);
    no_tmp(&folder);

    // The notices follow the core's own rules: the same run on the core's fake store gives the
    // same problems, at the start and after the check.
    let reference = Fakes::new(None, None);
    reference.store.put(StoreFile::Config, broken).unwrap();
    let mut model = Engine::start(
        Platform {
            theme: reference.theme.clone(),
            wallpaper: reference.wallpaper.clone(),
            folder: reference.folder.clone(),
            store: reference.store.clone(),
            autostart: Box::new(yaw_core::fakes::FakeAutostart::new()),
        },
        TestRandom,
        Capabilities::default(),
        &at("12:00"),
    );
    assert_eq!(reference.store.broken(), Some(broken.to_vec()));
    assert_eq!(started, problem_kinds(&model.snapshot(&at("12:00"))));
    model.handle(Message::Tick, &at("12:01"));
    assert_eq!(ticked, problem_kinds(&model.snapshot(&at("12:01"))));
}

#[test]
fn hand_edit_is_loaded_on_next_tick() {
    use yaw_core::engine::{Capabilities, Engine, Message, Platform};
    use yaw_shell::store::FileStore;

    let dir = TempDir::new();
    let folder = dir.join("Yaw");
    fs::create_dir_all(&folder).unwrap();
    let target = folder.join("config.json");
    fs::write(&target, config_bytes(&colors_config())).unwrap();
    fs::write(folder.join("state.json"), state_bytes(&State::default())).unwrap();

    let fakes = Fakes::new(None, None);
    let mut engine = Engine::start(
        Platform {
            theme: fakes.theme.clone(),
            wallpaper: fakes.wallpaper.clone(),
            folder: fakes.folder.clone(),
            store: FileStore::new(folder.clone()),
            autostart: Box::new(yaw_core::fakes::FakeAutostart::new()),
        },
        TestRandom,
        Capabilities::default(),
        &at("12:00"),
    );
    assert_eq!(fakes.wallpaper.desktop().color, C_LIGHT);

    // The user edits config.json by hand: another Light color, saved with Windows line endings.
    let edited = colors_config_with(C_NEW);
    let text = edited.to_json().unwrap().replace('\n', "\r\n");
    let stored = mtime(&target);
    fs::write(&target, text.as_bytes()).unwrap();
    let stamp = stored.checked_sub(SignedDuration::from_hours(1)).unwrap();
    set_mtime(&target, stamp);

    engine.handle(Message::Tick, &at("12:01"));
    let snapshot = engine.snapshot(&at("12:01"));
    assert_eq!(snapshot.config, edited, "the edit is loaded");
    assert_eq!(fakes.wallpaper.desktop().color, C_NEW, "and applied");
    assert_eq!(
        fs::read(&target).unwrap(),
        text.as_bytes(),
        "the hand-edited file is not rewritten"
    );
    assert_eq!(mtime(&target), stamp, "config.json was not written again");
    no_tmp(&folder);
}
