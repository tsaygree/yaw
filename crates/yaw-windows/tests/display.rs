#![cfg(windows)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! The monitor names Windows reports (DESIGN.md §6.7, §8), without reading the real displays: the
//! wide-string and name clean-up helpers, the keys the names get (the one-way display key of the
//! monitor path, never the path), and the policy of the read (buffer races retried at most three
//! times, access denied short-lived, other codes through the shared mapping, failed targets
//! skipped), driven by scripted callbacks.
//!
//! All inputs are synthetic: the made-up monitor paths of tests/wallpaper.rs and made-up names.

use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};

use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_GEN_FAILURE, ERROR_INSUFFICIENT_BUFFER,
    ERROR_INVALID_PARAMETER, ERROR_NOT_SUPPORTED, ERROR_SHARING_VIOLATION, WIN32_ERROR,
};
use yaw_core::interfaces::{Failure, FailureCause};
use yaw_core::state::DisplayKey;

const PATH_1: &str = r"\\?\DISPLAY#YAW0001#4&1a2b3c4d&0&UID256#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";
const PATH_2: &str = r"\\?\DISPLAY#YAW0002#4&1a2b3c4d&0&UID257#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";
/// The display keys of PATH_1 and PATH_2 (tests/wallpaper.rs).
const KEY_1: &str = "2a1dd6d28adb6963";
const KEY_2: &str = "4836e6590b867877";

fn key(text: &str) -> DisplayKey {
    DisplayKey(text.to_string())
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn pair(path: &str, name: &str) -> (String, String) {
    (path.to_string(), name.to_string())
}

fn map(pairs: &[(&str, &str)]) -> BTreeMap<DisplayKey, String> {
    pairs
        .iter()
        .map(|(k, name)| (key(k), (*name).to_string()))
        .collect()
}

/// No key or name of `names` holds any part of the synthetic monitor paths.
fn assert_no_raw_ids(names: &BTreeMap<DisplayKey, String>) {
    let text = format!("{names:?}");
    for part in ["DISPLAY", "YAW000", "UID25", "1a2b3c4d", "e6f07b5f", "\\\\?\\"] {
        assert!(!text.contains(part), "{part} in {text}");
    }
    for key in names.keys() {
        assert_eq!(key.0.len(), 16, "{key:?}");
        assert!(
            key.0
                .chars()
                .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c)),
            "{key:?}"
        );
    }
}

/// A scripted query: one result per attempt, in order, with the number of attempts.
struct Script {
    results: RefCell<VecDeque<Result<Vec<u32>, WIN32_ERROR>>>,
    events: RefCell<Vec<String>>,
}

impl Script {
    fn new(results: Vec<Result<Vec<u32>, WIN32_ERROR>>) -> Self {
        Self {
            results: RefCell::new(results.into()),
            events: RefCell::new(Vec::new()),
        }
    }

    fn query(&self) -> Result<Vec<u32>, WIN32_ERROR> {
        self.events.borrow_mut().push("query".to_string());
        self.results
            .borrow_mut()
            .pop_front()
            .expect("no more query attempts are scripted")
    }

    /// Targets 1 and 2 have PATH_1 and PATH_2 with names; target 3 has no name; others fail.
    fn target(&self, id: &u32) -> Result<(String, String), WIN32_ERROR> {
        self.events.borrow_mut().push(format!("target {id}"));
        match id {
            1 => Ok(pair(PATH_1, "Synthetic A")),
            2 => Ok(pair(PATH_2, "Synthetic B")),
            3 => Ok(pair(PATH_1, "")),
            _ => Err(ERROR_GEN_FAILURE),
        }
    }

    fn count(&self, prefix: &str) -> usize {
        self.events
            .borrow()
            .iter()
            .filter(|event| event.starts_with(prefix))
            .count()
    }

    fn remaining(&self) -> usize {
        self.results.borrow().len()
    }

    fn run(&self) -> Result<BTreeMap<DisplayKey, String>, Failure> {
        yaw_windows::display::names_with(|| self.query(), |id| self.target(id))
    }
}

#[test]
fn wide_text_stops_at_nul_and_is_lossy() {
    use yaw_windows::display::wide_text;

    assert_eq!(wide_text(&[]), "");
    assert_eq!(wide_text(&[0, u16::from(b'x')]), "");
    let mut buffer = wide("Synthetic 27\u{2033}");
    buffer.push(0);
    buffer.extend(wide("garbage"));
    buffer.push(0);
    assert_eq!(wide_text(&buffer), "Synthetic 27\u{2033}");
    assert_eq!(wide_text(&wide("No terminator")), "No terminator");
    assert_eq!(
        wide_text(&wide("\u{65E5}\u{672C} \u{30E2}\u{30CB}\u{30BF}\u{30FC}")),
        "\u{65E5}\u{672C} \u{30E2}\u{30CB}\u{30BF}\u{30FC}"
    );
    // An astral character (a surrogate pair) stays one character.
    assert_eq!(wide_text(&wide("A\u{1F5A5}B")), "A\u{1F5A5}B");
    // Unpaired surrogates become the replacement character.
    assert_eq!(
        wide_text(&[u16::from(b'a'), 0xD800, u16::from(b'b'), 0]),
        "a\u{FFFD}b"
    );
    assert_eq!(wide_text(&[0xDC00, u16::from(b'z')]), "\u{FFFD}z");
}

