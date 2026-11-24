//! Pure preservation and restoration of the user's background (DESIGN.md §5.4).
//!
//! The engine classifies fresh readings against prior snapshots and ownership markers, then saves
//! a corrected snapshot before applying a group step. Global clears restore color throughout the
//! group; pictures recover together when every required file exists. Genuine user changes defer
//! destructive restores. Every affected display stays unfinished until the whole step succeeds.
//! Pictures YAW's settings can show count as YAW's once a snapshot exists, so a YAW picture left on
//! another virtual desktop is never saved as the user's.

use crate::appearance::{Color, Fit};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::config::{Background, Config};
use crate::interfaces::FailureKind;
use crate::problems::{BackgroundSetting, Check, Problem, Problems};
use crate::state::{AppliedBackground, DisplayKey, LastApplied, OwnBackground, WindowsRotation};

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
    let last = LastApplied {
        backgrounds: last_applied.clone(),
        ..LastApplied::default()
    };
    let result = take_over_group(
        GroupInput {
            changes,
            screen,
            last_applied: &last,
            saved,
        },
        exists,
    );
    let restore = match result.step {
        GroupAction::Apply(step) => result.snapshot.as_ref().map(|saved| Restore {
            background: OwnBackground {
                pictures: step.affected,
                fit: saved.fit,
                color: saved.color,
                rotation: step.rotation,
            },
            missing: step.fallbacks,
        }),
        GroupAction::None | GroupAction::Defer => None,
    };
    Takeover {
        snapshot: result.snapshot,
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

/// Pictures YAW's settings can show (DESIGN.md §5.4): each theme's picture and every file inside
/// each theme's picture slideshow folder, at any depth, whatever source and mode the theme uses now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConfiguredPictures {
    pictures: BTreeSet<PathBuf>,
    folders: BTreeSet<PathBuf>,
}

impl ConfiguredPictures {
    /// Collects both themes' picture and slideshow folder; unset and empty paths are skipped.
    pub fn from_config(config: &Config) -> Self {
        let mut set = Self::default();
        for background in [&config.light.background, &config.dark.background] {
            set.add(background);
        }
        for display in config.displays.values() {
            for theme in [&display.light, &display.dark].into_iter().flatten() {
                set.add(&theme.background);
            }
        }
        set
    }

    fn add(&mut self, background: &Background) {
        if let Some(path) = &background.picture.path
            && !path.as_os_str().is_empty()
        {
            self.pictures.insert(path.clone());
        }
        if let Some(folder) = &background.picture_slideshow.folder
            && !folder.as_os_str().is_empty()
        {
            self.folders.insert(folder.clone());
        }
    }

    /// Whether `picture` is a configured picture or lies strictly inside a configured folder,
    /// compared component by component as written: no normalisation, no case folding.
    pub fn contains(&self, picture: &Path) -> bool {
        self.pictures.contains(picture)
            || self
                .folders
                .iter()
                .any(|folder| picture != folder && picture.starts_with(folder))
    }
}

fn shows_yaw(
    picture: &Option<PathBuf>,
    screen: &OwnBackground,
    last_applied: &BTreeMap<DisplayKey, AppliedBackground>,
    configured: Option<&ConfiguredPictures>,
) -> bool {
    (picture
        .as_deref()
        .zip(configured)
        .is_some_and(|(picture, configured)| configured.contains(picture)))
        || (screen.rotation.is_none()
            && last_applied
                .values()
                .any(|background| match (picture, background) {
                    (Some(picture), AppliedBackground::Picture { path, .. }) => picture == path,
                    (None, AppliedBackground::Color { value }) => screen.color == *value,
                    _ => false,
                }))
}

