#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! The slideshow rules (DESIGN.md §6.3): the supported picture types and their play order, when an
//! item has shown for its interval, one step at most after a sleep, the shuffle bag and its rounds,
//! and positions that survive a round trip through `state.json`.
//!
//! The API under test is imported inside each test, so that this file stands alone. The random
//! generators are defined inside each test by `generator!`. All data is synthetic: made-up colors,
//! `/`-separated made-up paths and fixed instants; nothing reads the clock, the disk or the desktop.

use std::path::PathBuf;

use jiff::{SignedDuration, Timestamp};
use yaw_core::appearance::Color;
use yaw_core::config::Interval;
use yaw_core::state::{Shown, SlideshowState};

/// Defines `Bits` inside the calling test: a source of 64 random bits that counts its draws. It is
/// SplitMix64 from its seed when `seeded`, otherwise it returns `state` every time.
macro_rules! generator {
    () => {
        use yaw_core::slideshow::Random;

        #[derive(Debug, Clone, PartialEq, Eq)]
        struct Bits {
            seeded: bool,
            state: u64,
            draws: usize,
        }

        impl Random for Bits {
            fn next_u64(&mut self) -> u64 {
                self.draws += 1;
                if !self.seeded {
                    return self.state;
                }
                self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
                let mut z = self.state;
                z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
                z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
                z ^ (z >> 31)
            }
        }
    };
}

/// A generator that always returns `value` (needs `generator!` in scope).
macro_rules! constant {
    ($value:expr) => {
        Bits {
            seeded: false,
            state: $value,
            draws: 0,
        }
    };
}

/// A SplitMix64 generator starting at `seed` (needs `generator!` in scope).
macro_rules! seeded {
    ($seed:expr) => {
        Bits {
            seeded: true,
            state: $seed,
            draws: 0,
        }
    };
}

/// The fixed instant T of the examples: 2026-11-13 at 12:00 UTC.
fn t0() -> Timestamp {
    "2026-11-13T12:00:00Z".parse().unwrap()
}

/// `at` moved by a number of seconds (negative: earlier).
fn plus_secs(at: Timestamp, seconds: i64) -> Timestamp {
    at.checked_add(SignedDuration::from_secs(seconds)).unwrap()
}

/// `at` moved by a number of minutes.
fn plus_mins(at: Timestamp, minutes: i64) -> Timestamp {
    at.checked_add(SignedDuration::from_mins(minutes)).unwrap()
}

/// `at` moved by a number of nanoseconds.
fn plus_nanos(at: Timestamp, nanos: i64) -> Timestamp {
    at.checked_add(SignedDuration::from_nanos(nanos)).unwrap()
}

fn interval(minutes: u32) -> Interval {
    Interval::new(minutes).unwrap()
}

/// `n` distinct colors, `#000000`, `#010000`, ... (a, b, c, d, ... in the examples).
fn colors(n: u8) -> Vec<Color> {
    (0..n).map(|i| Color::rgb(i, 0, 0)).collect()
}

fn path(text: &str) -> PathBuf {
    PathBuf::from(text)
}

fn paths(texts: &[&str]) -> Vec<PathBuf> {
    texts.iter().map(|text| path(text)).collect()
}

/// A position with nothing shown yet and an empty bag.
fn empty<T>() -> SlideshowState<T> {
    SlideshowState {
        current: None,
        bag: Vec::new(),
    }
}

/// A position showing `item` since `at`, with the remaining `bag`.
fn shown<T>(item: T, at: Timestamp, bag: Vec<T>) -> SlideshowState<T> {
    SlideshowState {
        current: Some(Shown { item, at }),
        bag,
    }
}

// ---------------------------------------------------------------------------------------------
// Showing and timing
// ---------------------------------------------------------------------------------------------

