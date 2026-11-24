//! Pure slideshow timing, picture order and shuffle rounds (DESIGN.md §6.3).
//!
//! The [`engine`](crate::engine) passes current settings, a saved position, now and a generator, then saves
//! changed returned positions in the existing state slots (§7). Automatic checks use `is_due`
//! without scanning; `next_change` supplies the timer. No automatic checks run locked or paused.
//! Rescan (`PictureFolder::scan` then `pictures`, or the configured color list) and call `show`
//! on due, active settings changes, unlock and theme activation. Theme activation still calls
//! `show` while locked. Apply-once while paused follows the engine's manual-control rules.
//! Next background rescans and calls `step`. No previous settings or caller bag resets are needed,
//! including for inactive slideshows, restarts and hand edits.
//!
//! The engine omits a picture Windows cannot apply and retries `step` from the returned position;
//! counting and persisting exclusions belongs there. `NoItems` leaves the real background and
//! becomes a problem; `hdr_skipped > 0` also becomes a problem (§4.5); so does `webp_skipped > 0`. These functions perform no
//! application, capability detection, pause/lock gating or several-display dealing.

use std::cmp::Ordering;
use std::collections::HashSet;
use std::hash::{BuildHasherDefault, DefaultHasher, Hash};
use std::path::{Path, PathBuf};

use jiff::{SignedDuration, Timestamp};

use crate::appearance::Color;
use crate::config::{ColorSlideshow, Interval, PictureSlideshow};
use crate::state::{Shown, SlideshowState};

type Set<T> = HashSet<T, BuildHasherDefault<DefaultHasher>>;

/// Case-insensitive ordinary picture extensions (DESIGN.md §6.3).
pub const PICTURE_EXTENSIONS: [&str; 9] = ["jpg", "jpeg", "jfif", "png", "bmp", "gif", "tif", "tiff", "webp"];
/// HDR extension, accepted only when the caller reports support (DESIGN.md §6.3).
pub const HDR_EXTENSION: &str = "jxr";

/// WebP extension, left out while Windows' WebP decoder doesn't work (DESIGN.md §6.3).
pub const WEBP_EXTENSION: &str = "webp";

/// Whether the path's extension is `webp`, in any case. A file is recognized by its extension only.
pub fn is_webp(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case(WEBP_EXTENSION))
}

/// Caller-supplied randomness; the core never seeds a generator (DESIGN.md §4.1, §6.3).
pub trait Random {
    /// Supply the next 64 uniformly distributed bits. Even constant sources terminate safely.
    fn next_u64(&mut self) -> u64;
}

/// Values playable by the pure slideshow rules (DESIGN.md §6.3).
pub trait Item: Clone + Eq + Hash {
    /// Index to use after a removed item. Out-of-range results fall back to the first item.
    /// Pictures require `items` in the play order returned by `pictures`; colors restart at zero.
    fn resume(items: &[Self], gone: &Self) -> usize;
}

impl Item for Color {
    fn resume(_items: &[Self], _gone: &Self) -> usize {
        0
    }
}

impl Item for PathBuf {
    fn resume(items: &[Self], gone: &Self) -> usize {
        let gone_key = path_key(gone);
        items
            .iter()
            .position(|item| {
                compare_keys(&path_key(item), &gone_key).then_with(|| item.cmp(gone)) == Ordering::Greater
            })
            .unwrap_or(0)
    }
}

/// Current playback settings, independent of earlier settings (DESIGN.md §6.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Play {
    /// How long an item shows, measured from its shown instant.
    pub interval: Interval,
    /// Whether steps consume a shuffle round instead of the list order.
    pub shuffle: bool,
}

impl From<&PictureSlideshow> for Play {
    fn from(settings: &PictureSlideshow) -> Self {
        Self {
            interval: settings.interval_minutes,
            shuffle: settings.shuffle,
        }
    }
}

impl From<&ColorSlideshow> for Play {
    fn from(settings: &ColorSlideshow) -> Self {
        Self {
            interval: settings.interval_minutes,
            shuffle: settings.shuffle,
        }
    }
}

/// Filtered pictures and unsupported HDR count (DESIGN.md §6.3, §4.5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pictures {
    /// Unique paths in component-wise, case-folded natural order, then exact path order.
    pub items: Vec<PathBuf>,
    /// Distinct unsupported JXR paths; other ignored extensions do not count.
    pub hdr_skipped: usize,
    /// Distinct WebP paths left out by [`Pictures::without_webp`].
    pub webp_skipped: usize,
}

impl Pictures {
    /// Move every WebP item out of `items`, keeping the order of the rest, and add their number to
    /// `webp_skipped` (saturating). Items are unique, so the count is of distinct paths.
    pub fn without_webp(self) -> Pictures {
        let Pictures {
            items,
            hdr_skipped,
            webp_skipped,
        } = self;
        let (webp, items): (Vec<_>, Vec<_>) = items.into_iter().partition(|path| is_webp(path));
        Pictures {
            items,
            hdr_skipped,
            webp_skipped: webp_skipped.saturating_add(webp.len()),
        }
    }
}