#[test]
fn model_names_remove_controls_and_trim() {
    use yaw_windows::display::model_name;

    for empty in [
        "",
        " ",
        "   ",
        "\t\r\n",
        "\u{0}\u{1F}\u{7F}",
        " \u{85} \u{9F} ",
        "\u{7}",
    ] {
        assert_eq!(model_name(empty), None, "{empty:?}");
    }
    let cases = [
        ("Synthetic 27\u{2033}", "Synthetic 27\u{2033}"),
        ("  OLED 27  ", "OLED 27"),
        ("\tSynthetic\n", "Synthetic"),
        ("OL\u{7}ED\u{1B}", "OLED"),
        (" A \u{7} B ", "A  B"),
        ("Synthetic   Wide", "Synthetic   Wide"),
        (
            "\u{65E5}\u{672C} \u{30E2}\u{30CB}\u{30BF}\u{30FC}",
            "\u{65E5}\u{672C} \u{30E2}\u{30CB}\u{30BF}\u{30FC}",
        ),
        ("\u{0}Synthetic\u{0}", "Synthetic"),
    ];
    for (text, expected) in cases {
        assert_eq!(model_name(text), Some(expected.to_string()), "{text:?}");
    }
}

#[test]
fn names_are_hashed_and_first_usable_duplicate_wins() {
    use yaw_windows::display::names_from;
    use yaw_windows::wallpaper::display_key;

    assert_eq!(display_key(PATH_1).unwrap(), key(KEY_1));
    assert_eq!(display_key(PATH_2).unwrap(), key(KEY_2));

    // Ordinary and cleaned-up names, keyed by the display key.
    let names = names_from([
        pair(PATH_1, "Synthetic 27\u{2033}"),
        pair(PATH_2, " \tOLED\u{7} "),
    ])
    .unwrap();
    assert_eq!(names, map(&[(KEY_1, "Synthetic 27\u{2033}"), (KEY_2, "OLED")]));
    assert_eq!(
        names.keys().cloned().collect::<Vec<_>>(),
        vec![display_key(PATH_1).unwrap(), display_key(PATH_2).unwrap()]
    );
    assert_no_raw_ids(&names);

    // A display without a name is left out.
    let names = names_from([pair(PATH_1, ""), pair(PATH_2, " \u{7} ")]).unwrap();
    assert_eq!(names, BTreeMap::new());
    let names = names_from([pair(PATH_1, "Synthetic A"), pair(PATH_2, "")]).unwrap();
    assert_eq!(names, map(&[(KEY_1, "Synthetic A")]));

    // The same monitor path in another case is the same display: the first name wins.
    let names = names_from([
        pair(PATH_1, "First"),
        pair(&PATH_1.to_ascii_uppercase(), "Second"),
        pair(&PATH_1.to_ascii_lowercase(), "Third"),
    ])
    .unwrap();
    assert_eq!(names, map(&[(KEY_1, "First")]));

    // A target without a name does not take the key from a later one with a name.
    let names = names_from([
        pair(PATH_1, " "),
        pair(&PATH_1.to_ascii_lowercase(), "Later"),
        pair(PATH_2, "Synthetic B"),
    ])
    .unwrap();
    assert_eq!(names, map(&[(KEY_1, "Later"), (KEY_2, "Synthetic B")]));
    assert_no_raw_ids(&names);
}

#[test]
fn empty_name_reads_succeed() {
    use yaw_windows::display::{names_from, names_with};

    assert_eq!(names_from(Vec::<(String, String)>::new()), Ok(BTreeMap::new()));

    // No active path: no target is read.
    let mut targets = 0;
    let names = names_with(
        || Ok(Vec::<u32>::new()),
        |_| {
            targets += 1;
            Ok(pair(PATH_1, "Synthetic"))
        },
    );
    assert_eq!(names, Ok(BTreeMap::new()));
    assert_eq!(targets, 0);

    // Every target fails or has no name.
    let script = Script::new(vec![Ok(vec![3, 4, 5])]);
    assert_eq!(script.run(), Ok(BTreeMap::new()));
    assert_eq!(script.count("query"), 1);
    assert_eq!(script.count("target"), 3);
}