#[test]
fn first_show_and_saved_position_respect_interval() {
    use yaw_core::slideshow::{Play, show};
    generator!();
    let play = |shuffle: bool| Play {
        interval: interval(5),
        shuffle,
    };
    let items = colors(4);
    let [a, b, c, d] = [items[0], items[1], items[2], items[3]];
    let items_before = items.clone();
    let start = empty::<Color>();
    let start_before = start.clone();
    let mut random = constant!(u64::MAX);

    let first = show(&start, &items, play(false), t0(), &mut random).unwrap();
    assert_eq!(first, shown(a, t0(), vec![]));
    assert_eq!(random.draws, 0);

    let almost = plus_secs(plus_mins(t0(), 5), -1);
    let saved = show(&first, &items, play(false), almost, &mut random).unwrap();
    assert_eq!(saved, first, "before its interval the saved position stays");
    assert_eq!(random.draws, 0);

    let deadline = plus_mins(t0(), 5);
    let next = show(&saved, &items, play(false), deadline, &mut random).unwrap();
    assert_eq!(next, shown(b, deadline, vec![]));
    assert_eq!(random.draws, 0);

    let shuffled = show(&start, &items, play(true), t0(), &mut random).unwrap();
    assert_eq!(shuffled, shown(a, t0(), vec![b, c, d]));
    assert_eq!(random.draws, 3);

    assert_eq!(start, start_before);
    assert_eq!(items, items_before);
}

#[test]
fn sleep_advances_one_item_and_restarts_timer() {
    use yaw_core::slideshow::{Play, next_change, show};
    generator!();
    let play = |shuffle: bool| Play {
        interval: interval(5),
        shuffle,
    };
    let items = colors(4);
    let [a, b, c, d] = [items[0], items[1], items[2], items[3]];
    let wake = plus_mins(t0(), 10 * 60);
    let mut random = constant!(u64::MAX);

    // In order: one step, whatever the length of the sleep.
    let start = shown(a, t0(), vec![]);
    let woken = show(&start, &items, play(false), wake, &mut random).unwrap();
    assert_eq!(woken, shown(b, wake, vec![]));
    assert_eq!(next_change(&woken, interval(5)), Some(plus_mins(wake, 5)));
    let again = show(&woken, &items, play(false), wake, &mut random).unwrap();
    assert_eq!(again, woken, "a second show at the same instant takes no step");
    assert_eq!(random.draws, 0);

    // Shuffled: one item from the saved bag.
    let start = shown(a, t0(), vec![c, b, d]);
    let woken = show(&start, &items, play(true), wake, &mut random).unwrap();
    assert_eq!(woken, shown(c, wake, vec![b, d]));
    assert_eq!(next_change(&woken, interval(5)), Some(plus_mins(wake, 5)));
    let again = show(&woken, &items, play(true), wake, &mut random).unwrap();
    assert_eq!(again, woken, "a second show at the same instant takes no step");
    assert_eq!(random.draws, 0);
}

#[test]
fn timing_boundaries_and_timestamp_limits() {
    use yaw_core::slideshow::{Play, is_due, next_change, show};
    generator!();
    let items = colors(4);
    let [a, b] = [items[0], items[1]];
    let mut random = constant!(u64::MAX);

    let nothing = empty::<Color>();
    assert_eq!(next_change(&nothing, interval(5)), None);
    assert!(is_due(&nothing, interval(5), t0()));

    for minutes in [1, 1440] {
        let position = shown(a, t0(), vec![]);
        let deadline = plus_mins(t0(), i64::from(minutes));
        assert_eq!(next_change(&position, interval(minutes)), Some(deadline));
        assert!(!is_due(&position, interval(minutes), t0()));
        assert!(!is_due(&position, interval(minutes), plus_nanos(deadline, -1)));
        assert!(is_due(&position, interval(minutes), deadline));
    }

    // The clock was set back before the item was shown: due, one step anchored to now.
    let position = shown(a, t0(), vec![]);
    let earlier = plus_secs(t0(), -1);
    assert!(is_due(&position, interval(5), earlier));
    let play = Play {
        interval: interval(5),
        shuffle: false,
    };
    let moved = show(&position, &items, play, earlier, &mut random).unwrap();
    assert_eq!(moved, shown(b, earlier, vec![]));

    // The deadline is beyond the supported range: never due again, nothing changes.
    let late = plus_secs(Timestamp::MAX, -30);
    let position = shown(a, late, vec![]);
    let play = Play {
        interval: interval(1),
        shuffle: false,
    };
    assert_eq!(next_change(&position, interval(1)), None);
    assert!(!is_due(&position, interval(1), late));
    assert!(!is_due(&position, interval(1), Timestamp::MAX));
    let kept = show(&position, &items, play, late, &mut random).unwrap();
    assert_eq!(kept, position);
    let kept = show(&position, &items, play, Timestamp::MAX, &mut random).unwrap();
    assert_eq!(kept, position);

    // The earliest instant works like any other.
    let position = shown(a, Timestamp::MIN, vec![]);
    let deadline = plus_mins(Timestamp::MIN, 1);
    assert_eq!(next_change(&position, interval(1)), Some(deadline));
    assert!(!is_due(&position, interval(1), plus_nanos(deadline, -1)));
    assert!(is_due(&position, interval(1), deadline));

    assert_eq!(random.draws, 0);
}

