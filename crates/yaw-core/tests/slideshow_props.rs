#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Properties of the slideshow rules (DESIGN.md §6.3): every shuffle round shows each item once and
//! never repeats the item on screen, whatever the random source; a saved round is finished first;
//! `show` takes one step or none; positions stay valid while the items change; and the picture play
//! order does not depend on the order of the scan.
//!
//! The API under test is imported inside each test and helper, so that this file stands alone. The
//! random generators are defined inside each test or helper by `generator!`. The picture-order
//! oracle is written here, independently of the production comparator. Failure persistence is off,
//! so nothing is written next to the sources; a failure message carries the minimal failing input.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};

use jiff::{SignedDuration, Timestamp};
use proptest::test_runner::TestCaseError;
use yaw_core::appearance::Color;
use yaw_core::config::Interval;
use yaw_core::state::{Shown, SlideshowState};

/// Defines `Bits` inside the calling test or helper: a source of 64 random bits that counts its
/// draws. It is SplitMix64 from its seed when `seeded`, otherwise it returns `state` every time.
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

/// 512 cases; no failure files.
fn runner() -> proptest::test_runner::TestRunner {
    use proptest::test_runner::{Config, TestRunner};
    TestRunner::new(Config {
        cases: 512,
        failure_persistence: None,
        ..Config::default()
    })
}

/// The fixed instant T: 2026-11-13 at 12:00 UTC.
fn t0() -> Timestamp {
    "2026-11-13T12:00:00Z".parse().unwrap()
}

fn plus_mins(at: Timestamp, minutes: i64) -> Timestamp {
    at.checked_add(SignedDuration::from_mins(minutes)).unwrap()
}

fn interval(minutes: u32) -> Interval {
    Interval::new(minutes).unwrap()
}

/// The color with index `i` of a synthetic palette.
fn color(i: u8) -> Color {
    Color::rgb(i, 0, 0)
}

/// `n` distinct colors.
fn colors(n: usize) -> Vec<Color> {
    (0..n).map(|i| color(u8::try_from(i).unwrap())).collect()
}

/// The values of `items`, each once, in their first place.
fn unique(items: &[Color]) -> Vec<Color> {
    let mut seen = Vec::new();
    for item in items {
        if !seen.contains(item) {
            seen.push(*item);
        }
    }
    seen
}

fn is_permutation(block: &[Color], items: &[Color]) -> bool {
    block.len() == items.len() && items.iter().all(|item| block.contains(item))
}

/// A position's bag holds listed values only, each once, and not the item on screen; its item was
/// shown at `now`.
fn check_position(
    position: &SlideshowState<Color>,
    items: &[Color],
    now: Timestamp,
) -> Result<(), TestCaseError> {
    use proptest::prop_assert;
    let current = position
        .current
        .as_ref()
        .ok_or_else(|| TestCaseError::fail("nothing shown"))?;
    prop_assert!(current.at == now, "shown at {} instead of {now}", current.at);
    prop_assert!(items.contains(&current.item), "{:?} not listed", current.item);
    prop_assert!(
        !position.bag.contains(&current.item),
        "bag holds the current item: {position:?}"
    );
    prop_assert!(
        position.bag.iter().all(|item| items.contains(item)),
        "bag holds unlisted items: {position:?}"
    );
    prop_assert!(
        unique(&position.bag).len() == position.bag.len(),
        "bag holds a value twice: {position:?}"
    );
    Ok(())
}

/// `shown` holds complete rounds of `items` (one per `items.len()` entries) and, with two or more
/// items, never the same item twice in a row, `previous` included.
fn check_rounds(shown: &[Color], items: &[Color], previous: Option<Color>) -> Result<(), TestCaseError> {
    use proptest::prop_assert;
    for block in shown.chunks(items.len()) {
        prop_assert!(is_permutation(block, items), "round {block:?} of {items:?}");
    }
    if items.len() >= 2 {
        let mut last = previous;
        for item in shown {
            prop_assert!(last != Some(*item), "{item:?} twice in a row in {shown:?}");
            last = Some(*item);
        }
    }
    Ok(())
}