#[test]
fn name_query_retries_only_buffer_races() {
    let race = || -> Result<Vec<u32>, WIN32_ERROR> { Err(ERROR_INSUFFICIENT_BUFFER) };
    let success = || -> Result<Vec<u32>, WIN32_ERROR> { Ok(vec![2, 1]) };
    let scripts = [
        vec![success()],
        vec![race(), success()],
        vec![race(), race(), success()],
    ];
    for results in scripts {
        let attempts = results.len();
        let script = Script::new(results);
        assert_eq!(
            script.run(),
            Ok(map(&[(KEY_1, "Synthetic A"), (KEY_2, "Synthetic B")])),
            "{attempts} attempts"
        );
        // Targets are read only after the successful query, in the order it returned them.
        let mut expected = vec!["query".to_string(); attempts];
        expected.extend(["target 2".to_string(), "target 1".to_string()]);
        assert_eq!(*script.events.borrow(), expected, "{attempts} attempts");
        assert_eq!(script.remaining(), 0);
    }
}

#[test]
fn third_buffer_race_is_short_lived_not_ready() {
    let script = Script::new(vec![
        Err(ERROR_INSUFFICIENT_BUFFER),
        Err(ERROR_INSUFFICIENT_BUFFER),
        Err(ERROR_INSUFFICIENT_BUFFER),
        Ok(vec![1]),
    ]);
    assert_eq!(script.run(), Err(Failure::short_lived(FailureCause::NotReady)));
    assert_eq!(script.count("query"), 3);
    assert_eq!(script.count("target"), 0);
    assert_eq!(script.remaining(), 1, "the fourth attempt is never made");
}

#[test]
fn access_denied_is_short_lived_without_retry() {
    for (results, attempts) in [
        (vec![Err(ERROR_ACCESS_DENIED), Ok(vec![1])], 1),
        (
            vec![
                Err(ERROR_INSUFFICIENT_BUFFER),
                Err(ERROR_ACCESS_DENIED),
                Ok(vec![1]),
            ],
            2,
        ),
    ] {
        let script = Script::new(results);
        assert_eq!(
            script.run(),
            Err(Failure::short_lived(FailureCause::NotReady)),
            "{attempts}"
        );
        assert_eq!(script.count("query"), attempts);
        assert_eq!(script.count("target"), 0);
        assert_eq!(script.remaining(), 1, "no further attempt");
    }
}

#[test]
fn other_query_codes_use_shared_mapping_without_retry() {
    use yaw_windows::failure::check_win32;

    // The shared mapping of a Win32 status (tests/failure_win32.rs).
    let shared = |code: WIN32_ERROR| check_win32(code).unwrap_err();
    assert_eq!(
        shared(ERROR_FILE_NOT_FOUND),
        Failure::lasting(FailureCause::NotFound)
    );
    assert_eq!(
        shared(ERROR_SHARING_VIOLATION),
        Failure::short_lived(FailureCause::NotReady)
    );
    let codes = [
        ERROR_NOT_SUPPORTED,
        ERROR_FILE_NOT_FOUND,
        ERROR_SHARING_VIOLATION,
        ERROR_INVALID_PARAMETER,
        ERROR_GEN_FAILURE,
    ];
    for code in codes {
        for (results, attempts) in [
            (vec![Err(code), Ok(vec![1])], 1),
            (vec![Err(ERROR_INSUFFICIENT_BUFFER), Err(code), Ok(vec![1])], 2),
        ] {
            let script = Script::new(results);
            assert_eq!(
                script.run(),
                Err(shared(code)),
                "code {} after {attempts}",
                code.0
            );
            assert_eq!(script.count("query"), attempts, "code {}", code.0);
            assert_eq!(script.count("target"), 0, "code {}", code.0);
            assert_eq!(script.remaining(), 1, "code {}: no retry", code.0);
        }
    }
}

#[test]
fn individual_target_failures_do_not_hide_other_names() {
    use yaw_windows::display::names_with;

    let calls = RefCell::new(Vec::new());
    let names = names_with(
        || Ok(vec![1u32, 2, 3, 4, 5, 6]),
        |id| {
            calls.borrow_mut().push(*id);
            match id {
                1 => Err(ERROR_GEN_FAILURE),
                2 => Ok(pair(PATH_1, "Synthetic A")),
                3 => Err(ERROR_ACCESS_DENIED),
                4 => Err(ERROR_INSUFFICIENT_BUFFER),
                5 => Ok(pair(PATH_2, "Synthetic B")),
                _ => Err(ERROR_INVALID_PARAMETER),
            }
        },
    );
    assert_eq!(names, Ok(map(&[(KEY_1, "Synthetic A"), (KEY_2, "Synthetic B")])));
    assert_eq!(*calls.borrow(), vec![1, 2, 3, 4, 5, 6]);
    assert_no_raw_ids(&names.unwrap());
}