/// No playable values; the engine retains the background and reports a problem (§6.3, §4.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoItems;

/// Filter lexical extensions and sort without filesystem access (DESIGN.md §6.3).
/// Path equality alone defines duplicates; JXR support is supplied by the caller.
pub fn pictures(files: Vec<PathBuf>, jxr_supported: bool) -> Pictures {
    let mut seen = Set::default();
    let mut keyed = Vec::new();
    let mut hdr_skipped = 0;
    for path in files {
        if !seen.insert(path.clone()) {
            continue;
        }
        let Some(extension) = path.extension().and_then(|value| value.to_str()) else {
            continue;
        };
        let hdr = extension.eq_ignore_ascii_case(HDR_EXTENSION);
        if hdr && !jxr_supported {
            hdr_skipped += 1;
        } else if hdr
            || PICTURE_EXTENSIONS
                .iter()
                .any(|value| extension.eq_ignore_ascii_case(value))
        {
            keyed.push((path_key(&path), path));
        }
    }
    keyed.sort_by(|(a_key, a), (b_key, b)| compare_keys(a_key, b_key).then_with(|| a.cmp(b)));
    let mut items: Vec<_> = keyed.into_iter().map(|(_, path)| path).collect();
    items.dedup();
    Pictures {
        items,
        hdr_skipped,
        webp_skipped: 0,
    }
}

fn path_key(path: &Path) -> Vec<String> {
    path.components()
        .map(|part| part.as_os_str().to_string_lossy().to_lowercase())
        .collect()
}

fn compare_keys(a: &[String], b: &[String]) -> Ordering {
    for (a, b) in a.iter().zip(b) {
        let order = natural(a, b);
        if order != Ordering::Equal {
            return order;
        }
    }
    a.len().cmp(&b.len())
}

fn natural(a: &str, b: &str) -> Ordering {
    let mut a = a.chars().peekable();
    let mut b = b.chars().peekable();
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let x: String = std::iter::from_fn(|| a.next_if(|c| c.is_ascii_digit())).collect();
                let y: String = std::iter::from_fn(|| b.next_if(|c| c.is_ascii_digit())).collect();
                let x = x.trim_start_matches('0');
                let y = y.trim_start_matches('0');
                let order = x.len().cmp(&y.len()).then_with(|| x.cmp(y));
                if order != Ordering::Equal {
                    return order;
                }
            }
            (Some(x), Some(y)) => {
                let order = x.cmp(&y);
                if order != Ordering::Equal {
                    return order;
                }
                a.next();
                b.next();
            }
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
        }
    }
}

/// Absolute next deadline, or None without a current item or beyond Jiff's range (§6.3).
pub fn next_change<T>(position: &SlideshowState<T>, interval: Interval) -> Option<Timestamp> {
    position
        .current
        .as_ref()?
        .at
        .checked_add(SignedDuration::from_mins(i64::from(interval.minutes())))
        .ok()
}

/// Due without a current item, at the deadline, or after the clock moves behind shown time (§6.3).
/// An overflowed deadline is not due when now is at or after the shown time.
pub fn is_due<T>(position: &SlideshowState<T>, interval: Interval, now: Timestamp) -> bool {
    let Some(current) = &position.current else {
        return true;
    };
    now < current.at || next_change(position, interval).is_some_and(|deadline| deadline <= now)
}

/// Keep the entire position if its listed current item is not due; otherwise step once (§6.3).
/// Empty items fail even before a deadline. No input is mutated or bag normalized without a step.
pub fn show<T: Item>(
    position: &SlideshowState<T>,
    items: &[T],
    play: Play,
    now: Timestamp,
    random: &mut impl Random,
) -> Result<SlideshowState<T>, NoItems> {
    if items.is_empty() {
        return Err(NoItems);
    }
    if position
        .current
        .as_ref()
        .is_some_and(|current| items.contains(&current.item))
        && !is_due(position, play.interval, now)
    {
        return Ok(position.clone());
    }
    step(position, items, play, now, random)
}

