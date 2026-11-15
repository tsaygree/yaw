#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(windows)]

//! The file store (DESIGN.md §4.4): config.json and state.json in the given folder, missing files
//! as None, whole-file replacement through a temporary file and a rename, stale temporary files
//! overwritten, set-aside of a broken config, the real modification instants, and the failure
//! labels of refused replacements and sharing violations.
//!
//! The store is imported inside each test. Everything happens in a test-owned temporary folder with
//! synthetic bytes; files are held open the way another program would hold them.

#[macro_use]
mod support;

use std::fs;
use std::path::{Path, PathBuf};

use support::*;
use yaw_core::interfaces::{Failure, FailureCause, StoreFile};

fn short_not_ready() -> Failure {
    Failure::short_lived(FailureCause::NotReady)
}

fn name(file: StoreFile) -> &'static str {
    match file {
        StoreFile::Config => "config.json",
        StoreFile::State => "state.json",
    }
}

fn tmp(folder: &Path, file: StoreFile) -> PathBuf {
    folder.join(format!("{}.tmp", name(file)))
}

fn no_tmp(folder: &Path) {
    for file in [StoreFile::Config, StoreFile::State] {
        assert!(!tmp(folder, file).exists(), "no {}.tmp remains", name(file));
    }
}

/// A store folder with `file` already holding `bytes`.
fn seeded(dir: &TempDir, file: StoreFile, bytes: &[u8]) -> PathBuf {
    let folder = dir.join("Yaw");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join(name(file)), bytes).unwrap();
    folder
}

#[test]
fn missing_folder_has_no_files() {
    use yaw_core::interfaces::Store;
    use yaw_shell::store::FileStore;

    let dir = TempDir::new();
    let folder = dir.join("Yaw");
    let mut store = FileStore::new(folder.clone());
    assert!(!folder.exists(), "constructing the store creates nothing");

    for file in [StoreFile::Config, StoreFile::State] {
        assert_eq!(store.read(file), Ok(None), "{} reads as missing", name(file));
        assert_eq!(
            store.modified(file),
            Ok(None),
            "{} has no modification instant",
            name(file)
        );
    }
    assert!(!folder.exists(), "reading creates nothing");
}

#[test]
fn writes_both_named_files_and_reports_modified() {
    use yaw_core::interfaces::Store;
    use yaw_shell::store::FileStore;

    let dir = TempDir::new();
    let folder = dir.join("Yaw");
    let mut store = FileStore::new(folder.clone());
    let config: &[u8] = b"\x00\xFFnot json at all {";
    let state: &[u8] = b"state bytes \x01\x02";

    store.write(StoreFile::Config, config).unwrap();
    store.write(StoreFile::State, state).unwrap();

    assert!(folder.is_dir(), "the folder is created on write");
    assert_eq!(fs::read(folder.join("config.json")).unwrap(), config);
    assert_eq!(fs::read(folder.join("state.json")).unwrap(), state);
    assert_eq!(store.read(StoreFile::Config), Ok(Some(config.to_vec())));
    assert_eq!(store.read(StoreFile::State), Ok(Some(state.to_vec())));
    assert_eq!(
        store.modified(StoreFile::Config),
        Ok(Some(mtime(&folder.join("config.json"))))
    );
    assert_eq!(
        store.modified(StoreFile::State),
        Ok(Some(mtime(&folder.join("state.json"))))
    );
    no_tmp(&folder);
}

#[test]
fn replacement_replaces_all_bytes_and_removes_tmp() {
    use yaw_core::interfaces::Store;
    use yaw_shell::store::FileStore;

    let dir = TempDir::new();
    let folder = dir.join("Yaw");
    let mut store = FileStore::new(folder.clone());
    let long = vec![b'x'; 4096];
    let short: &[u8] = b"abc";

    for file in [StoreFile::Config, StoreFile::State] {
        store.write(file, &long).unwrap();
        store.write(file, short).unwrap();
        assert_eq!(
            fs::read(folder.join(name(file))).unwrap(),
            short,
            "{} holds exactly the shorter bytes",
            name(file)
        );
        assert_eq!(store.read(file), Ok(Some(short.to_vec())));
    }
    no_tmp(&folder);
}

#[test]
fn stale_tmp_is_overwritten_not_loaded() {
    use yaw_core::interfaces::Store;
    use yaw_shell::store::FileStore;

    for file in [StoreFile::Config, StoreFile::State] {
        let dir = TempDir::new();
        let folder = seeded(&dir, file, b"old destination");
        fs::write(tmp(&folder, file), b"unrelated stale bytes from an earlier crash").unwrap();
        let mut store = FileStore::new(folder.clone());

        assert_eq!(
            store.read(file),
            Ok(Some(b"old destination".to_vec())),
            "{} reads the destination, not the stale tmp",
            name(file)
        );
        store.write(file, b"new").unwrap();
        assert_eq!(fs::read(folder.join(name(file))).unwrap(), b"new");
        assert!(!tmp(&folder, file).exists(), "the stale tmp is gone");
    }
}

