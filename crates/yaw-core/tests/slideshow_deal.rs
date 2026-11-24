#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Dealing a shared slideshow to several displays (DESIGN.md §6.3, §6.7): `deal` gives each display
//! a card from the dealer's position. Cards are distinct while unused values remain and avoid the
//! cards other displays keep; values repeat only once every value was dealt. In order the cards are
//! consecutive; shuffled they consume the dealer's round, and a new round is built exactly as `step`
//! builds it. One card with nothing kept is exactly `step`, draws included.
//!
//! The API under test is imported inside each test and helper, so that this file stands alone while
//! the API does not exist. Expected cards are written out or computed by independent models here.
//! All data is synthetic; failure persistence is off.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Debug;
use std::path::PathBuf;

use jiff::{SignedDuration, Timestamp};
use proptest::prelude::*;
use yaw_core::appearance::Color;
use yaw_core::config::Interval;
use yaw_core::slideshow::{Item, NoItems, Play, Random};
use yaw_core::state::{Shown, SlideshowState};

// ---------------------------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------------------------

/// Cycles through its script (zero when empty) and counts its draws.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Script {
    values: Vec<u64>,
    next: usize,
    draws: usize,
}

impl Script {
    fn zero() -> Self {
        Self::default()
    }

    fn of(values: &[u64]) -> Self {
        Self {
            values: values.to_vec(),
            ..Self::default()
        }
    }
}

impl Random for Script {
    fn next_u64(&mut self) -> u64 {
        let value = if self.values.is_empty() {
            0
        } else {
            self.values[self.next % self.values.len()]
        };
        self.next += 1;
        self.draws += 1;
        value
    }
}

/// 128 cases; no failure files.
fn runner() -> proptest::test_runner::TestRunner {
    use proptest::test_runner::{Config, TestRunner};
    TestRunner::new(Config {
        cases: 128,
        failure_persistence: None,
        ..Config::default()
    })
}

/// The deal instant: 2026-11-14 at 12:00 UTC.
fn now() -> Timestamp {
    "2026-11-14T12:00:00Z".parse().unwrap()
}

/// The dealer's earlier instant, 11:55.
fn before() -> Timestamp {
    now().checked_sub(SignedDuration::from_mins(5)).unwrap()
}

fn play(shuffle: bool) -> Play {
    Play {
        interval: Interval::new(5).unwrap(),
        shuffle,
    }
}

/// A picture of the synthetic Day folder.
fn p(name: &str) -> PathBuf {
    PathBuf::from(format!("C:/Users/you/Pictures/Day/{name}"))
}

fn ps(names: &[&str]) -> Vec<PathBuf> {
    names.iter().map(|name| p(name)).collect()
}

/// Picture number `i`, in natural play order.
fn pic(i: u8) -> PathBuf {
    p(&format!("{i:02}.jpg"))
}

fn color(i: u8) -> Color {
    Color::rgb(i, 0x40, 0x80)
}

/// A dealer position with `current` shown since 11:55 and `bag`.
fn dealer<T: Clone>(current: Option<T>, bag: &[T]) -> SlideshowState<T> {
    SlideshowState {
        current: current.map(|item| Shown { item, at: before() }),
        bag: bag.to_vec(),
    }
}

/// The expected dealer: `current` at the deal instant and `bag`.
fn dealt_position<T: Clone>(current: T, bag: &[T]) -> SlideshowState<T> {
    SlideshowState {
        current: Some(Shown {
            item: current,
            at: now(),
        }),
        bag: bag.to_vec(),
    }
}

/// The items without repeats, first occurrence kept.
fn distinct<T: Clone + PartialEq>(items: &[T]) -> Vec<T> {
    let mut out: Vec<T> = Vec::new();
    for item in items {
        if !out.contains(item) {
            out.push(item.clone());
        }
    }
    out
}