// ---------------------------------------------------------------------------------------------
// Shuffle rounds
// ---------------------------------------------------------------------------------------------

#[test]
fn constant_generators_pin_rounds_and_draw_counts() {
    use yaw_core::slideshow::{Play, step};
    generator!();
    let play = Play {
        interval: interval(5),
        shuffle: true,
    };
    let items = colors(4);
    let [a, b, c, d] = [items[0], items[1], items[2], items[3]];
    let now = plus_mins(t0(), 1);

    let mut random = constant!(0);
    let result = step(&empty(), &items, play, now, &mut random).unwrap();
    assert_eq!(result, shown(b, now, vec![c, d, a]));
    assert_eq!(random.draws, 3);

    let mut random = constant!(u64::MAX);
    let result = step(&empty(), &items, play, now, &mut random).unwrap();
    assert_eq!(result, shown(a, now, vec![b, c, d]));
    assert_eq!(random.draws, 3);

    let mut random = constant!(u64::MAX);
    let result = step(&shown(a, t0(), vec![]), &items, play, now, &mut random).unwrap();
    assert_eq!(result, shown(d, now, vec![b, c, a]));
    assert_eq!(random.draws, 4);
}

#[test]
fn two_items_alternate_across_rounds() {
    use yaw_core::slideshow::{Play, step};
    generator!();
    let play = Play {
        interval: interval(5),
        shuffle: true,
    };
    let items = colors(2);
    for value in [0, u64::MAX] {
        let mut random = constant!(value);
        let mut position = empty::<Color>();
        let mut seen = Vec::new();
        for minute in 0..10 {
            position = step(&position, &items, play, plus_mins(t0(), minute), &mut random).unwrap();
            seen.push(position.current.as_ref().unwrap().item);
        }
        for pair in seen.chunks(2) {
            assert!(
                pair.contains(&items[0]) && pair.contains(&items[1]),
                "constant {value}: {seen:?}"
            );
        }
        for adjacent in seen.windows(2) {
            assert_ne!(adjacent[0], adjacent[1], "constant {value}: {seen:?}");
        }
    }
}

#[test]
fn empty_singleton_and_duplicate_lists() {
    use yaw_core::slideshow::{NoItems, Play, show, step};
    generator!();
    let [a, b, c] = {
        let items = colors(3);
        [items[0], items[1], items[2]]
    };
    let now = plus_mins(t0(), 1);
    for shuffle in [false, true] {
        let play = Play {
            interval: interval(5),
            shuffle,
        };
        let mut random = seeded!(7);

        // Nothing to show: an error, whatever the position, and nothing changes.
        let none: Vec<Color> = Vec::new();
        for position in [empty(), shown(a, t0(), vec![b])] {
            let before = position.clone();
            assert_eq!(show(&position, &none, play, now, &mut random), Err(NoItems));
            assert_eq!(step(&position, &none, play, now, &mut random), Err(NoItems));
            assert_eq!(position, before);
        }
        assert_eq!(random.draws, 0);

        // One item repeats itself at the new instant, with an empty bag and no draw.
        let single = vec![a];
        let junk = shown(a, t0(), vec![b, c, a]);
        assert_eq!(
            step(&junk, &single, play, now, &mut random),
            Ok(shown(a, now, vec![]))
        );
        let due = plus_mins(t0(), 5);
        assert_eq!(
            show(&junk, &single, play, due, &mut random),
            Ok(shown(a, due, vec![]))
        );
        assert_eq!(random.draws, 0);
    }

    // A value listed twice counts once.
    let listed = vec![a, b, a, c, b];
    let in_order = Play {
        interval: interval(5),
        shuffle: false,
    };
    let mut random = seeded!(7);
    let mut position = empty::<Color>();
    let mut seen = Vec::new();
    for minute in 0..4 {
        position = step(&position, &listed, in_order, plus_mins(t0(), minute), &mut random).unwrap();
        seen.push(position.current.as_ref().unwrap().item);
    }
    assert_eq!(seen, vec![a, b, c, a]);
    assert_eq!(random.draws, 0);

    let shuffled = Play {
        interval: interval(5),
        shuffle: true,
    };
    let round = step(&empty(), &listed, shuffled, t0(), &mut random).unwrap();
    let mut values = vec![round.current.as_ref().unwrap().item];
    values.extend(round.bag.iter().copied());
    assert_eq!(values.len(), 3, "{values:?}");
    for value in [a, b, c] {
        assert!(values.contains(&value), "{values:?}");
    }
}