/// Plays `rounds` shuffled rounds of `n` colors from an empty position and checks the rounds and
/// every position.
fn play_rounds(n: usize, rounds: usize, seeded: bool, bits: u64) -> Result<(), TestCaseError> {
    use yaw_core::slideshow::{Play, step};
    generator!();
    let play = Play {
        interval: interval(5),
        shuffle: true,
    };
    let items = colors(n);
    let mut random = Bits {
        seeded,
        state: bits,
        draws: 0,
    };
    let mut position = SlideshowState::default();
    let mut shown = Vec::new();
    for k in 0..n * rounds {
        let now = plus_mins(t0(), i64::try_from(k).unwrap());
        position = step(&position, &items, play, now, &mut random)
            .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        check_position(&position, &items, now)?;
        shown.push(position.current.as_ref().unwrap().item);
    }
    check_rounds(&shown, &items, None)
}

// ---------------------------------------------------------------------------------------------
// Shuffle rounds
// ---------------------------------------------------------------------------------------------

#[test]
fn seeded_shuffle_is_a_permutation_without_adjacent_repeats() {
    use proptest::prelude::*;
    let strategy = (1..=12usize, 1..=4usize, any::<u64>());
    runner()
        .run(&strategy, |(n, rounds, seed)| play_rounds(n, rounds, true, seed))
        .unwrap();
}

#[test]
fn constant_bits_keep_round_and_repeat_invariants() {
    use proptest::prelude::*;
    let strategy = (
        1..=12usize,
        1..=4usize,
        prop_oneof![Just(0u64), Just(u64::MAX), any::<u64>()],
    );
    runner()
        .run(&strategy, |(n, rounds, value)| {
            play_rounds(n, rounds, false, value)
        })
        .unwrap();
}

#[test]
fn saved_bag_is_exhausted_before_a_new_round() {
    use proptest::prelude::*;
    use yaw_core::slideshow::{Play, step};
    generator!();
    let strategy = (
        1..=12usize,
        any::<proptest::sample::Index>(),
        proptest::collection::vec((any::<bool>(), any::<u32>()), 12),
        1..=3usize,
        any::<u64>(),
    );
    runner()
        .run(&strategy, |(n, current, picks, rounds, seed)| {
            let play = Play {
                interval: interval(5),
                shuffle: true,
            };
            let items = colors(n);
            let current = current.index(n);
            let mut chosen: Vec<(u32, usize)> = (0..n)
                .filter(|&i| i != current && picks[i].0)
                .map(|i| (picks[i].1, i))
                .collect();
            chosen.sort_unstable();
            let bag: Vec<Color> = chosen.iter().map(|&(_, i)| items[i]).collect();
            let mut position = SlideshowState {
                current: Some(Shown {
                    item: items[current],
                    at: t0(),
                }),
                bag: bag.clone(),
            };
            let mut random = Bits {
                seeded: true,
                state: seed,
                draws: 0,
            };
            let mut minute = 0;
            let mut next = || {
                minute += 5;
                plus_mins(t0(), minute)
            };

            for (k, expected) in bag.iter().enumerate() {
                let now = next();
                position = step(&position, &items, play, now, &mut random)
                    .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
                check_position(&position, &items, now)?;
                prop_assert_eq!(position.current.as_ref().unwrap().item, *expected);
                prop_assert_eq!(&position.bag[..], &bag[k + 1..]);
            }
            prop_assert_eq!(random.draws, 0);

            let previous = position.current.as_ref().unwrap().item;
            let mut shown = Vec::new();
            for _ in 0..n * rounds {
                let now = next();
                position = step(&position, &items, play, now, &mut random)
                    .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
                check_position(&position, &items, now)?;
                shown.push(position.current.as_ref().unwrap().item);
            }
            check_rounds(&shown, &items, Some(previous))
        })
        .unwrap();
}

// ---------------------------------------------------------------------------------------------
// Show and changing items
// ---------------------------------------------------------------------------------------------

/// An offset of whole seconds and nanoseconds.
fn offset(seconds: i64, nanos: i32) -> SignedDuration {
    SignedDuration::new(seconds, nanos)
}

