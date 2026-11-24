//! Runtime state and pure state.json v1 load/write decisions (DESIGN.md §7).

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::appearance::{Color, Fit, Theme};

/// The supported runtime-state file version (DESIGN.md §7).
pub const STATE_VERSION: u32 = 1;

/// Persisted runtime state, independent of settings (DESIGN.md §7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct State {
    /// Positions and remaining shuffle rounds (§6.3).
    pub slideshows: Slideshows,
    /// Manual theme override, which may coexist with a pause (§6.4).
    pub manual_switch: Option<ManualSwitch>,
    /// The rule freezing automatic changes (§6.4).
    pub pause: Option<Pause>,
    /// Background saved before YAW took over (§5.4).
    pub own_background: Option<OwnBackground>,
    /// Values used to decide whether another application is needed (§6.2).
    pub last_applied: LastApplied,
}

/// Opaque display identity; production uses a one-way monitor-path hash (§7, §8).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(transparent)]
#[ts(type = "string")]
pub struct DisplayKey(pub String);

/// Shared and display-specific slideshow positions (§6.3, §6.7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Slideshows {
    /// Positions used by shared slideshows.
    pub shared: SlideshowSet,
    /// Positions keyed by opaque display identity.
    pub displays: BTreeMap<DisplayKey, SlideshowSet>,
}

/// Both themes' slideshow positions (§6.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SlideshowSet {
    /// Positions retained for the light theme.
    pub light: ThemeSlideshows,
    /// Positions retained for the dark theme.
    pub dark: ThemeSlideshows,
}

/// Picture and color positions retained independently for a theme (§6.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ThemeSlideshows {
    /// Picture values and their remaining round.
    pub picture: SlideshowState<PathBuf>,
    /// Color values and their remaining round.
    pub color: SlideshowState<Color>,
}

/// A position identified by item value and an ordered remaining shuffle bag (§6.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SlideshowState<T> {
    /// Item most recently shown, if any.
    pub current: Option<Shown<T>>,
    /// Remaining items in the round, in their intended order.
    pub bag: Vec<T>,
}

impl<T> Default for SlideshowState<T> {
    fn default() -> Self {
        Self {
            current: None,
            bag: Vec::new(),
        }
    }
}

/// An item and the absolute instant at which it was shown (§6.3, §7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Shown<T> {
    /// The item value, rather than its index.
    pub item: T,
    /// Absolute instant, serialized in UTC.
    pub at: Timestamp,
}

/// Manual override anchored to the next scheduled switch after `since` (§6.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManualSwitch {
    /// Theme chosen by the user.
    pub theme: Theme,
    /// Rule anchor; the rules recalculate the next switch from this instant.
    pub since: Timestamp,
}

/// Pause end rules, evaluated later by the rules layer (§6.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Pause {
    /// Pause until an absolute end instant.
    Timed {
        /// The absolute instant at which this pause ends.
        until: Timestamp,
    },
    /// Pause until the first scheduled switch after an anchor instant.
    NextSwitch {
        /// Rule anchor, rather than a cached end time.
        since: Timestamp,
    },
    /// Pause until the user explicitly resumes.
    UntilResumed,
}

/// Snapshot restored during a Don't change period (§5.4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OwnBackground {
    /// Per-display picture; None means that display has no picture.
    pub pictures: BTreeMap<DisplayKey, Option<PathBuf>>,
    /// Windows' shared picture fit.
    pub fit: Fit,
    /// Windows' shared background color.
    pub color: Color,
    /// Windows' own rotation, if active when the snapshot was taken.
    pub rotation: Option<WindowsRotation>,
}

/// Windows' own background rotation snapshot, distinct from YAW slideshows (§5.4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum WindowsRotation {
    /// Windows' built-in slideshow of one item, normally a folder.
    Slideshow {
        /// Folder used by Windows.
        folder: PathBuf,
        /// Windows' rotation interval in milliseconds.
        interval_ms: u32,
        /// Whether Windows shuffles pictures.
        shuffle: bool,
    },
    /// Windows' built-in slideshow of individually chosen pictures.
    Pictures {
        /// Parsing names in Windows' order.
        pictures: Vec<PathBuf>,
        /// Rotation interval in milliseconds.
        interval_ms: u32,
        /// Whether Windows shuffles pictures.
        shuffle: bool,
    },
    /// Windows Spotlight was active.
    Spotlight,
}

/// Values last applied by YAW, used instead of inspecting the screen (§6.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct LastApplied {
    /// Last successfully applied theme, if any.
    pub theme: Option<Theme>,
    /// Last applied background for each display.
    pub backgrounds: BTreeMap<DisplayKey, AppliedBackground>,
    /// Displays whose prepared background change has not completed.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub unfinished: BTreeSet<DisplayKey>,
    /// Own pictures temporarily replaced with their saved color.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub own_missing: BTreeMap<DisplayKey, OwnFallback>,
}

/// Missing own picture and the exact color restored in its place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OwnFallback {
    /// Saved picture to look for again.
    pub picture: PathBuf,
    /// Color the display must still show before recovery.
    pub color: Color,
}

/// Background last applied to a display (§6.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum AppliedBackground {
    /// A picture with its fit and empty-space color.
    Picture {
        /// Picture applied to the display.
        path: PathBuf,
        /// Applied picture fit.
        fit: Fit,
        /// Applied empty-space color.
        fill: Color,
    },
    /// A solid background color.
    Color {
        /// Applied color value.
        value: Color,
    },
    /// The own-background snapshot was restored; it is not duplicated here (§5.4).
    Own,
}

/// Typed reason for a runtime reset; presentation belongs to the caller (§4.5, §7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StateNotice {
    /// No state file was supplied.
    Missing,
    /// The file could not be read as supported state v1.
    Unreadable,
}

/// Loaded or fully reset state, with an optional notice (§7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoadedState {
    /// Complete runtime state for the caller to use and persist.
    pub state: State,
    /// Reset reason, absent after loading valid saved state.
    pub notice: Option<StateNotice>,
}

#[derive(Deserialize)]
struct StateFile {
    version: u32,
    #[serde(flatten)]
    state: State,
}

#[derive(Serialize)]
struct StateFileRef<'a> {
    version: u32,
    #[serde(flatten)]
    state: &'a State,
}

impl State {
    /// Parse state v1 or reset it completely with a typed notice (§7).
    /// Missing optional fields become None; required fields and versions stay strict.
    pub fn load(file: Option<&[u8]>) -> LoadedState {
        let notice = match file {
            None => StateNotice::Missing,
            Some(bytes) => {
                if let Ok(file) = serde_json::from_slice::<StateFile>(bytes)
                    && file.version == STATE_VERSION
                {
                    return LoadedState {
                        state: file.state,
                        notice: None,
                    };
                }
                StateNotice::Unreadable
            }
        };
        LoadedState {
            state: Self::default(),
            notice: Some(notice),
        }
    }

    /// Write pretty state v1 JSON with version first and absolute UTC times (§7).
    /// Serialization errors, including non-UTF-8 paths, are returned unchanged.
    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(&StateFileRef {
            version: STATE_VERSION,
            state: self,
        })
    }
}