#[test]
fn stored_bag_is_cleaned_and_new_items_wait() {
    use yaw_core::slideshow::{Play, show, step};
    generator!();
    let play = Play {
        interval: interval(5),
        shuffle: true,
    };
    let items = colors(4);
    let [a, b, c, d] = [items[0], items[1], items[2], items[3]];
    let unlisted = Color::rgb(0, 9, 0);
    let start = shown(a, t0(), vec![unlisted, b, b, a, c, unlisted]);
    let mut random = constant!(u64::MAX);

    // Before its interval, show keeps the stored bag as it is.
    let kept = show(&start, &items, play, plus_mins(t0(), 1), &mut random).unwrap();
    assert_eq!(kept, start);

    let first = step(&start, &items, play, plus_mins(t0(), 5), &mut random).unwrap();
    assert_eq!(first, shown(b, plus_mins(t0(), 5), vec![c]));
    let second = step(&first, &items, play, plus_mins(t0(), 10), &mut random).unwrap();
    assert_eq!(second, shown(c, plus_mins(t0(), 10), vec![]));
    assert_eq!(random.draws, 0);

    // The new item d joins the next round.
    let third = step(&second, &items, play, plus_mins(t0(), 15), &mut random).unwrap();
    assert_eq!(third, shown(a, plus_mins(t0(), 15), vec![b, c, d]));
    assert_eq!(random.draws, 3);
    let mut position = third;
    let mut seen = Vec::new();
    for minute in [20, 25, 30] {
        position = step(&position, &items, play, plus_mins(t0(), minute), &mut random).unwrap();
        seen.push(position.current.as_ref().unwrap().item);
    }
    assert_eq!(seen, vec![b, c, d]);
    assert!(position.bag.is_empty());
    assert_eq!(random.draws, 3);
}

// ---------------------------------------------------------------------------------------------
// Removed items
// ---------------------------------------------------------------------------------------------

#[test]
fn removed_current_picture_resumes_by_order_and_wraps() {
    use yaw_core::slideshow::{Play, pictures, show, step};
    generator!();
    let play = Play {
        interval: interval(5),
        shuffle: false,
    };
    let items = pictures(
        paths(&["/pictures/sub/a.jpg", "/pictures/img10.jpg", "/pictures/img2.jpg"]),
        false,
    )
    .items;
    assert_eq!(
        items,
        paths(&["/pictures/img2.jpg", "/pictures/img10.jpg", "/pictures/sub/a.jpg"])
    );
    let mut random = constant!(u64::MAX);
    let now = plus_mins(t0(), 1);
    let cases = [
        ("/pictures/img3.jpg", "/pictures/img10.jpg"),
        ("/pictures/zzz.jpg", "/pictures/img2.jpg"),
        ("/pictures/img1.jpg", "/pictures/img2.jpg"),
    ];
    for (gone, next) in cases {
        let position = shown(path(gone), t0(), vec![]);
        let expected = shown(path(next), now, vec![]);
        assert_eq!(
            step(&position, &items, play, now, &mut random).unwrap(),
            expected,
            "step after {gone}"
        );
        assert_eq!(
            show(&position, &items, play, now, &mut random).unwrap(),
            expected,
            "show after {gone}"
        );
    }
    assert_eq!(random.draws, 0);
}

#[test]
fn removed_current_color_restarts_at_first() {
    use yaw_core::slideshow::{Play, show};
    generator!();
    let play = Play {
        interval: interval(5),
        shuffle: false,
    };
    let items = vec![Color::rgb(30, 0, 0), Color::rgb(10, 0, 0), Color::rgb(20, 0, 0)];
    let position = shown(Color::rgb(15, 0, 0), t0(), vec![]);
    let mut random = constant!(u64::MAX);
    let now = plus_mins(t0(), 1);
    let result = show(&position, &items, play, now, &mut random).unwrap();
    assert_eq!(result, shown(Color::rgb(30, 0, 0), now, vec![]));
    assert_eq!(random.draws, 0);
}

