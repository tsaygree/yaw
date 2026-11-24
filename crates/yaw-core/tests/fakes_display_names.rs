#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! The display names interface and its fake (DESIGN.md §4.1, §6.7): the fake wallpaper reports the
//! names set on it, only for connected displays, logs each query first and takes scripted
//! failures in order without changing its names or its desktop.
//!
//! The new interface is imported inside each test. All data is synthetic: display keys and names
//! are made up, paths are placeholders that are never touched on disk.

use std::collections::BTreeMap;
use std::path::PathBuf;

use yaw_core::appearance::{Color, Fit};
use yaw_core::state::{DisplayKey, OwnBackground};

fn key(name: &str) -> DisplayKey {
    DisplayKey(name.to_string())
}

/// Connected displays `keys`, each showing a placeholder picture.
fn desktop(keys: &[&str]) -> OwnBackground {
    OwnBackground {
        pictures: keys
            .iter()
            .map(|name| (key(name), Some(PathBuf::from(format!("C:/pictures/{name}.jpg")))))
            .collect(),
        fit: Fit::Center,
        color: Color::rgb(0x12, 0x34, 0x56),
        rotation: None,
    }
}

fn names(pairs: &[(&str, &str)]) -> BTreeMap<DisplayKey, String> {
    pairs
        .iter()
        .map(|(name, text)| (key(name), (*text).to_string()))
        .collect()
}

#[test]
fn names_default_empty_and_calls_are_logged() {
    use yaw_core::fakes::{Call, CallLog, FakeWallpaper, Op};
    use yaw_core::interfaces::DisplayNames;

    let log = CallLog::new();
    let mut wallpaper = FakeWallpaper::new(&log, desktop(&["a", "b"]));
    assert_eq!(wallpaper.display_names(), Ok(BTreeMap::new()));
    assert_eq!(log.calls(), vec![Call::DisplayNames]);
    assert_eq!(Call::DisplayNames.op(), Op::DisplayNames);
}

#[test]
fn names_are_shared_and_filtered_by_current_connection() {
    use yaw_core::fakes::{Call, CallLog, FakeWallpaper};
    use yaw_core::interfaces::DisplayNames;

    let log = CallLog::new();
    let wallpaper = FakeWallpaper::new(&log, desktop(&["a", "b", "c"]));
    let mut other = wallpaper.clone();

    // a and b are named; c is connected without a name; z is named but not connected.
    wallpaper.set_names(names(&[
        ("a", "Synthetic 27\u{2033}"),
        ("b", "Synthetic B"),
        ("z", "Synthetic Z"),
    ]));
    assert_eq!(log.calls(), Vec::<Call>::new(), "setting names logs nothing");
    assert_eq!(
        other.display_names(),
        Ok(names(&[("a", "Synthetic 27\u{2033}"), ("b", "Synthetic B")]))
    );

    // b disconnects, z connects: the result follows the connection.
    wallpaper.set_desktop(desktop(&["a", "c", "z"]));
    assert_eq!(
        other.display_names(),
        Ok(names(&[("a", "Synthetic 27\u{2033}"), ("z", "Synthetic Z")]))
    );
    // b reconnects: its stored name was kept.
    wallpaper.set_desktop(desktop(&["a", "b", "c"]));
    assert_eq!(
        other.display_names(),
        Ok(names(&[("a", "Synthetic 27\u{2033}"), ("b", "Synthetic B")]))
    );

    // Setting names replaces the stored names.
    other.set_names(names(&[("c", "Synthetic C")]));
    let mut first = wallpaper.clone();
    assert_eq!(first.display_names(), Ok(names(&[("c", "Synthetic C")])));
    assert_eq!(log.calls(), vec![Call::DisplayNames; 4]);
    assert_eq!(wallpaper.desktop(), desktop(&["a", "b", "c"]));
}

#[test]
fn scripted_name_failures_are_fifo_and_preserve_models() {
    use yaw_core::fakes::{Call, CallLog, FakeWallpaper, Op};
    use yaw_core::interfaces::{DisplayNames, Failure, FailureCause, Wallpaper};

    let log = CallLog::new();
    let mut wallpaper = FakeWallpaper::new(&log, desktop(&["a", "b"]));
    let stored = names(&[("a", "Synthetic A"), ("b", "Synthetic B"), ("z", "Synthetic Z")]);
    wallpaper.set_names(stored);
    let connected = names(&[("a", "Synthetic A"), ("b", "Synthetic B")]);

    let first = Failure::short_lived(FailureCause::NotReady);
    let second = Failure::lasting(FailureCause::Unsupported);
    let other = Failure::lasting(FailureCause::AccessDenied);
    log.fail_next(Op::DisplayNames, first);
    log.fail_next(Op::DisplayNames, second);
    log.fail_next(Op::Displays, other);

    assert_eq!(wallpaper.display_names(), Err(first));
    assert_eq!(wallpaper.desktop(), desktop(&["a", "b"]));
    assert_eq!(wallpaper.display_names(), Err(second));
    assert_eq!(wallpaper.desktop(), desktop(&["a", "b"]));
    assert_eq!(wallpaper.display_names(), Ok(connected.clone()));
    assert_eq!(wallpaper.display_names(), Ok(connected));
    assert_eq!(log.calls(), vec![Call::DisplayNames; 4]);

    // The failure queued for the display list is still there.
    assert_eq!(wallpaper.displays(), Err(other));
    assert_eq!(wallpaper.desktop(), desktop(&["a", "b"]));
}
