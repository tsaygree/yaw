#![cfg(windows)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! The display layout Windows reports (DESIGN.md §6.7, §8), without reading the real displays: each
//! active path becomes a place with the one-way display key of its monitor path (never the path),
//! its cleaned name and its desktop rectangle; paths without a source mode are skipped and the first
//! path of a key wins. The read follows the policy of the names read (buffer races retried at most
//! three times, access denied short-lived, other codes through the shared mapping, failed records
//! skipped), driven by scripted callbacks.
//!
//! All inputs are synthetic: the made-up monitor paths of tests/display.rs and made-up names.

use std::cell::RefCell;
use std::collections::VecDeque;

use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_GEN_FAILURE, ERROR_INSUFFICIENT_BUFFER,
    ERROR_INVALID_PARAMETER, ERROR_NOT_SUPPORTED, ERROR_SHARING_VIOLATION, WIN32_ERROR,
};
use yaw_core::interfaces::{Failure, FailureCause};
use yaw_core::state::DisplayKey;

const PATH_1: &str = r"\\?\DISPLAY#YAW0001#4&1a2b3c4d&0&UID256#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";
const PATH_2: &str = r"\\?\DISPLAY#YAW0002#4&1a2b3c4d&0&UID257#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";
const PATH_3: &str = r"\\?\DISPLAY#YAW0003#4&1a2b3c4d&0&UID258#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";
/// The display keys of PATH_1 and PATH_2 (tests/wallpaper.rs).
const KEY_1: &str = "2a1dd6d28adb6963";
const KEY_2: &str = "4836e6590b867877";

type Rect = (i32, i32, u32, u32);

fn key(text: &str) -> DisplayKey {
    DisplayKey(text.to_string())
}

fn record(path: &str, name: &str, rect: Option<Rect>) -> yaw_windows::display::PathRecord {
    yaw_windows::display::PathRecord {
        path: path.to_string(),
        name: name.to_string(),
        rect,
    }
}

fn place(display: DisplayKey, name: Option<&str>, rect: Rect) -> yaw_core::interfaces::DisplayPlace {
    yaw_core::interfaces::DisplayPlace {
        key: display,
        name: name.map(str::to_string),
        left: rect.0,
        top: rect.1,
        width: rect.2,
        height: rect.3,
    }
}

/// No key or name of the places holds any part of the synthetic monitor paths.
fn assert_no_raw_ids(places: &[yaw_core::interfaces::DisplayPlace]) {
    let text = format!("{places:?}");
    for part in ["DISPLAY", "YAW000", "UID25", "1a2b3c4d", "e6f07b5f", "\\\\?\\"] {
        assert!(!text.contains(part), "{part} in {text}");
    }
}

/// The records of the scripted paths: 1 and 2 are PATH_1 and PATH_2, anything else fails.
fn records(id: &u32) -> Result<yaw_windows::display::PathRecord, WIN32_ERROR> {
    match id {
        1 => Ok(record(PATH_1, "IPS 27", Some((0, 0, 2560, 1440)))),
        2 => Ok(record(PATH_2, "OLED 27", Some((2560, 0, 2560, 1440)))),
        _ => Err(ERROR_GEN_FAILURE),
    }
}

/// A scripted query: one result per attempt, in order, counting the attempts.
struct Script {
    results: RefCell<VecDeque<Result<Vec<u32>, WIN32_ERROR>>>,
    queries: RefCell<usize>,
}

impl Script {
    fn new(results: Vec<Result<Vec<u32>, WIN32_ERROR>>) -> Self {
        Self {
            results: RefCell::new(results.into()),
            queries: RefCell::new(0),
        }
    }

    fn query(&self) -> Result<Vec<u32>, WIN32_ERROR> {
        *self.queries.borrow_mut() += 1;
        self.results
            .borrow_mut()
            .pop_front()
            .expect("a scripted result per query")
    }

    fn layout(&self) -> Result<Vec<yaw_core::interfaces::DisplayPlace>, Failure> {
        yaw_windows::display::layout_with(|| self.query(), records)
    }