// ---------------------------------------------------------------------------------------------
// Turning shuffle off and on (rule P3)
// ---------------------------------------------------------------------------------------------

#[test]
fn shuffle_off_on_without_step_keeps_round() {
    use yaw_core::slideshow::{Play, show};
    generator!();
    let play = |shuffle: bool| Play {
        interval: interval(60),
        shuffle,
    };
    let items = colors(4);
    let [a, b, c, d] = [items[0], items[1], items[2], items[3]];
    let start = shown(a, t0(), vec![b, c, d]);
    let mut random = constant!(u64::MAX);

    let off = show(&start, &items, play(false), plus_mins(t0(), 1), &mut random).unwrap();
    assert_eq!(off, start);
    let on = show(&off, &items, play(true), plus_mins(t0(), 2), &mut random).unwrap();
    assert_eq!(on, start);
    let due = plus_mins(t0(), 60);
    let next = show(&on, &items, play(true), due, &mut random).unwrap();
    assert_eq!(next, shown(b, due, vec![c, d]));
    assert_eq!(random.draws, 0);
}

#[test]
fn in_order_step_ends_round_before_shuffle_restarts() {
    use yaw_core::slideshow::{Play, show, step};
    generator!();
    let play = |shuffle: bool| Play {
        interval: interval(60),
        shuffle,
    };
    let items = colors(4);
    let [a, b, c, d] = [items[0], items[1], items[2], items[3]];
    let start = shown(a, t0(), vec![b, c, d]);
    let mut random = constant!(u64::MAX);

    let off = show(&start, &items, play(false), plus_mins(t0(), 60), &mut random).unwrap();
    assert_eq!(off, shown(b, plus_mins(t0(), 60), vec![]));
    assert_eq!(random.draws, 0);
    let on = show(&off, &items, play(true), plus_mins(t0(), 61), &mut random).unwrap();
    assert_eq!(on, off);
    assert_eq!(random.draws, 0);
    let due = plus_mins(t0(), 120);
    let next = show(&on, &items, play(true), due, &mut random).unwrap();
    assert_eq!(next, shown(a, due, vec![b, c, d]));
    assert_eq!(random.draws, 3);

    // An in-order step ignores and clears a bag in any order.
    let mut random = constant!(u64::MAX);
    let start = shown(a, t0(), vec![d, c, b]);
    let now = plus_mins(t0(), 1);
    let result = step(&start, &items, play(false), now, &mut random).unwrap();
    assert_eq!(result, shown(b, now, vec![]));
    assert_eq!(random.draws, 0);
}

// ---------------------------------------------------------------------------------------------
// Persisted positions
// ---------------------------------------------------------------------------------------------