#[test]
fn show_is_one_step_or_unchanged_for_arbitrary_state() {
    use proptest::prelude::*;
    use yaw_core::slideshow::{Play, show, step};
    generator!();
    let palette = |indices: &[u8]| indices.iter().map(|&i| color(i)).collect::<Vec<_>>();
    let seconds = -2_000_000_000i64..=2_000_000_000;
    let nanos = prop_oneof![Just(0i32), Just(1), Just(999_999_999), 0..1_000_000_000i32];
    // The gap from the shown instant to now in nanoseconds: arbitrary, or within one nanosecond of
    // 0 or of the interval (the flag adds the interval).
    let gap = prop_oneof![
        (seconds.clone(), 0..1_000_000_000i64).prop_map(|(s, n)| (false, s * 1_000_000_000 + n)),
        (any::<bool>(), -1i64..=1),
    ];
    let strategy = (
        proptest::collection::vec(0..8u8, 0..=10),
        proptest::option::of(0..10u8),
        proptest::collection::vec(0..10u8, 0..=12),
        any::<bool>(),
        1..=1440u32,
        any::<u64>(),
        (seconds, nanos),
        gap,
    );
    runner()
        .run(
            &strategy,
            |(list, current, bag, shuffle, minutes, seed, (at_s, at_n), (at_interval, gap_ns))| {
                let items = palette(&list);
                let at = t0().checked_add(offset(at_s, at_n)).unwrap();
                let interval_length = SignedDuration::from_mins(i64::from(minutes));
                let mut gap = SignedDuration::from_nanos(gap_ns);
                if at_interval {
                    gap = gap.checked_add(interval_length).unwrap();
                }
                let now = at.checked_add(gap).unwrap();
                let position = SlideshowState {
                    current: current.map(|i| Shown { item: color(i), at }),
                    bag: palette(&bag),
                };
                let play = Play {
                    interval: interval(minutes),
                    shuffle,
                };
                let (position_before, items_before) = (position.clone(), items.clone());

                // Due, computed here: nothing shown, the clock set back, or the interval is over.
                let due = match &position.current {
                    None => true,
                    Some(shown) => now < shown.at || now >= shown.at.checked_add(interval_length).unwrap(),
                };
                let listed = position
                    .current
                    .as_ref()
                    .is_some_and(|shown| items.contains(&shown.item));

                let mut random = Bits {
                    seeded: true,
                    state: seed,
                    draws: 0,
                };
                let untouched = random.clone();
                let result = show(&position, &items, play, now, &mut random);
                if listed && !due {
                    prop_assert_eq!(&result, &Ok(position.clone()));
                    prop_assert_eq!(&random, &untouched);
                } else {
                    let mut expected_random = untouched.clone();
                    let expected = step(&position, &items, play, now, &mut expected_random);
                    prop_assert_eq!(&result, &expected);
                    prop_assert_eq!(&random, &expected_random);
                }
                if let Ok(result) = &result {
                    let after = random.clone();
                    let again = show(result, &items, play, now, &mut random);
                    prop_assert_eq!(&again, &Ok(result.clone()));
                    prop_assert_eq!(&random, &after);
                }
                prop_assert_eq!(&position, &position_before);
                prop_assert_eq!(&items, &items_before);
                Ok(())
            },
        )
        .unwrap();
}

#[test]
fn changing_lists_keep_positions_valid_and_eventually_show_all() {
    use proptest::prelude::*;
    use yaw_core::slideshow::{NoItems, Play, step};
    generator!();
    let strategy = (
        proptest::collection::vec(proptest::collection::vec(0..10u8, 0..=12), 1..=20),
        any::<bool>(),
        any::<u64>(),
    );
    runner()
        .run(&strategy, |(lists, shuffle, seed)| {
            let play = Play {
                interval: interval(5),
                shuffle,
            };
            let mut random = Bits {
                seeded: true,
                state: seed,
                draws: 0,
            };
            let mut position: SlideshowState<Color> = SlideshowState::default();
            let mut minute = 0;
            let mut last = Vec::new();
            for list in &lists {
                minute += 5;
                let now = plus_mins(t0(), minute);
                let items: Vec<Color> = list.iter().map(|&i| color(i)).collect();
                let distinct = unique(&items);
                let before = position.clone();
                match step(&position, &items, play, now, &mut random) {
                    Err(NoItems) => {
                        prop_assert!(distinct.is_empty(), "NoItems for {items:?}");
                        prop_assert_eq!(&position, &before);
                    }
                    Ok(next) => {
                        prop_assert!(!distinct.is_empty(), "a step without items");
                        check_position(&next, &distinct, now)?;
                        if !shuffle {
                            prop_assert!(next.bag.is_empty(), "in order with a bag: {next:?}");
                        }
                        if let Some(previous) = &before.current
                            && distinct.len() >= 2
                            && distinct.contains(&previous.item)
                        {
                            prop_assert_ne!(next.current.as_ref().unwrap().item, previous.item);
                        }
                        position = next;
                    }
                }
                last = distinct;
            }

            let items: Vec<Color> = lists.last().unwrap().iter().map(|&i| color(i)).collect();
            if last.is_empty() {
                minute += 5;
                let now = plus_mins(t0(), minute);
                prop_assert_eq!(step(&position, &items, play, now, &mut random), Err(NoItems));
                return Ok(());
            }
            let mut shown = Vec::new();
            for _ in 0..2 * last.len() {
                minute += 5;
                let now = plus_mins(t0(), minute);
                position = step(&position, &items, play, now, &mut random)
                    .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
                shown.push(position.current.as_ref().unwrap().item);
            }
            for item in &last {
                prop_assert!(shown.contains(item), "{item:?} never shown in {shown:?}");
            }
            Ok(())
        })
        .unwrap();
}