/// Advance exactly once and restart the timer at now, regardless of the deadline (§6.3).
/// Duplicates keep their first occurrence. In-order steps discard the round; shuffle consumes the
/// cleaned saved round before starting another. Merely toggling settings never ends an open round.
pub fn step<T: Item>(
    position: &SlideshowState<T>,
    items: &[T],
    play: Play,
    now: Timestamp,
    random: &mut impl Random,
) -> Result<SlideshowState<T>, NoItems> {
    let mut listed = Set::default();
    let distinct: Vec<T> = items
        .iter()
        .filter(|item| listed.insert(*item))
        .cloned()
        .collect();
    if distinct.is_empty() {
        return Err(NoItems);
    }
    let current = position.current.as_ref().map(|shown| &shown.item);
    if !play.shuffle {
        let index = match current {
            None => 0,
            Some(current) => distinct
                .iter()
                .position(|item| item == current)
                .map(|index| if index + 1 == distinct.len() { 0 } else { index + 1 })
                .unwrap_or_else(|| T::resume(&distinct, current)),
        };
        let chosen = distinct
            .get(index)
            .or_else(|| distinct.first())
            .ok_or(NoItems)?
            .clone();
        return Ok(SlideshowState {
            current: Some(Shown {
                item: chosen,
                at: now,
            }),
            bag: Vec::new(),
        });
    }
    let mut seen = Set::default();
    let mut round: Vec<T> = position
        .bag
        .iter()
        .filter(|item| listed.contains(*item) && Some(*item) != current && seen.insert(*item))
        .cloned()
        .collect();
    if round.is_empty() {
        round = distinct;
        for last in (1..round.len()).rev() {
            let other = below(last + 1, random);
            safe_swap(&mut round, last, other);
        }
        if round.len() >= 2 && round.first() == current {
            let other = 1 + below(round.len() - 1, random);
            safe_swap(&mut round, 0, other);
        }
    }
    let mut round = round.into_iter();
    let chosen = round.next().ok_or(NoItems)?;
    Ok(SlideshowState {
        current: Some(Shown {
            item: chosen,
            at: now,
        }),
        bag: round.collect(),
    })
}

/// A dealer position and the cards allocated in display order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dealt<T> {
    pub position: SlideshowState<T>,
    pub cards: Vec<T>,
}

/// Allocate cards while avoiding retained values until every distinct value is taken.
pub fn deal<T: Item>(
    position: &SlideshowState<T>,
    items: &[T],
    play: Play,
    at: Timestamp,
    random: &mut impl Random,
    kept: &[T],
    count: usize,
) -> Result<Dealt<T>, NoItems> {
    let mut listed = Set::default();
    let distinct: Vec<_> = items.iter().filter(|v| listed.insert(*v)).cloned().collect();
    if distinct.is_empty() {
        return Err(NoItems);
    }
    if count == 0 {
        return Ok(Dealt {
            position: position.clone(),
            cards: Vec::new(),
        });
    }
    let mut taken: Set<T> = kept.iter().filter(|v| listed.contains(*v)).cloned().collect();
    let mut result = position.clone();
    let current = result.current.as_ref().map(|v| &v.item);
    let mut seen = Set::default();
    result
        .bag
        .retain(|v| listed.contains(v) && Some(v) != current && seen.insert(v.clone()));
    let mut cards = Vec::new();
    for _ in 0..count {
        if taken.len() == distinct.len() {
            taken.clear();
        }
        let chosen = if play.shuffle {
            if !result.bag.iter().any(|v| !taken.contains(v)) {
                let fresh = step(
                    &SlideshowState {
                        current: result.current.clone(),
                        bag: Vec::new(),
                    },
                    &distinct,
                    play,
                    at,
                    random,
                )?;
                result.bag = fresh
                    .current
                    .into_iter()
                    .map(|v| v.item)
                    .chain(fresh.bag)
                    .collect();
            }
            let index = result
                .bag
                .iter()
                .position(|v| !taken.contains(v))
                .ok_or(NoItems)?;
            result.bag.remove(index)
        } else {
            let start = result.current.as_ref().map_or(0, |v| {
                distinct
                    .iter()
                    .position(|x| x == &v.item)
                    .map(|i| (i + 1) % distinct.len())
                    .unwrap_or_else(|| {
                        let index = T::resume(&distinct, &v.item);
                        if index < distinct.len() { index } else { 0 }
                    })
            });
            let chosen = (0..distinct.len())
                .filter_map(|i| distinct.get((start + i) % distinct.len()))
                .find(|v| !taken.contains(*v))
                .ok_or(NoItems)?
                .clone();
            result.bag.clear();
            chosen
        };
        taken.insert(chosen.clone());
        cards.push(chosen.clone());
        result.current = Some(Shown { item: chosen, at });
    }
    Ok(Dealt {
        position: result,
        cards,
    })
}

// One bounded draw, with bucket counts differing by at most one among 2^64 inputs.
// This negligible per-draw bias is not a bound on a full permutation's distribution.
fn below(bound: usize, random: &mut impl Random) -> usize {
    ((u128::from(random.next_u64()) * bound as u128) >> 64) as usize
}

fn safe_swap<T>(items: &mut [T], a: usize, b: usize) {
    let (low, high) = if a < b { (a, b) } else { (b, a) };
    if low == high {
        return;
    }
    if let Some((left, right)) = items.split_at_mut_checked(high)
        && let (Some(a), Some(b)) = (left.get_mut(low), right.first_mut())
    {
        std::mem::swap(a, b);
    }
}