/// Connected readings and the persisted ownership markers used to classify them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupInput<'a> {
    pub changes: &'a BTreeMap<DisplayKey, AppliedBackground>,
    pub screen: &'a OwnBackground,
    pub last_applied: &'a LastApplied,
    pub saved: Option<&'a OwnBackground>,
}
/// One indivisible ownership step; persist all affected marks before its first call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupStep {
    pub affected: BTreeMap<DisplayKey, Option<PathBuf>>,
    pub fit: Option<Fit>,
    pub color: Option<Color>,
    pub rotation: Option<WindowsRotation>,
    pub fallbacks: BTreeMap<DisplayKey, PathBuf>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GroupAction {
    None,
    Defer,
    Apply(GroupStep),
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupTakeover {
    pub snapshot: Option<OwnBackground>,
    pub step: GroupAction,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Recovery {
    Nothing,
    DropFallbacks,
    Apply(GroupStep),
}

/// Why a saved own picture cannot be restored without changing other displays.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unshown {
    Spotlight,
    Missing(PathBuf),
    NoPicture,
}

/// Pictures-only restoration and snapshot for a mixed group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MixedTakeover {
    pub snapshot: Option<OwnBackground>,
    pub restore: BTreeMap<DisplayKey, PathBuf>,
    pub unshown: BTreeMap<DisplayKey, Unshown>,
    pub untouched: BTreeSet<DisplayKey>,
}

/// Classify a saved picture without probing files under Spotlight.
pub fn unshown(
    saved: &OwnBackground,
    display: &DisplayKey,
    mut exists: impl FnMut(&Path) -> bool,
) -> Option<Unshown> {
    if saved.rotation == Some(WindowsRotation::Spotlight) {
        return Some(Unshown::Spotlight);
    }
    match intended(saved, display) {
        None => Some(Unshown::NoPicture),
        Some(path) if !exists(&path) => Some(Unshown::Missing(path)),
        Some(_) => None,
    }
}

/// Preserve global ownership values and restore only each entering Own picture.
pub fn take_over_mixed(
    input: GroupInput<'_>,
    configured: &ConfiguredPictures,
    mut exists: impl FnMut(&Path) -> bool,
) -> MixedTakeover {
    let mut snapshot = input.saved.cloned().unwrap_or_else(|| input.screen.clone());
    if let Some(saved) = input.saved {
        for (display, picture) in &input.screen.pictures {
            let exact_restored = restored(&input, display) && *picture == intended(saved, display);
            if !input.last_applied.unfinished.contains(display)
                && !fallback(&input, display)
                && !exact_restored
                && !shows_yaw(
                    picture,
                    input.screen,
                    &input.last_applied.backgrounds,
                    Some(configured),
                )
            {
                snapshot.pictures.insert(display.clone(), picture.clone());
            }
        }
    }
    let mut result = MixedTakeover {
        snapshot: Some(snapshot.clone()),
        restore: BTreeMap::new(),
        unshown: BTreeMap::new(),
        untouched: BTreeSet::new(),
    };
    for (display, value) in input.changes {
        if *value != AppliedBackground::Own {
            continue;
        }
        if input.saved.is_none() {
            if input.screen.pictures.get(display).is_some_and(Option::is_some) {
                result.untouched.insert(display.clone());
            }
        } else if let Some(reason) = unshown(&snapshot, display, &mut exists) {
            result.unshown.insert(display.clone(), reason);
        } else if let Some(path) = intended(&snapshot, display) {
            result.restore.insert(display.clone(), path);
        }
    }
    result
}

/// End only evaluated periods, keeping disconnected same-theme settings alive.
pub fn end_periods(
    problems: &mut Problems,
    theme: crate::appearance::Theme,
    evaluated: &[BackgroundSetting],
    active: &[BackgroundSetting],
) {
    let ended: Vec<_> = problems.current().map(Problem::check).filter(|check| {
        matches!(check, Check::OwnBackground(at) if at.theme != theme || (evaluated.contains(at) && !active.contains(at)))
    }).collect();
    for check in ended {
        problems.clear(&check);
    }
}

