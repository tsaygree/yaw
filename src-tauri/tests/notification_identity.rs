#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(windows)]

//! YAW's notification identity at start (DESIGN.md §4.4, §9.4): a build in Cargo's target folder
//! keeps PowerShell's identity and registers nothing; any other build registers its identifier once
//! and uses it, or falls back to PowerShell's when registering fails. The icon Windows shows comes
//! from `icon.png` in YAW's folder, written only when missing or different, and the identity is
//! registered only after that file is on disk, with its path. In `create`, the identity is
//! registered before the tray state exists, so before anything can notify.
//!
//! The tray module is imported inside each test, so that this file stands alone. `create` needs a
//! real `tauri::App` and tray icon, so its wiring and order are read from the sources. Paths are
//! placeholders or temporary folders; no registry key is written.

#[macro_use]
mod support;

use std::cell::Cell;
use std::fs;
use std::path::{Path, PathBuf};

use support::*;

/// YAW's bundled 128×128 icon, the bytes `icon.png` must hold.
const ICON: &[u8] = include_bytes!("../icons/128x128.png");

/// Builds that run from Cargo's target folder.
const TARGET_BUILDS: [&str; 3] = [
    r"C:\Synthetic\yaw\target\release\yaw.exe",
    r"C:\Synthetic\yaw\target\debug\yaw.exe",
    r"C:\Synthetic\yaw\TARGET\Release\yaw.exe",
];

/// Every other kind of program path, and none at all.
fn other_builds() -> [Option<&'static Path>; 4] {
    [
        Some(Path::new(r"C:\Synthetic\Programs\YAW\yaw.exe")),
        Some(Path::new(r"C:\Synthetic\yaw\target\release\deps\yaw.exe")),
        Some(Path::new("yaw.exe")),
        None,
    ]
}

#[test]
fn a_target_build_keeps_powershell_and_registers_nothing() {
    use yaw_shell::tray::{AppId, identity};

    let calls = Cell::new(0u32);
    for exe in TARGET_BUILDS {
        let id = identity(Some(Path::new(exe)), || {
            calls.set(calls.get() + 1);
            true
        });
        assert_eq!(id, AppId::PowerShell, "{exe}");
    }
    assert_eq!(calls.get(), 0, "nothing is registered");
}

#[test]
fn any_other_build_registers_once_and_uses_the_identifier() {
    use yaw_shell::tray::{AppId, identity};

    for exe in other_builds() {
        let calls = Cell::new(0u32);
        let id = identity(exe, || {
            calls.set(calls.get() + 1);
            true
        });
        assert_eq!(id, AppId::Identifier, "{exe:?}");
        assert_eq!(calls.get(), 1, "registered once: {exe:?}");
    }
}

#[test]
fn a_failed_registration_falls_back_to_powershell() {
    use yaw_shell::tray::{AppId, identity};

    for exe in other_builds() {
        let calls = Cell::new(0u32);
        let id = identity(exe, || {
            calls.set(calls.get() + 1);
            false
        });
        assert_eq!(id, AppId::PowerShell, "{exe:?}");
        assert_eq!(calls.get(), 1, "registered once: {exe:?}");
    }
}

#[test]
fn notification_icon_writes_yaws_icon_into_a_new_folder() {
    use yaw_shell::tray::notification_icon;

    let tmp = TempDir::new();
    let folder = tmp.join("Yaw");
    assert!(!folder.exists());

    assert_eq!(notification_icon(&folder).unwrap(), folder.join("icon.png"));
    assert_eq!(fs::read(folder.join("icon.png")).unwrap(), ICON);
}

#[test]
fn notification_icon_replaces_a_different_file() {
    use yaw_shell::tray::notification_icon;

    let tmp = TempDir::new();
    let folder = tmp.join("Yaw");
    fs::create_dir(&folder).unwrap();
    let path = folder.join("icon.png");

    fs::write(&path, b"not an icon").unwrap();
    assert_eq!(notification_icon(&folder).unwrap(), path);
    assert_eq!(fs::read(&path).unwrap(), ICON, "a foreign file is replaced");

    fs::write(&path, &ICON[..ICON.len() / 2]).unwrap();
    assert_eq!(notification_icon(&folder).unwrap(), path);
    assert_eq!(fs::read(&path).unwrap(), ICON, "a truncated icon is replaced");
}

