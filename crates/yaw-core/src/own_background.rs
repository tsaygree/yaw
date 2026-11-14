//! Pure preservation and restoration of the user's background (DESIGN.md §5.4).
//!
//! On every evaluation the engine first calls [`clear_ended_periods`] with the desired
//! backgrounds, then derives [`changes`]; when they are empty it reads and applies nothing.
//! Otherwise it reads the current screen; a failed read means no change. It calls
//! [`take_over`] and persists the returned snapshot before applying anything. It maps the
//! restore to the Wallpaper interface's small calls, starting Windows' slideshow only when the
//! restore has a rotation, then applies the Picture/Color entries, records successful entries,
//! including Own. The [`engine`](crate::engine) derives fallback problems from persisted markers
//! at every check, including after a restart. The engine supplies
//! the existence predicate and each display's background setting, and handles interface errors.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::interfaces::FailureKind;
use crate::problems::{BackgroundSetting, Check, Problem, Problems};
use crate::state::{AppliedBackground, DisplayKey, OwnBackground, WindowsRotation};

/// Snapshot to persist and any restoration needed before applying changed backgrounds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Takeover {
    /// Persist this snapshot before any apply; None is retained for Own without a snapshot.
    pub snapshot: Option<OwnBackground>,
    /// Restoration for exactly the displays entering Own, if a snapshot is available.
    pub restore: Option<Restore>,
}

/// The saved background restricted to displays entering Own, with fallbacks for missing pictures and
/// for Spotlight, which can't be restored (§5.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Restore {
    /// Exactly the Own displays; None pictures show the saved color. The rotation is the saved Windows
    /// slideshow, if any: a Spotlight snapshot restores no picture and no rotation.
    pub background: OwnBackground,
    /// Restored display to its missing saved path; empty while Windows' slideshow or Spotlight was on.
    pub missing: BTreeMap<DisplayKey, PathBuf>,
}

/// Return only desired entries differing in full from their last-applied value.
/// Unchanged desired values leave manual screen changes alone, including Own to Own.
pub fn changes(
    desired: &BTreeMap<DisplayKey, AppliedBackground>,
    last_applied: &BTreeMap<DisplayKey, AppliedBackground>,
) -> BTreeMap<DisplayKey, AppliedBackground> {
    desired
        .iter()
        .filter(|(display, background)| last_applied.get(display) != Some(*background))
        .map(|(display, background)| (display.clone(), background.clone()))
        .collect()
}

/// Preserve user backgrounds before takeover and plan restoration for Own changes.
/// The returned snapshot must be persisted before any apply. Existence is checked only for restored
/// pictures, never under Spotlight; missing pictures use the saved color without changing the snapshot.
pub fn take_over(
    changes: &BTreeMap<DisplayKey, AppliedBackground>,
    screen: &OwnBackground,
    last_applied: &BTreeMap<DisplayKey, AppliedBackground>,
    saved: Option<&OwnBackground>,
    exists: impl FnMut(&Path) -> bool,
) -> Takeover {
    if changes.is_empty()
        || (saved.is_none() && changes.values().all(|value| *value == AppliedBackground::Own))
    {
        return Takeover {
            snapshot: saved.cloned(),
            restore: None,
        };
    }

    let user_changed = screen.pictures.iter().any(|(display, picture)| {
        last_applied.contains_key(display) && !shows_yaw(picture, screen, last_applied)
    });
    let shared = saved.filter(|_| !user_changed).unwrap_or(screen);
    let mut snapshot = OwnBackground {
        pictures: saved.map(|saved| saved.pictures.clone()).unwrap_or_default(),
        fit: shared.fit,
        color: shared.color,
        rotation: shared.rotation.clone(),
    };
    for (display, picture) in &screen.pictures {
        if !shows_yaw(picture, screen, last_applied) {
            snapshot.pictures.insert(display.clone(), picture.clone());
        }
    }

    let restore = changes
        .values()
        .any(|value| *value == AppliedBackground::Own)
        .then(|| restore(changes, &snapshot, exists));
    Takeover {
        snapshot: Some(snapshot),
        restore,
    }
}