/// `step`'s cleaning of a saved round: listed, not the current item, first occurrence.
fn cleaned<T: Clone + PartialEq>(bag: &[T], items: &[T], current: Option<&T>) -> Vec<T> {
    let mut out: Vec<T> = Vec::new();
    for item in bag {
        if items.contains(item) && Some(item) != current && !out.contains(item) {
            out.push(item.clone());
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Examples
// ---------------------------------------------------------------------------------------------

#[test]
fn rollover_keeps_distinct_cards() {
    use yaw_core::slideshow::{Dealt, deal};

    let items = ps(&["a.jpg", "b.jpg", "c.jpg"]);
    let position = dealer(Some(p("a.jpg")), &[p("b.jpg")]);
    let mut random = Script::zero();
    let dealt = deal(&position, &items, play(true), now(), &mut random, &[], 3).unwrap();
    // b finishes the saved round; the new round (zero randomness, swapped away from b) is [c, b, a]:
    // c, then a while the retained b stays in the bag.
    assert_eq!(
        dealt,
        Dealt {
            position: dealt_position(p("a.jpg"), &[p("b.jpg")]),
            cards: ps(&["b.jpg", "c.jpg", "a.jpg"]),
        }
    );
    assert_eq!(
        random.draws, 3,
        "one new round: two shuffle draws and one swap draw"
    );
}

#[test]
fn late_card_skips_kept_values() {
    use yaw_core::slideshow::{Dealt, deal};

    let items = ps(&["a.jpg", "b.jpg", "c.jpg"]);
    let position = dealer(Some(p("a.jpg")), &[p("b.jpg")]);
    let expected = Dealt {
        position: dealt_position(p("a.jpg"), &ps(&["b.jpg", "c.jpg"])),
        cards: ps(&["a.jpg"]),
    };
    for kept in [ps(&["b.jpg", "c.jpg"]), ps(&["b.jpg", "b.jpg", "c.jpg"])] {
        let mut random = Script::zero();
        let dealt = deal(&position, &items, play(true), now(), &mut random, &kept, 1).unwrap();
        // b (the saved round) is kept elsewhere; the new round [b, c, a] gives a, and b, c stay.
        assert_eq!(dealt, expected, "kept {kept:?}");
    }
}

#[test]
fn in_order_wrap_and_removed_current() {
    use yaw_core::slideshow::deal;

    struct Case {
        items: Vec<PathBuf>,
        current: Option<PathBuf>,
        bag: Vec<PathBuf>,
        kept: Vec<PathBuf>,
        count: usize,
        cards: Vec<PathBuf>,
    }
    let abc = ps(&["a.jpg", "b.jpg", "c.jpg"]);
    let cases = [
        // After the last item: back to the first.
        Case {
            items: abc.clone(),
            current: Some(p("c.jpg")),
            bag: vec![],
            kept: vec![],
            count: 1,
            cards: ps(&["a.jpg"]),
        },
        // After b comes c, kept elsewhere: the next value from there.
        Case {
            items: abc.clone(),
            current: Some(p("b.jpg")),
            bag: vec![],
            kept: ps(&["c.jpg"]),
            count: 1,
            cards: ps(&["a.jpg"]),
        },
        // The current item is gone: continue after where it was (Item::resume).
        Case {
            items: ps(&["a.jpg", "c.jpg", "d.jpg"]),
            current: Some(p("b.jpg")),
            bag: vec![],
            kept: vec![],
            count: 1,
            cards: ps(&["c.jpg"]),
        },
        Case {
            items: ps(&["a.jpg", "c.jpg", "d.jpg"]),
            current: Some(p("b.jpg")),
            bag: vec![],
            kept: ps(&["c.jpg"]),
            count: 1,
            cards: ps(&["d.jpg"]),
        },
        // Nothing shown yet: from the first item.
        Case {
            items: abc.clone(),
            current: None,
            bag: vec![],
            kept: ps(&["a.jpg"]),
            count: 1,
            cards: ps(&["b.jpg"]),
        },
        // Two cards, skipping a kept value; a saved bag is emptied.
        Case {
            items: ps(&["a.jpg", "b.jpg", "c.jpg", "d.jpg"]),
            current: Some(p("a.jpg")),
            bag: ps(&["c.jpg"]),
            kept: ps(&["c.jpg"]),
            count: 2,
            cards: ps(&["b.jpg", "d.jpg"]),
        },
    ];
    for (index, case) in cases.iter().enumerate() {
        let position = dealer(case.current.clone(), &case.bag);
        let mut random = Script::zero();
        let dealt = deal(
            &position,
            &case.items,
            play(false),
            now(),
            &mut random,
            &case.kept,
            case.count,
        )
        .unwrap();
        assert_eq!(dealt.cards, case.cards, "case {index}");
        assert_eq!(
            dealt.position,
            dealt_position(case.cards.last().unwrap().clone(), &[]),
            "case {index}: the dealer shows the last card, at the deal instant, with no bag"
        );
        assert_eq!(random.draws, 0, "case {index}: in order draws nothing");
    }
}

#[test]
fn fewer_values_repeat_only_after_exhaustion() {
    use yaw_core::slideshow::deal;

    // In order: every value once, then again.
    let items = ps(&["a.jpg", "b.jpg"]);
    let dealt = deal(
        &dealer(None, &[]),
        &items,
        play(false),
        now(),
        &mut Script::zero(),
        &[],
        5,
    )
    .unwrap();
    assert_eq!(dealt.cards, ps(&["a.jpg", "b.jpg", "a.jpg", "b.jpg", "a.jpg"]));

    // A kept value is avoided first, then values repeat.
    let dealt = deal(
        &dealer(Some(p("a.jpg")), &[]),
        &items,
        play(false),
        now(),
        &mut Script::zero(),
        &ps(&["a.jpg"]),
        2,
    )
    .unwrap();
    assert_eq!(dealt.cards, ps(&["b.jpg", "a.jpg"]));

    // A color list with a repeat counts each color once.
    let red = Color::rgb(0xC0, 0x10, 0x10);
    let green = Color::rgb(0x10, 0xC0, 0x10);
    let colors = [red, green, red];
    let dealt = deal(
        &dealer(None, &[]),
        &colors,
        play(false),
        now(),
        &mut Script::zero(),
        &[],
        3,
    )
    .unwrap();
    assert_eq!(dealt.cards, vec![red, green, red]);

    // Shuffled: each block of three cards holds every value once.
    let items = ps(&["a.jpg", "b.jpg", "c.jpg"]);
    for script in [vec![], vec![u64::MAX], vec![3 << 62, 1 << 62, 7, u64::MAX / 3]] {
        let dealt = deal(
            &dealer(None, &[]),
            &items,
            play(true),
            now(),
            &mut Script::of(&script),
            &[],
            7,
        )
        .unwrap();
        assert_eq!(dealt.cards.len(), 7, "{script:?}");
        for block in [&dealt.cards[0..3], &dealt.cards[3..6]] {
            let values: BTreeSet<_> = block.iter().collect();
            assert_eq!(values.len(), 3, "{script:?}: every value before a repeat");
        }
        let mut counts: BTreeMap<&PathBuf, usize> = BTreeMap::new();
        for card in &dealt.cards {
            *counts.entry(card).or_default() += 1;
        }
        let min = counts.values().min().copied().unwrap();
        let max = counts.values().max().copied().unwrap();
        assert_eq!(counts.len(), 3, "{script:?}");
        assert!(max - min <= 1, "{script:?}: {counts:?}");
    }
}

#[test]
fn zero_count_and_empty_items() {
    use yaw_core::slideshow::{Dealt, deal};

    let items = ps(&["a.jpg", "b.jpg", "c.jpg"]);
    for shuffle in [false, true] {
        let position = dealer(Some(p("b.jpg")), &[p("c.jpg"), p("a.jpg")]);
        let before_call = position.clone();
        let mut random = Script::zero();
        let dealt = deal(
            &position,
            &items,
            play(shuffle),
            now(),
            &mut random,
            &[p("a.jpg")],
            0,
        )
        .unwrap();
        assert_eq!(
            dealt,
            Dealt {
                position: before_call.clone(),
                cards: vec![],
            },
            "shuffle {shuffle}: no card, the position as it was"
        );
        assert_eq!(random.draws, 0);
        assert_eq!(position, before_call);

        for count in [0, 3] {
            let mut random = Script::zero();
            let empty: Vec<PathBuf> = Vec::new();
            let result = deal(&position, &empty, play(shuffle), now(), &mut random, &[], count);
            assert_eq!(result, Err(NoItems), "shuffle {shuffle}, count {count}");
            assert_eq!(random.draws, 0);
            assert_eq!(position, before_call);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Properties
// ---------------------------------------------------------------------------------------------

/// Item indices (with repeats), a current index (maybe not listed), a bag of indices (maybe stale,
/// repeated or holding the current item), the mode and a random script.
type Input = (Vec<u8>, Option<u8>, Vec<u8>, bool, Vec<u64>);

fn input(max_items: usize) -> impl Strategy<Value = Input> {
    (
        prop::collection::vec(0u8..6, 0..max_items),
        prop::option::of(0u8..7),
        prop::collection::vec(0u8..7, 0..8),
        any::<bool>(),
        prop::collection::vec(any::<u64>(), 0..6),
    )
}

fn one_card<T: Item + Debug>(of: impl Fn(u8) -> T, input: &Input) -> Result<(), TestCaseError> {
    use yaw_core::slideshow::{Dealt, deal, step};

    let (items, current, bag, shuffle, script) = input;
    let items: Vec<T> = items.iter().map(|i| of(*i)).collect();
    let bag: Vec<T> = bag.iter().map(|i| of(*i)).collect();
    let position = dealer(current.map(&of), &bag);
    let mut by_deal = Script::of(script);
    let mut by_step = Script::of(script);
    let dealt = deal(&position, &items, play(*shuffle), now(), &mut by_deal, &[], 1);
    let stepped = step(&position, &items, play(*shuffle), now(), &mut by_step);
    match stepped {
        Err(NoItems) => prop_assert_eq!(dealt, Err(NoItems)),
        Ok(stepped) => {
            let card = stepped.current.as_ref().unwrap().item.clone();
            prop_assert_eq!(
                dealt,
                Ok(Dealt {
                    position: stepped,
                    cards: vec![card],
                })
            );
        }
    }
    prop_assert_eq!(by_deal.draws, by_step.draws, "the same draws");
    Ok(())
}

#[test]
fn one_card_matches_step_and_draws() {
    runner()
        .run(&input(7), |input| {
            one_card(pic, &input)?;
            one_card(color, &input)
        })
        .unwrap();
}

fn avoid_kept<T: Item + Debug>(
    of: impl Fn(u8) -> T,
    input: &Input,
    kept_picks: &[u8],
    count_pick: u8,
) -> Result<(), TestCaseError> {
    use yaw_core::slideshow::deal;

    let (items, current, bag, shuffle, script) = input;
    let items: Vec<T> = items.iter().map(|i| of(*i)).collect();
    let values = distinct(&items);
    // Distinct listed kept values, then a count that still leaves enough values.
    let mut kept: Vec<T> = Vec::new();
    for pick in kept_picks {
        let value = values[usize::from(*pick) % values.len()].clone();
        if !kept.contains(&value) && kept.len() < values.len() {
            kept.push(value);
        }
    }
    let count = usize::from(count_pick) % (values.len() - kept.len() + 1);
    let bag: Vec<T> = bag.iter().map(|i| of(*i)).collect();
    let current = current.map(&of);
    let position = dealer(current.clone(), &bag);
    let mut random = Script::of(script);
    let dealt = deal(
        &position,
        &items,
        play(*shuffle),
        now(),
        &mut random,
        &kept,
        count,
    )
    .unwrap();

    prop_assert_eq!(dealt.cards.len(), count);
    let mut all: HashSet<T> = kept.iter().cloned().collect();
    for card in &dealt.cards {
        prop_assert!(items.contains(card), "listed card");
        prop_assert!(all.insert(card.clone()), "kept and dealt values are distinct");
    }
    match dealt.cards.last() {
        None => prop_assert_eq!(&dealt.position, &position, "no card: the position as it was"),
        Some(last) => {
            let shown = dealt.position.current.as_ref().unwrap();
            prop_assert_eq!(&shown.item, last);
            prop_assert_eq!(shown.at, now());
            if !*shuffle {
                prop_assert!(dealt.position.bag.is_empty());
            }
        }
    }
    // Shuffled, when the saved round holds enough eligible values, the cards are its first
    // eligible values and the rest of the round keeps its order.
    let round = cleaned(&bag, &items, current.as_ref());
    let eligible: Vec<T> = round.iter().filter(|v| !kept.contains(v)).cloned().collect();
    if *shuffle && count > 0 && eligible.len() >= count {
        prop_assert_eq!(&dealt.cards[..], &eligible[..count]);
        prop_assert_eq!(random.draws, 0);
        let rest: Vec<T> = round
            .iter()
            .filter(|v| !dealt.cards.contains(v))
            .cloned()
            .collect();
        prop_assert_eq!(&dealt.position.bag, &rest);
    }
    Ok(())
}

#[test]
fn allocations_avoid_kept_when_enough_values() {
    let strategy = (
        input(8).prop_filter("some items", |input| !input.0.is_empty()),
        prop::collection::vec(any::<u8>(), 0..6),
        any::<u8>(),
    );
    runner()
        .run(&strategy, |(input, kept, count)| {
            avoid_kept(pic, &input, &kept, count)?;
            avoid_kept(color, &input, &kept, count)
        })
        .unwrap();
}

fn full_deal<T: Item + Debug>(
    of: impl Fn(u8) -> T,
    input: &Input,
    count: usize,
) -> Result<(), TestCaseError> {
    use yaw_core::slideshow::deal;

    let (items, current, bag, shuffle, script) = input;
    let items: Vec<T> = items.iter().map(|i| of(*i)).collect();
    let values = distinct(&items);
    let bag: Vec<T> = bag.iter().map(|i| of(*i)).collect();
    let position = dealer(current.map(&of), &bag);
    let before_call = (position.clone(), items.clone());
    let mut random = Script::of(script);
    let dealt = deal(&position, &items, play(*shuffle), now(), &mut random, &[], count).unwrap();

    prop_assert_eq!(dealt.cards.len(), count);
    let mut counts: HashMap<T, usize> = HashMap::new();
    for card in &dealt.cards {
        prop_assert!(items.contains(card), "listed card");
        *counts.entry(card.clone()).or_default() += 1;
    }
    let floor = count / values.len();
    let ceil = count.div_ceil(values.len());
    for value in &values {
        let n = counts.get(value).copied().unwrap_or(0);
        prop_assert!(
            n == floor || n == ceil,
            "{:?} dealt {} times of {}",
            value,
            n,
            count
        );
    }
    // At most one new round per card, each at most one draw per value.
    prop_assert!(random.draws <= count * values.len(), "draws {}", random.draws);
    prop_assert_eq!((position, items), before_call, "inputs unchanged");
    Ok(())
}

#[test]
fn full_deal_multiplicity_and_termination() {
    let strategy = (
        input(7).prop_filter("some items", |input| !input.0.is_empty()),
        0usize..17,
    );
    runner()
        .run(&strategy, |(input, count)| {
            full_deal(pic, &input, count)?;
            full_deal(color, &input, count)
        })
        .unwrap();
}

fn consecutive<T: Item + Debug>(
    of: impl Fn(u8) -> T,
    input: &Input,
    count: usize,
) -> Result<(), TestCaseError> {
    use yaw_core::slideshow::deal;

    let (items, current, bag, _, script) = input;
    let items: Vec<T> = items.iter().map(|i| of(*i)).collect();
    let values = distinct(&items);
    // The current item is listed, or nothing is shown yet.
    let current = current.map(|i| values[usize::from(i) % values.len()].clone());
    let start = current
        .as_ref()
        .map_or(0, |c| values.iter().position(|v| v == c).unwrap() + 1);
    let bag: Vec<T> = bag.iter().map(|i| of(*i)).collect();
    let mut random = Script::of(script);
    let dealt = deal(
        &dealer(current, &bag),
        &items,
        play(false),
        now(),
        &mut random,
        &[],
        count,
    )
    .unwrap();
    let expected: Vec<T> = (0..count)
        .map(|i| values[(start + i) % values.len()].clone())
        .collect();
    prop_assert_eq!(&dealt.cards, &expected);
    prop_assert_eq!(random.draws, 0);
    if count > 0 {
        prop_assert!(dealt.position.bag.is_empty());
    }
    Ok(())
}

#[test]
fn in_order_cards_are_consecutive() {
    let strategy = (
        input(7).prop_filter("some items", |input| !input.0.is_empty()),
        0usize..13,
    );
    runner()
        .run(&strategy, |(input, count)| {
            consecutive(pic, &input, count)?;
            consecutive(color, &input, count)
        })
        .unwrap();
}