// ---------------------------------------------------------------------------------------------
// Picture order oracle
// ---------------------------------------------------------------------------------------------

/// A piece of a lowercase path component: one character, or a whole run of ASCII digits kept as its
/// significant digits (leading zeros dropped).
#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Text(char),
    Number(String),
}

impl Ord for Token {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Token::Number(a), Token::Number(b)) => a.len().cmp(&b.len()).then_with(|| a.cmp(b)),
            (Token::Text(a), Token::Text(b)) => a.cmp(b),
            // A number sorts as one block between the characters below '0' and those above '9'.
            (Token::Number(_), Token::Text(c)) => {
                if *c < '0' {
                    Ordering::Greater
                } else {
                    Ordering::Less
                }
            }
            (Token::Text(_), Token::Number(_)) => other.cmp(self).reverse(),
        }
    }
}

impl PartialOrd for Token {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn tokens(component: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut digits = String::new();
    for c in component.chars() {
        if c.is_ascii_digit() {
            digits.push(c);
            continue;
        }
        if !digits.is_empty() {
            tokens.push(Token::Number(digits.trim_start_matches('0').to_string()));
            digits.clear();
        }
        tokens.push(Token::Text(c));
    }
    if !digits.is_empty() {
        tokens.push(Token::Number(digits.trim_start_matches('0').to_string()));
    }
    tokens
}

fn oracle_key(path: &Path) -> Vec<Vec<Token>> {
    path.components()
        .map(|component| tokens(&component.as_os_str().to_string_lossy().to_lowercase()))
        .collect()
}

/// The picture play order, written independently: tokens per lowercase component, then the exact
/// path.
fn oracle(a: &Path, b: &Path) -> Ordering {
    oracle_key(a).cmp(&oracle_key(b)).then_with(|| a.cmp(b))
}

/// The distinct paths of `files` in oracle order.
fn oracle_sorted(files: &[PathBuf]) -> Vec<PathBuf> {
    let mut sorted = files.to_vec();
    sorted.sort_by(|a, b| oracle(a, b));
    sorted.dedup();
    sorted
}

/// A synthetic `/`-separated `.jpg` path: one to three folders and a file name, each starting with a
/// letter or digit (so never `.` or `..`) and followed by up to four characters of mixed-case
/// letters, digits, spaces and punctuation.
fn path_strategy() -> proptest::strategy::BoxedStrategy<PathBuf> {
    use proptest::prelude::*;
    use proptest::sample::select;
    let first = select(vec!['a', 'A', 'b', 'B', 'z', '0', '1', '2', '9']);
    let rest = select(vec![
        'a', 'A', 'b', 'B', 'z', 'Z', '0', '1', '2', '9', ' ', '.', '-', '_', '(', '~', '!', '=',
    ]);
    let name = (first, proptest::collection::vec(rest, 0..=4)).prop_map(|(first, rest)| {
        let mut name = first.to_string();
        name.extend(rest);
        name
    });
    let extension = select(vec!["jpg", "JPG", "Jpg"]);
    (proptest::collection::vec(name.clone(), 1..=3), name, extension)
        .prop_map(|(folders, file, extension)| {
            PathBuf::from(format!("/{}/{file}.{extension}", folders.join("/")))
        })
        .boxed()
}

/// The path with the case of every ASCII letter flipped: equal to it when case is ignored.
fn flip_case(path: &Path) -> PathBuf {
    let text: String = path
        .to_string_lossy()
        .chars()
        .map(|c| {
            if c.is_ascii_lowercase() {
                c.to_ascii_uppercase()
            } else {
                c.to_ascii_lowercase()
            }
        })
        .collect();
    PathBuf::from(text)
}

/// The path with a `0` before every run of digits: the same numbers with a leading zero.
fn pad_numbers(path: &Path) -> PathBuf {
    let mut text = String::new();
    let mut previous_digit = false;
    for c in path.to_string_lossy().chars() {
        let digit = c.is_ascii_digit();
        if digit && !previous_digit {
            text.push('0');
        }
        previous_digit = digit;
        text.push(c);
    }
    PathBuf::from(text)
}

/// Up to 40 synthetic paths, at least `min` of them generated by `path_strategy`: the generated
/// paths, then up to 10 variants of them that the play order only tells apart by the exact path
/// (letters in the other case, numbers with a leading zero) or exact copies.
fn paths_strategy(min: usize) -> proptest::strategy::BoxedStrategy<Vec<PathBuf>> {
    use proptest::prelude::*;
    (
        proptest::collection::vec(path_strategy(), min..=30),
        proptest::collection::vec((any::<proptest::sample::Index>(), 0..3u8), 0..=10),
    )
        .prop_map(|(mut files, variants)| {
            if files.is_empty() {
                return files;
            }
            for (index, kind) in variants {
                let file = &files[index.index(files.len())];
                let variant = match kind {
                    0 => flip_case(file),
                    1 => pad_numbers(file),
                    _ => file.clone(),
                };
                files.push(variant);
            }
            files
        })
        .boxed()
}

// ---------------------------------------------------------------------------------------------
// Picture order
// ---------------------------------------------------------------------------------------------

#[test]
fn picture_order_is_independent_of_input_permutation() {
    use proptest::prelude::*;
    use yaw_core::slideshow::pictures;
    let strategy = (
        paths_strategy(0),
        proptest::collection::vec(any::<u32>(), 40),
        proptest::collection::vec(any::<proptest::sample::Index>(), 0..=5),
    );
    runner()
        .run(&strategy, |(files, ranks, extra)| {
            let expected = oracle_sorted(&files);
            let result = pictures(files.clone(), false);
            prop_assert_eq!(&result.items, &expected);
            prop_assert_eq!(result.hdr_skipped, 0);
            for pair in result.items.windows(2) {
                prop_assert!(
                    oracle(&pair[0], &pair[1]) == Ordering::Less,
                    "{pair:?} out of order"
                );
            }
            for file in &files {
                prop_assert!(
                    result.items.iter().filter(|item| *item == file).count() == 1,
                    "{file:?} not exactly once"
                );
            }

            let reversed: Vec<PathBuf> = files.iter().rev().cloned().collect();
            prop_assert_eq!(&pictures(reversed, false).items, &expected);

            let mut ranked: Vec<(u32, usize)> = (0..files.len()).map(|i| (ranks[i], i)).collect();
            ranked.sort_unstable();
            let mut permuted: Vec<PathBuf> = ranked.iter().map(|&(_, i)| files[i].clone()).collect();
            if !files.is_empty() {
                for index in &extra {
                    permuted.push(files[index.index(files.len())].clone());
                }
            }
            prop_assert_eq!(&pictures(permuted, false).items, &expected);
            Ok(())
        })
        .unwrap();
}

#[test]
fn removed_picture_resumes_at_oracle_successor() {
    use proptest::prelude::*;
    use yaw_core::slideshow::{NoItems, Play, show, step};
    generator!();
    let strategy = (paths_strategy(1), any::<proptest::sample::Index>());
    runner()
        .run(&strategy, |(files, gone)| {
            let play = Play {
                interval: interval(5),
                shuffle: false,
            };
            let sorted = oracle_sorted(&files);
            let gone = gone.index(sorted.len());
            let mut items = sorted.clone();
            let removed = items.remove(gone);
            let position = SlideshowState {
                current: Some(Shown {
                    item: removed.clone(),
                    at: t0(),
                }),
                bag: Vec::new(),
            };
            let now = plus_mins(t0(), 1);
            let mut random = Bits {
                seeded: false,
                state: u64::MAX,
                draws: 0,
            };
            if items.is_empty() {
                prop_assert_eq!(step(&position, &items, play, now, &mut random), Err(NoItems));
                prop_assert_eq!(show(&position, &items, play, now, &mut random), Err(NoItems));
            } else {
                let next = items.get(gone).unwrap_or(&items[0]).clone();
                let expected = Ok(SlideshowState {
                    current: Some(Shown { item: next, at: now }),
                    bag: Vec::new(),
                });
                prop_assert_eq!(&step(&position, &items, play, now, &mut random), &expected);
                prop_assert_eq!(&show(&position, &items, play, now, &mut random), &expected);
            }
            prop_assert_eq!(random.draws, 0);
            Ok(())
        })
        .unwrap();
}