#[test]
fn refused_replace_preserves_destination_and_cleans_tmp() {
    use yaw_core::interfaces::Store;
    use yaw_shell::store::FileStore;

    for file in [StoreFile::Config, StoreFile::State] {
        let dir = TempDir::new();
        let folder = seeded(&dir, file, b"old");
        let target = folder.join(name(file));
        let mut store = FileStore::new(folder.clone());

        // Another program holds the destination open without delete sharing.
        let blocker = hold(&target, SHARE_READ | SHARE_WRITE);
        assert_eq!(store.write(file, b"new bytes"), Err(short_not_ready()));
        assert_eq!(
            fs::read(&target).unwrap(),
            b"old",
            "{} keeps its old bytes",
            name(file)
        );
        assert!(!tmp(&folder, file).exists(), "the tmp is cleaned up");

        drop(blocker);
        store.write(file, b"new bytes").unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"new bytes");
        no_tmp(&folder);
    }
}

#[test]
fn readonly_replace_is_retryable_even_for_equal_bytes() {
    use yaw_core::interfaces::Store;
    use yaw_shell::store::FileStore;

    let dir = TempDir::new();
    let folder = seeded(&dir, StoreFile::Config, b"same");
    let target = folder.join("config.json");
    let mut store = FileStore::new(folder.clone());

    set_read_only(&target, true);
    // The same bytes again: the store does not skip an equal write, so it meets the read-only file.
    assert_eq!(store.write(StoreFile::Config, b"same"), Err(short_not_ready()));
    assert_eq!(fs::read(&target).unwrap(), b"same");
    no_tmp(&folder);

    set_read_only(&target, false);
    store.write(StoreFile::Config, b"different").unwrap();
    assert_eq!(fs::read(&target).unwrap(), b"different");
    no_tmp(&folder);
}

#[test]
fn sharing_violation_on_read_is_retryable() {
    use yaw_core::interfaces::Store;
    use yaw_shell::store::FileStore;

    let dir = TempDir::new();
    let folder = seeded(&dir, StoreFile::Config, b"config bytes");
    let mut store = FileStore::new(folder.clone());

    let blocker = hold(&folder.join("config.json"), 0);
    assert_eq!(store.read(StoreFile::Config), Err(short_not_ready()));

    drop(blocker);
    assert_eq!(store.read(StoreFile::Config), Ok(Some(b"config bytes".to_vec())));
}

#[test]
fn set_aside_replaces_broken_and_missing_source_keeps_it() {
    use yaw_core::interfaces::Store;
    use yaw_shell::store::FileStore;

    let dir = TempDir::new();
    let folder = seeded(&dir, StoreFile::Config, b"broken config bytes");
    fs::write(folder.join("config.broken.json"), b"an older broken file").unwrap();
    fs::write(folder.join("state.json"), b"state bytes").unwrap();
    let mut store = FileStore::new(folder.clone());

    store.set_aside_config().unwrap();
    assert!(!folder.join("config.json").exists(), "config.json is moved away");
    assert_eq!(
        fs::read(folder.join("config.broken.json")).unwrap(),
        b"broken config bytes"
    );

    assert_eq!(
        store.set_aside_config(),
        Err(Failure::lasting(FailureCause::NotFound)),
        "nothing to set aside"
    );
    assert_eq!(
        fs::read(folder.join("config.broken.json")).unwrap(),
        b"broken config bytes",
        "a missing config leaves the broken file as it is"
    );
    assert_eq!(fs::read(folder.join("state.json")).unwrap(), b"state bytes");
    no_tmp(&folder);
}

#[test]
fn refused_set_aside_preserves_both_files() {
    use yaw_core::interfaces::Store;
    use yaw_shell::store::FileStore;

    let dir = TempDir::new();
    let folder = seeded(&dir, StoreFile::Config, b"new broken config");
    let broken = folder.join("config.broken.json");
    fs::write(&broken, b"older broken file").unwrap();
    let mut store = FileStore::new(folder.clone());

    let blocker = hold(&broken, SHARE_READ | SHARE_WRITE);
    assert_eq!(store.set_aside_config(), Err(short_not_ready()));
    assert_eq!(
        fs::read(folder.join("config.json")).unwrap(),
        b"new broken config"
    );
    assert_eq!(fs::read(&broken).unwrap(), b"older broken file");

    drop(blocker);
    store.set_aside_config().unwrap();
    assert!(!folder.join("config.json").exists());
    assert_eq!(fs::read(&broken).unwrap(), b"new broken config");
}

#[test]
fn modified_tracks_explicit_last_write_times() {
    use yaw_core::interfaces::Store;
    use yaw_shell::store::FileStore;

    let dir = TempDir::new();
    let folder = dir.join("Yaw");
    let target = folder.join("config.json");
    let mut store = FileStore::new(folder.clone());
    store.write(StoreFile::Config, b"config").unwrap();

    // Two distinct instants, both exact in the file system's 100-nanosecond units.
    for instant in ["2021-05-06T07:08:09.1234567Z", "2024-02-29T23:59:58.5Z"] {
        let stamp = ts(instant);
        set_mtime(&target, stamp);
        assert_eq!(
            mtime(&target),
            stamp,
            "the file system keeps the explicit instant"
        );
        assert_eq!(store.modified(StoreFile::Config), Ok(Some(mtime(&target))));
        assert_eq!(store.modified(StoreFile::Config), Ok(Some(stamp)));
    }

    store.set_aside_config().unwrap();
    assert_eq!(store.modified(StoreFile::Config), Ok(None));
}