fn intended(saved: &OwnBackground, display: &DisplayKey) -> Option<PathBuf> {
    saved
        .pictures
        .get(display)
        .and_then(Clone::clone)
        .or_else(|| saved.pictures.values().find_map(Clone::clone))
}
fn normalized(rotation: &Option<WindowsRotation>) -> Option<&WindowsRotation> {
    rotation.as_ref().filter(|r| **r != WindowsRotation::Spotlight)
}
fn fallback(input: &GroupInput<'_>, display: &DisplayKey) -> bool {
    input.last_applied.own_missing.get(display).is_some_and(|entry| {
        input.screen.pictures.get(display) == Some(&None)
            && input.screen.rotation.is_none()
            && input.screen.color == entry.color
    })
}
fn restored(input: &GroupInput<'_>, display: &DisplayKey) -> bool {
    input.changes.get(display) != Some(&AppliedBackground::Own)
        && !input.last_applied.unfinished.contains(display)
        && input.last_applied.backgrounds.get(display) == Some(&AppliedBackground::Own)
}
fn user_display(input: &GroupInput<'_>, saved: &OwnBackground, display: &DisplayKey) -> bool {
    let Some(picture) = input.screen.pictures.get(display) else {
        return false;
    };
    if !restored(input, display) || input.changes.contains_key(display) {
        return false;
    }
    if input.last_applied.own_missing.contains_key(display) {
        return !fallback(input, display);
    }
    match &saved.rotation {
        Some(WindowsRotation::Spotlight) => picture.is_some(),
        Some(_) => false,
        None => *picture != intended(saved, display),
    }
}
fn user_shared(input: &GroupInput<'_>, saved: &OwnBackground, members: &BTreeSet<DisplayKey>) -> bool {
    members.iter().any(|d| restored(input, d))
        && (input.screen.fit != saved.fit
            || input.screen.color != saved.color
            || input.screen.rotation.as_ref() != normalized(&saved.rotation))
}
/// Preserve the corrected snapshot, then plan a restore against that same basis.
pub fn take_over_group(input: GroupInput<'_>, exists: impl FnMut(&Path) -> bool) -> GroupTakeover {
    take_over_group_with(input, &ConfiguredPictures::default(), exists)
}
/// `take_over_group`, also counting the `configured` pictures as YAW's once a snapshot exists
/// (§5.4); the first snapshot takes the screen as it is.
pub fn take_over_group_with(
    input: GroupInput<'_>,
    configured: &ConfiguredPictures,
    mut exists: impl FnMut(&Path) -> bool,
) -> GroupTakeover {
    let configured = input.saved.map(|_| configured);
    let unchanged = || GroupTakeover {
        snapshot: input.saved.cloned(),
        step: GroupAction::None,
    };
    if input.changes.is_empty()
        || (input.saved.is_none() && input.changes.values().all(|v| *v == AppliedBackground::Own))
    {
        return unchanged();
    }
    let connected: BTreeSet<_> = input
        .screen
        .pictures
        .keys()
        .chain(input.changes.keys())
        .cloned()
        .collect();
    let entering: BTreeSet<_> = input
        .changes
        .iter()
        .filter(|(_, v)| **v == AppliedBackground::Own)
        .map(|(d, _)| d.clone())
        .collect();
    let members: BTreeSet<_> = connected
        .iter()
        .filter(|d| entering.contains(*d) || (restored(&input, d) && !input.changes.contains_key(*d)))
        .cloned()
        .collect();
    let shared_change = input.saved.is_some_and(|s| user_shared(&input, s, &members));
    let user: BTreeSet<_> = connected
        .iter()
        .filter(|d| input.saved.is_some_and(|s| user_display(&input, s, d)))
        .cloned()
        .collect();
    // Special color branches must protect the prior mode before capture can replace it.
    if !entering.is_empty()
        && input.saved.is_some_and(|saved| {
            shared_change
                || (!user.is_empty()
                    && (saved.rotation == Some(WindowsRotation::Spotlight)
                        || saved.pictures.values().all(Option::is_none)))
        })
    {
        return GroupTakeover {
            snapshot: input.saved.cloned(),
            step: GroupAction::Defer,
        };
    }
    let protected = |d: &DisplayKey, picture: &Option<PathBuf>| {
        fallback(&input, d)
            || shows_yaw(picture, input.screen, &input.last_applied.backgrounds, configured)
            || (input.saved.is_some()
                && !entering.is_empty()
                && members.contains(d)
                && restored(&input, d)
                && !user.contains(d)
                && !shared_change)
    };
    let capture_shared = input
        .screen
        .pictures
        .iter()
        .any(|(d, p)| input.last_applied.backgrounds.contains_key(d) && !protected(d, p));
    let shared = input.saved.filter(|_| !capture_shared).unwrap_or(input.screen);
    let mut snapshot = OwnBackground {
        pictures: input.saved.map(|s| s.pictures.clone()).unwrap_or_default(),
        fit: shared.fit,
        color: shared.color,
        rotation: shared.rotation.clone(),
    };
    for (d, p) in &input.screen.pictures {
        if !input.last_applied.unfinished.contains(d) && !protected(d, p) {
            snapshot.pictures.insert(d.clone(), p.clone());
        }
    }
    if entering.is_empty() {
        return GroupTakeover {
            snapshot: Some(snapshot),
            step: GroupAction::None,
        };
    }
    let spotlight = snapshot.rotation == Some(WindowsRotation::Spotlight);
    let intended: BTreeMap<_, _> = members
        .iter()
        .map(|d| (d.clone(), intended(&snapshot, d)))
        .collect();
    let mut cache = BTreeMap::new();
    let mut missing = false;
    if !spotlight {
        for p in intended.values().flatten() {
            missing |= !*cache.entry(p.clone()).or_insert_with(|| exists(p));
        }
    }
    let color_only = spotlight || missing || intended.values().all(Option::is_none);
    if shared_change || (color_only && !user.is_empty()) {
        return GroupTakeover {
            snapshot: input.saved.cloned(),
            step: GroupAction::Defer,
        };
    }
    let affected = if color_only {
        // Spotlight/all-empty need only entering targets; missing pictures require a global group clear.
        let targets = if missing { &connected } else { &entering };
        targets.iter().map(|d| (d.clone(), None)).collect()
    } else {
        intended
            .iter()
            .filter(|(d, _)| {
                !user.contains(*d)
                    && (entering.contains(*d) || input.last_applied.own_missing.contains_key(*d))
            })
            .map(|(d, p)| (d.clone(), p.clone()))
            .collect()
    };
    let fallbacks = if missing && snapshot.rotation.is_none() {
        intended
            .into_iter()
            .filter_map(|(d, p)| p.map(|p| (d, p)))
            .collect()
    } else {
        BTreeMap::new()
    };
    let step = GroupStep {
        affected,
        fit: Some(snapshot.fit),
        color: Some(snapshot.color),
        rotation: snapshot
            .rotation
            .clone()
            .filter(|r| *r != WindowsRotation::Spotlight),
        fallbacks,
    };
    GroupTakeover {
        snapshot: Some(snapshot),
        step: GroupAction::Apply(step),
    }
}
/// Recover connected fallback entries together, preserving fresh user changes.
pub fn recover_group(input: GroupInput<'_>, mut exists: impl FnMut(&Path) -> bool) -> Recovery {
    let entries: BTreeMap<_, _> = input
        .last_applied
        .own_missing
        .iter()
        .filter(|(d, _)| input.screen.pictures.contains_key(*d) && restored(&input, d))
        .collect();
    if entries.is_empty() {
        return Recovery::Nothing;
    }
    let mut cache = BTreeMap::new();
    if entries.values().any(|f| {
        !*cache
            .entry(f.picture.clone())
            .or_insert_with(|| exists(&f.picture))
    }) {
        return Recovery::Nothing;
    }
    let members = entries.keys().map(|d| (*d).clone()).collect();
    if input.saved.is_some_and(|s| user_shared(&input, s, &members)) {
        return Recovery::DropFallbacks;
    }
    let affected: BTreeMap<_, _> = entries
        .iter()
        .filter(|(d, _)| fallback(&input, d))
        .map(|(d, f)| ((*d).clone(), Some(f.picture.clone())))
        .collect();
    if affected.is_empty() {
        Recovery::DropFallbacks
    } else {
        Recovery::Apply(GroupStep {
            affected,
            fit: None,
            color: None,
            rotation: None,
            fallbacks: BTreeMap::new(),
        })
    }
}