/// Record the problems of a takeover's restore on each restored display's background setting
/// (§4.5, §5.4): SpotlightWasOn when the snapshot had Windows Spotlight on, otherwise
/// OwnPictureMissing for each display whose saved picture is missing. They are rule conditions,
/// recorded as Lasting, so they show at once; displays sharing a setting give one problem.
pub fn record_problems(
    takeover: &Takeover,
    problems: &mut Problems,
    mut setting: impl FnMut(&DisplayKey) -> BackgroundSetting,
) {
    let Some(restore) = &takeover.restore else {
        return;
    };
    if takeover
        .snapshot
        .as_ref()
        .is_some_and(|snapshot| snapshot.rotation == Some(WindowsRotation::Spotlight))
    {
        for display in restore.background.pictures.keys() {
            problems.record(Problem::SpotlightWasOn(setting(display)), FailureKind::Lasting);
        }
    } else {
        for display in restore.missing.keys() {
            problems.record(Problem::OwnPictureMissing(setting(display)), FailureKind::Lasting);
        }
    }
}

/// Clear the own-background problems of every setting whose "Don't change" period has ended: a
/// setting is in its period while a display desiring Own uses it (§4.5, §6.6). Other problems stay.
pub fn clear_ended_periods(
    desired: &BTreeMap<DisplayKey, AppliedBackground>,
    problems: &mut Problems,
    mut setting: impl FnMut(&DisplayKey) -> BackgroundSetting,
) {
    let active: Vec<_> = desired
        .iter()
        .filter(|(_, background)| **background == AppliedBackground::Own)
        .map(|(display, _)| setting(display))
        .collect();
    let ended: Vec<_> = problems
        .current()
        .map(Problem::check)
        .filter(|check| matches!(check, Check::OwnBackground(at) if !active.contains(at)))
        .collect();
    for check in ended {
        problems.clear(&check);
    }
}

fn shows_yaw(
    picture: &Option<PathBuf>,
    screen: &OwnBackground,
    last_applied: &BTreeMap<DisplayKey, AppliedBackground>,
) -> bool {
    screen.rotation.is_none()
        && last_applied
            .values()
            .any(|background| match (picture, background) {
                (Some(picture), AppliedBackground::Picture { path, .. }) => picture == path,
                (None, AppliedBackground::Color { value }) => screen.color == *value,
                _ => false,
            })
}

fn restore(
    changes: &BTreeMap<DisplayKey, AppliedBackground>,
    snapshot: &OwnBackground,
    mut exists: impl FnMut(&Path) -> bool,
) -> Restore {
    let spotlight = snapshot.rotation == Some(WindowsRotation::Spotlight);
    let common = snapshot
        .pictures
        .values()
        .next()
        .filter(|first| snapshot.pictures.values().all(|picture| picture == *first))
        .cloned()
        .flatten();
    let mut background = OwnBackground {
        pictures: BTreeMap::new(),
        fit: snapshot.fit,
        color: snapshot.color,
        rotation: snapshot
            .rotation
            .clone()
            .filter(|rotation| *rotation != WindowsRotation::Spotlight),
    };
    let mut missing = BTreeMap::new();
    for (display, value) in changes {
        if *value != AppliedBackground::Own {
            continue;
        }
        if spotlight {
            background.pictures.insert(display.clone(), None);
            continue;
        }
        let picture = snapshot.pictures.get(display).unwrap_or(&common).clone();
        let picture = match picture {
            Some(path) if !exists(&path) => {
                if snapshot.rotation.is_none() {
                    missing.insert(display.clone(), path);
                }
                None
            }
            picture => picture,
        };
        background.pictures.insert(display.clone(), picture);
    }
    Restore { background, missing }
}
