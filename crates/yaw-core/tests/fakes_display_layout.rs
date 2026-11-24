#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! The display layout read and its fake (DESIGN.md §4.1, §6.7): the fake wallpaper reports one place
//! per connected display in key order, with the names model's name and the rectangle set on it (or
//! a default row of 1920 × 1080 displays), logs each read first and takes scripted failures without
//! changing anything. An implementation without a layout read reports Unsupported.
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
fn layout_lists_connected_displays_in_key_order_with_names_and_places() {
    use yaw_core::fakes::{Call, CallLog, FakeWallpaper, Op};
    use yaw_core::interfaces::{DisplayNames, DisplayPlace};

    let log = CallLog::new();
    let mut wallpaper = FakeWallpaper::new(&log, desktop(&["A", "B", "C"]));
    wallpaper.set_names(names(&[("A", "IPS 27"), ("C", "Portrait 24"), ("Z", "Gone")]));
    wallpaper.set_place(&key("B"), -1080, -420, 1080, 1920);
    assert_eq!(
        log.calls(),
        Vec::<Call>::new(),
        "setting names and places logs nothing"
    );

    assert_eq!(
        wallpaper.display_layout(),
        Ok(vec![
            DisplayPlace {
                key: key("A"),
                name: Some("IPS 27".to_string()),
                left: 0,
                top: 0,
                width: 1920,
                height: 1080,
            },
            DisplayPlace {
                key: key("B"),
                name: None,
                left: -1080,
                top: -420,
                width: 1080,
                height: 1920,
            },
            DisplayPlace {
                key: key("C"),
                name: Some("Portrait 24".to_string()),
                left: 3840,
                top: 0,
                width: 1920,
                height: 1080,
            },
        ])
    );
    assert_eq!(log.calls(), vec![Call::DisplayLayout]);
    assert_eq!(Call::DisplayLayout.op(), Op::DisplayLayout);
}

#[test]
fn scripted_layout_failure_is_returned_once() {
    use yaw_core::fakes::{Call, CallLog, FakeWallpaper, Op};
    use yaw_core::interfaces::{DisplayNames, DisplayPlace, Failure, FailureCause};

    let log = CallLog::new();
    let mut wallpaper = FakeWallpaper::new(&log, desktop(&["A"]));
    let failure = Failure::short_lived(FailureCause::NotReady);
    log.fail_next(Op::DisplayLayout, failure);

    assert_eq!(wallpaper.display_layout(), Err(failure));
    assert_eq!(
        wallpaper.display_layout(),
        Ok(vec![DisplayPlace {
            key: key("A"),
            name: None,
            left: 0,
            top: 0,
            width: 1920,
            height: 1080,
        }])
    );
    assert_eq!(log.calls(), vec![Call::DisplayLayout; 2]);
    assert_eq!(wallpaper.desktop(), desktop(&["A"]));
}

#[test]
fn layout_follows_the_connected_displays() {
    use yaw_core::fakes::{CallLog, FakeWallpaper};
    use yaw_core::interfaces::{DisplayNames, DisplayPlace};

    let place = |name: &str, left: i32, width: u32, height: u32| DisplayPlace {
        key: key(name),
        name: None,
        left,
        top: 0,
        width,
        height,
    };

    let log = CallLog::new();
    let mut wallpaper = FakeWallpaper::new(&log, desktop(&["A", "B"]));
    wallpaper.set_place(&key("A"), 0, 0, 2560, 1440);
    wallpaper.set_place(&key("B"), 2560, 0, 2560, 1440);

    wallpaper.set_desktop(desktop(&["B"]));
    assert_eq!(wallpaper.display_layout(), Ok(vec![place("B", 2560, 2560, 1440)]));

    wallpaper.set_desktop(desktop(&["A", "B", "C"]));
    assert_eq!(
        wallpaper.display_layout(),
        Ok(vec![
            place("A", 0, 2560, 1440),
            place("B", 2560, 2560, 1440),
            place("C", 3840, 1920, 1080),
        ])
    );
}

#[test]
fn a_names_only_implementation_has_no_layout() {
    use yaw_core::interfaces::{DisplayNames, Failure, FailureCause};

    struct NamesOnly;

    impl DisplayNames for NamesOnly {
        fn display_names(&mut self) -> Result<BTreeMap<DisplayKey, String>, Failure> {
            Ok(BTreeMap::new())
        }
    }

    assert_eq!(
        NamesOnly.display_layout(),
        Err(Failure::lasting(FailureCause::Unsupported))
    );
}