    fn queries(&self) -> usize {
        *self.queries.borrow()
    }
}

#[test]
fn places_hash_paths_clean_names_and_keep_rectangles() {
    use yaw_windows::display::places_from;
    use yaw_windows::wallpaper::display_key;

    let places = places_from([
        record(PATH_2, "  OLED 27 \u{7}", Some((2560, 0, 2560, 1440))),
        record(PATH_1, "IPS 27", Some((0, 0, 2560, 1440))),
        record(PATH_3, "  ", Some((5120, 0, 1080, 1920))),
    ])
    .unwrap();

    let mut expected = vec![
        place(key(KEY_1), Some("IPS 27"), (0, 0, 2560, 1440)),
        place(key(KEY_2), Some("OLED 27"), (2560, 0, 2560, 1440)),
        place(display_key(PATH_3).unwrap(), None, (5120, 0, 1080, 1920)),
    ];
    expected.sort_by(|left, right| left.key.cmp(&right.key));
    assert_eq!(places, expected);
    assert_no_raw_ids(&places);
}

#[test]
fn paths_without_a_source_mode_are_skipped_and_the_first_path_of_a_key_wins() {
    use yaw_windows::display::places_from;

    let places = places_from([
        record(PATH_1, "None", None),
        record(PATH_1, "First", Some((0, 0, 1920, 1080))),
        record(PATH_1, "Second", Some((1920, 0, 2560, 1440))),
    ]);
    assert_eq!(
        places,
        Ok(vec![place(key(KEY_1), Some("First"), (0, 0, 1920, 1080))])
    );
}

#[test]
fn layout_reads_retry_buffer_races_and_map_errors_like_names() {
    use yaw_windows::display::{layout_with, names_with};

    let both = vec![
        place(key(KEY_1), Some("IPS 27"), (0, 0, 2560, 1440)),
        place(key(KEY_2), Some("OLED 27"), (2560, 0, 2560, 1440)),
    ];

    let script = Script::new(vec![Err(ERROR_INSUFFICIENT_BUFFER), Ok(vec![1, 2])]);
    assert_eq!(script.layout(), Ok(both));
    assert_eq!(script.queries(), 2);

    let script = Script::new(vec![
        Err(ERROR_INSUFFICIENT_BUFFER),
        Err(ERROR_INSUFFICIENT_BUFFER),
        Err(ERROR_INSUFFICIENT_BUFFER),
        Ok(vec![1]),
    ]);
    assert_eq!(script.layout(), Err(Failure::short_lived(FailureCause::NotReady)));
    assert_eq!(script.queries(), 3);

    let script = Script::new(vec![Err(ERROR_ACCESS_DENIED), Ok(vec![1])]);
    assert_eq!(script.layout(), Err(Failure::short_lived(FailureCause::NotReady)));
    assert_eq!(script.queries(), 1);

    for code in [
        ERROR_FILE_NOT_FOUND,
        ERROR_GEN_FAILURE,
        ERROR_NOT_SUPPORTED,
        ERROR_INVALID_PARAMETER,
        ERROR_SHARING_VIOLATION,
    ] {
        let names = names_with(
            || Err::<Vec<u32>, WIN32_ERROR>(code),
            |_| Ok((PATH_1.to_string(), "IPS 27".to_string())),
        );
        let layout = layout_with(|| Err::<Vec<u32>, WIN32_ERROR>(code), records);
        match names {
            Err(failure) => assert_eq!(layout, Err(failure), "code {}", code.0),
            Ok(map) => {
                assert!(map.is_empty(), "code {}", code.0);
                assert_eq!(layout, Ok(Vec::new()), "code {}", code.0);
            }
        }
    }
}

#[test]
fn failed_records_are_skipped() {
    use yaw_windows::display::layout_with;

    let layout = layout_with(|| Ok(vec![3_u32, 2]), records);
    assert_eq!(
        layout,
        Ok(vec![place(key(KEY_2), Some("OLED 27"), (2560, 0, 2560, 1440))])
    );
}