#[test]
fn notification_icon_leaves_an_identical_file_untouched() {
    use yaw_shell::tray::notification_icon;

    let tmp = TempDir::new();
    let folder = tmp.join("Yaw");
    fs::create_dir(&folder).unwrap();
    let path = folder.join("icon.png");
    fs::write(&path, ICON).unwrap();
    set_mtime(&path, ts("2020-01-02T03:04:05Z"));

    assert_eq!(notification_icon(&folder).unwrap(), path);
    assert_eq!(mtime(&path), ts("2020-01-02T03:04:05Z"), "not written again");
    assert_eq!(fs::read(&path).unwrap(), ICON);
}

#[test]
fn notification_icon_reports_a_folder_it_cannot_create() {
    use yaw_shell::tray::notification_icon;

    let tmp = TempDir::new();
    fs::write(tmp.join("file"), b"a file, not a folder").unwrap();

    assert!(notification_icon(&tmp.join("file").join("Yaw")).is_err());
}

#[test]
fn the_icon_is_on_disk_before_the_identity_is_registered() {
    use yaw_shell::tray::register_with_icon;

    for registered in [true, false] {
        let tmp = TempDir::new();
        let folder = tmp.join("Yaw");
        assert!(!folder.exists());
        let calls = Cell::new(0u32);

        let result = register_with_icon(&folder, |icon| {
            calls.set(calls.get() + 1);
            assert_eq!(icon, folder.join("icon.png"), "registered with the icon's path");
            assert_eq!(fs::read(icon).unwrap(), ICON, "the icon is on disk first");
            registered
        });

        assert_eq!(result, registered, "the registration's result is returned");
        assert_eq!(calls.get(), 1, "registered once");
    }
}

#[test]
fn no_identity_is_registered_without_its_icon() {
    use yaw_shell::tray::register_with_icon;

    let tmp = TempDir::new();
    fs::write(tmp.join("file"), b"a file, not a folder").unwrap();
    let calls = Cell::new(0u32);

    let result = register_with_icon(&tmp.join("file").join("Yaw"), |_| {
        calls.set(calls.get() + 1);
        true
    });

    assert!(!result);
    assert_eq!(calls.get(), 0, "nothing is registered without the icon");
}

/// The shell's source folder.
fn source_folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

/// A source file's text with all whitespace removed.
fn compact(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

fn compact_source(name: &str) -> String {
    let path = source_folder().join(name);
    compact(&fs::read_to_string(&path).unwrap_or_else(|_| panic!("{name} is readable")))
}

/// Asserts that `wanted` occur in `text` in this order, each after the end of the one before.
fn assert_in_order(file: &str, text: &str, wanted: &[&str]) {
    let mut from = 0;
    for piece in wanted {
        match text[from..].find(piece) {
            Some(at) => from += at + piece.len(),
            None => panic!("{file}: `{piece}` is missing, or not after the strings before it in {wanted:?}"),
        }
    }
}

#[test]
fn the_identity_is_registered_before_anything_can_notify() {
    let main = compact_source("main.rs");
    assert_in_order(
        "main.rs",
        &main,
        &["tray::create(app,&folder,", "yaw_shell::start("],
    );

    let tray = compact_source("tray.rs");
    let create = tray
        .find("pubfncreate(")
        .map(|at| &tray[at..])
        .expect("tray.rs: `pub fn create(` is missing");
    assert_in_order(
        "tray.rs after `pub fn create(`",
        create,
        &[
            "identity(std::env::current_exe()",
            "register_with_icon(folder,",
            "AppIdentity::default()",
            ".register(&identifier,\"YAW\",icon",
            "AppId::PowerShell=>Toast::POWERSHELL_APP_ID",
            "AppId::Identifier=>identifier",
            "app.manage(TrayState{",
        ],
    );

    let mut toasts = 0;
    let mut identity_toasts = 0;
    for entry in fs::read_dir(source_folder()).unwrap() {
        let path = entry.unwrap().path();
        if path.is_file() && path.extension().is_some_and(|extension| extension == "rs") {
            let text = compact(&fs::read_to_string(&path).unwrap());
            toasts += text.matches("Toast::new(").count();
            identity_toasts += text.matches("Toast::new(&state.identity)").count();
        }
    }
    assert_eq!(toasts, 1, "one place creates notifications");
    assert_eq!(identity_toasts, 1, "and it uses the identity chosen in `create`");
}
