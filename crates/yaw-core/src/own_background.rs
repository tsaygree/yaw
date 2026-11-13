//! Pure preservation and restoration of the user's background (DESIGN.md §5.4).
//!
//! The engine derives [`changes`] first and does nothing when they are empty. Otherwise it
//! reads the current screen; a failed read means no change. It calls [`take_over`] and
//! persists the returned snapshot before applying anything. It maps the restore to the
//! Wallpaper interface's small calls, then applies the Picture/Color entries and records
//! successful entries, including Own. Missing pictures become problems in the engine.
//! The engine supplies the existence predicate and handles interface errors.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::state::{AppliedBackground, DisplayKey, OwnBackground};

/// Snapshot to persist and any restoration needed before applying changed backgrounds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Takeover {
    /// Persist this snapshot before any apply; None is retained for Own without a snapshot.
    pub snapshot: Option<OwnBackground>,
    /// Restoration for exactly the displays entering Own, if a snapshot is available.
    pub restore: Option<Restore>,
}

/// The saved background restricted to displays entering Own, with missing-file fallbacks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Restore {
    /// Exactly the Own displays; None pictures show the saved color, with saved rotation.
    pub background: OwnBackground,
    /// Restored display to its missing saved path; suppressed when rotation is active.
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
/// The returned snapshot must be persisted before any apply. Existence is checked only
/// for restored pictures; missing pictures use the saved color without changing the snapshot.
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
        rotation: snapshot.rotation.clone(),
    };
    let mut missing = BTreeMap::new();
    for (display, value) in changes {
        if *value != AppliedBackground::Own {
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