#[test]
fn picture_and_color_positions_survive_state_round_trip() {
    use yaw_core::slideshow::{Play, show, step};
    use yaw_core::state::State;
    generator!();
    let play = Play {
        interval: interval(5),
        shuffle: true,
    };
    let pictures: Vec<PathBuf> = (1..=8).map(|i| path(&format!("/pictures/p{i}.jpg"))).collect();
    let colors = colors(8);
    let start = plus_nanos(t0(), 123_456_789);
    let at = |minute: i64| plus_mins(start, minute);

    let mut picture_random = seeded!(11);
    let mut color_random = seeded!(22);
    let mut picture = empty::<PathBuf>();
    let mut color = empty::<Color>();
    for minute in 0..3 {
        picture = step(&picture, &pictures, play, at(minute), &mut picture_random).unwrap();
        color = step(&color, &colors, play, at(minute), &mut color_random).unwrap();
    }

    let mut state = State::default();
    state.slideshows.shared.light.picture = picture.clone();
    state.slideshows.shared.dark.color = color.clone();
    let json = state.to_json().unwrap();
    let loaded = State::load(Some(json.as_bytes()));
    assert_eq!(loaded.notice, None);
    assert_eq!(loaded.state, state);
    let restored_picture = loaded.state.slideshows.shared.light.picture.clone();
    let restored_color = loaded.state.slideshows.shared.dark.color.clone();
    assert_eq!(restored_picture.current, picture.current);
    assert_eq!(restored_picture.bag, picture.bag);
    assert_eq!(restored_color.current, color.current);
    assert_eq!(restored_color.bag, color.bag);

    // Within the interval the restored positions stay as they are.
    let draws = (picture_random.draws, color_random.draws);
    let mut probe = picture_random.clone();
    assert_eq!(
        show(&restored_picture, &pictures, play, at(3), &mut probe).unwrap(),
        restored_picture
    );
    let mut probe_color = color_random.clone();
    assert_eq!(
        show(&restored_color, &colors, play, at(3), &mut probe_color).unwrap(),
        restored_color
    );
    assert_eq!((probe.draws, probe_color.draws), draws);

    // With matching generators the original and the restored positions go on identically.
    let mut restored_picture_random = picture_random.clone();
    let mut restored_color_random = color_random.clone();
    let mut restored_picture = restored_picture;
    let mut restored_color = restored_color;
    for minute in 3..23 {
        picture = step(&picture, &pictures, play, at(minute), &mut picture_random).unwrap();
        restored_picture = step(
            &restored_picture,
            &pictures,
            play,
            at(minute),
            &mut restored_picture_random,
        )
        .unwrap();
        assert_eq!(restored_picture, picture, "picture step at minute {minute}");
        color = step(&color, &colors, play, at(minute), &mut color_random).unwrap();
        restored_color = step(
            &restored_color,
            &colors,
            play,
            at(minute),
            &mut restored_color_random,
        )
        .unwrap();
        assert_eq!(restored_color, color, "color step at minute {minute}");
    }
}

// ---------------------------------------------------------------------------------------------
// Picture types and order
// ---------------------------------------------------------------------------------------------

/// A synthetic path whose extension is not valid UTF-8; no file is created.
#[cfg(windows)]
fn non_utf8_extension() -> PathBuf {
    use std::os::windows::ffi::OsStringExt;
    let name: Vec<u16> = "/pictures/bad."
        .encode_utf16()
        .chain(std::iter::once(0xD800))
        .collect();
    PathBuf::from(std::ffi::OsString::from_wide(&name))
}

/// A synthetic path whose extension is not valid UTF-8; no file is created.
#[cfg(unix)]
fn non_utf8_extension() -> PathBuf {
    use std::os::unix::ffi::OsStringExt;
    let mut name = b"/pictures/bad.".to_vec();
    name.push(0xFF);
    PathBuf::from(std::ffi::OsString::from_vec(name))
}

#[test]
fn supported_extensions_and_hdr_count() {
    use yaw_core::slideshow::{HDR_EXTENSION, PICTURE_EXTENSIONS, pictures};
    assert_eq!(
        PICTURE_EXTENSIONS,
        ["jpg", "jpeg", "jfif", "png", "bmp", "gif", "tif", "tiff", "webp"]
    );
    assert_eq!(HDR_EXTENSION, "jxr");

    let mut supported = Vec::new();
    for extension in PICTURE_EXTENSIONS {
        supported.push(path(&format!("/pictures/lower-{extension}.{extension}")));
        let upper = extension.to_ascii_uppercase();
        supported.push(path(&format!("/pictures/UPPER-{upper}.{upper}")));
    }
    let hdr = paths(&["/pictures/hdr.jxr", "/pictures/HDR2.JXR"]);
    let bad = non_utf8_extension();
    assert_eq!(bad.extension().map(|e| e.to_str()), Some(None));
    let mut files = supported.clone();
    files.extend(hdr.iter().cloned());
    files.extend(paths(&[
        "/pictures/vector.svg",
        "/pictures/notes.txt",
        "/pictures/phone.heic",
        "/pictures/noextension",
        "/pictures/.jpg",
        "/pictures/lower-jpg.jpg",
        "/pictures/hdr.jxr",
    ]));
    files.push(bad.clone());

    let sorted = |mut list: Vec<PathBuf>| {
        list.sort();
        list
    };

    let without = pictures(files.clone(), false);
    assert_eq!(without.items.len(), supported.len(), "{:?}", without.items);
    assert_eq!(sorted(without.items.clone()), sorted(supported.clone()));
    assert_eq!(without.hdr_skipped, 2);

    let with = pictures(files, true);
    let mut expected = supported.clone();
    expected.extend(hdr.iter().cloned());
    assert_eq!(with.items.len(), expected.len(), "{:?}", with.items);
    assert_eq!(sorted(with.items.clone()), sorted(expected));
    assert_eq!(with.hdr_skipped, 0);

    for jxr_supported in [false, true] {
        let alone = pictures(vec![bad.clone()], jxr_supported);
        assert!(alone.items.is_empty());
        assert_eq!(alone.hdr_skipped, 0);
    }
}

#[test]
fn pictures_follow_component_natural_order() {
    use yaw_core::slideshow::pictures;
    let expected = paths(&[
        "/pictures/9/z.jpg",
        "/pictures/10/z.jpg",
        "/pictures/2020/x.jpg",
        "/pictures/2020 trip/y.jpg",
        "/pictures/a 1.jpg",
        "/pictures/a.jpg",
        "/pictures/a1.jpg",
        "/pictures/B.jpg",
        "/pictures/file.jpg",
        "/pictures/file1.jpg",
        "/pictures/IMG_002.jpg",
        "/pictures/img_2.jpg",
        "/pictures/IMG_10.jpg",
    ]);
    let reversed: Vec<PathBuf> = expected.iter().rev().cloned().collect();
    let mut interleaved: Vec<PathBuf> = expected.iter().skip(1).step_by(2).cloned().collect();
    interleaved.extend(expected.iter().step_by(2).rev().cloned());
    assert_ne!(interleaved, expected);
    assert_ne!(interleaved, reversed);
    for input in [reversed, interleaved] {
        let result = pictures(input, false);
        assert_eq!(result.items, expected);
        assert_eq!(result.hdr_skipped, 0);
    }

    // Digit runs longer than any integer type, and a tie of equal values with leading zeros.
    let nines = "9".repeat(23);
    let longer = format!("/pictures/x1{}.jpg", "0".repeat(23));
    let zeros = format!("/pictures/x00{nines}.jpg");
    let plain = format!("/pictures/x{nines}.jpg");
    let result = pictures(paths(&[&longer, &plain, &zeros]), false);
    assert_eq!(result.items, paths(&[&zeros, &plain, &longer]));
    assert_eq!(result.hdr_skipped, 0);
}

// ---------------------------------------------------------------------------------------------
// Settings and custom items
// ---------------------------------------------------------------------------------------------

#[test]
fn play_from_settings_preserves_interval_and_shuffle() {
    use yaw_core::appearance::Fit;
    use yaw_core::config::Config;
    use yaw_core::slideshow::Play;
    let config = Config::default();
    let pictures = config.light.background.picture_slideshow.clone();
    let colors = config.dark.background.color_slideshow.clone();

    for (minutes, shuffle) in [(1, true), (1440, false), (1, false), (1440, true)] {
        let expected = Play {
            interval: interval(minutes),
            shuffle,
        };

        let mut settings = pictures.clone();
        settings.interval_minutes = interval(minutes);
        settings.shuffle = shuffle;
        assert_eq!(Play::from(&settings), expected);
        settings.folder = Some(path("/pictures"));
        settings.include_subfolders = !settings.include_subfolders;
        settings.fit = Fit::Tile;
        settings.fill = Color::rgb(1, 2, 3);
        assert_eq!(Play::from(&settings), expected, "other picture settings");

        let mut settings = colors.clone();
        settings.interval_minutes = interval(minutes);
        settings.shuffle = shuffle;
        assert_eq!(Play::from(&settings), expected);
        settings.colors = vec![Color::rgb(1, 2, 3), Color::rgb(4, 5, 6)];
        assert_eq!(Play::from(&settings), expected, "other color settings");
    }
}

#[test]
fn custom_resume_out_of_range_falls_back_to_first() {
    use yaw_core::slideshow::{Item, Play, step};
    generator!();

    #[derive(Debug, Clone, PartialEq, Eq, Hash)]
    struct Odd(u8);

    impl Item for Odd {
        fn resume(_items: &[Self], _gone: &Self) -> usize {
            usize::MAX
        }
    }

    let play = Play {
        interval: interval(5),
        shuffle: false,
    };
    let items = vec![Odd(1), Odd(2)];
    let position = shown(Odd(9), t0(), vec![Odd(2)]);
    let mut random = constant!(u64::MAX);
    let now = plus_mins(t0(), 1);
    let result = step(&position, &items, play, now, &mut random).unwrap();
    assert_eq!(result, shown(Odd(1), now, vec![]));
    assert_eq!(random.draws, 0);
}
