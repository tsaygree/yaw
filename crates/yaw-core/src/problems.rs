//! Problems as state (DESIGN.md §4.5, §6.6): every problem YAW can show, with its English text and
//! the setting it is shown at, and the set of current problems the engine keeps in memory.
//!
//! Each problem comes from one [`Check`], and a check has at most one problem at a time. The engine
//! reports failures with [`Problems::record`] and successes with [`Problems::clear`]. Short-lived
//! failures show only at the [`SHORT_LIVED_LIMIT`]th in a row of the same check; lasting failures and
//! conditions the rules find show at once. [`Problems::take_notifications`] says which problems to
//! notify about, once per appearance. The set is never saved (§8).

use std::num::NonZeroU32;

use crate::appearance::Theme;
use crate::config::{ConfigProblemKind, LoadOutcome, LoadedConfig, SetAsideReason};
use crate::interfaces::{FailureCause, FailureKind, WebpDecoder};
use crate::state::DisplayKey;

/// Short-lived failures of one check show at this many in a row (§4.5).
pub const SHORT_LIVED_LIMIT: u32 = 3;

/// A theme's background settings: the shared ones, or one display's own (M4, §6.7).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct BackgroundSetting {
    /// The theme whose background it is.
    pub theme: Theme,
    /// None for the shared settings; a display's key for its own settings.
    pub display: Option<DisplayKey>,
}

impl BackgroundSetting {
    /// The theme's shared background settings.
    pub fn shared(theme: Theme) -> Self {
        Self { theme, display: None }
    }
}

/// Where a problem is shown (§4.5).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Setting {
    /// The schedule card, at its status line.
    Schedule,
    /// A theme's background settings, at the field the problem concerns.
    Background(BackgroundSetting),
    /// Next to the Start with Windows toggle.
    StartWithWindows,
    /// The notice at the top of the settings window (§4.4).
    Window,
}

/// What a problem comes from. A check has at most one problem at a time; the check's success, or the
/// end of its condition, clears exactly that problem ([`Problems::clear`]). Kinds that share a check
/// are alternatives and replace each other (see [`Problem::check`]).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Check {
    /// Applying the theme (§5.1).
    Theme,
    /// A Wallpaper call while applying this background (§5.2).
    Wallpaper(BackgroundSetting),
    /// Scanning this background's picture folder (§6.3).
    Folder(BackgroundSetting),
    /// Applying this background's single picture, or the pictures its slideshow skipped.
    Picture(BackgroundSetting),
    /// This background's HDR (.jxr) pictures on Windows before 11 24H2.
    Hdr(BackgroundSetting),
    /// This background's WebP pictures while Windows' WebP decoder doesn't work.
    Webp(BackgroundSetting),
    /// Restoring the user's own background in this theme's "Don't change" period (§5.4).
    /// Clear it when that period ends.
    OwnBackground(BackgroundSetting),
    /// Registering YAW to start with Windows.
    StartWithWindows,
    /// Reading config.json (§4.4).
    ConfigFile,
    /// One value of config.json, by the JSON pointer that config::ConfigProblem gives it.
    ConfigValue(String),
    /// Reading state.json (§4.4).
    StateFile,
    /// Rebuilding the engine after an internal error.
    Recovery,
    /// Accessing and persisting the engine's files.
    Storage,
}

/// A problem YAW shows, with the plain values its text needs (DESIGN.md §6.6 lists every text).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Problem {
    /// The theme switch failed.
    ThemeNotApplied,
    /// Windows didn't accept the background.
    WallpaperNotApplied(BackgroundSetting),
    /// The picture folder doesn't exist.
    FolderMissing(BackgroundSetting),
    /// The picture folder can't be read.
    FolderUnreadable(BackgroundSetting),
    /// The picture folder has no picture YAW can show.
    FolderEmpty(BackgroundSetting),
    /// The single picture doesn't exist.
    PictureMissing(BackgroundSetting),
    /// Windows can't show the single picture.
    PictureNotApplied(BackgroundSetting),
    /// The slideshow skipped this many pictures that Windows couldn't apply.
    PicturesSkipped(BackgroundSetting, NonZeroU32),
    /// This many HDR pictures need Windows 11 24H2.
    HdrNeedsNewerWindows(BackgroundSetting, NonZeroU32),
    /// This many WebP pictures need Windows' WebP decoder, which isn't installed.
    WebpDecoderMissing(BackgroundSetting, NonZeroU32),
    /// This many WebP pictures can't be shown because Windows' WebP decoder fails to start.
    WebpDecoderFailsToStart(BackgroundSetting, NonZeroU32),
    /// The restored background had Windows Spotlight on, which only Settings can turn back on.
    SpotlightWasOn(BackgroundSetting),
    /// A saved picture of the user's own background is gone; the saved color shows instead.
    OwnPictureMissing(BackgroundSetting),
    /// Registering YAW to start with Windows failed.
    StartWithWindowsFailed,
    /// A config.json value is invalid and its default is used; holds the value's JSON pointer.
    InvalidValue(String),
    /// config.json gives Light and Dark the same start time; the default schedule is used.
    SameStartTimes,
    /// config.json starts Dark before Light in the day; the default schedule is used.
    DarkBeforeLight,
    /// config.json couldn't be read and was set aside.
    ConfigUnreadable,
    /// config.json comes from a newer YAW and was set aside.
    ConfigFromNewerYaw,
    /// state.json was missing or unreadable, so the runtime state was reset.
    StateReset,
    /// The shell rebuilt the engine after an internal error.
    InternalErrorRecovered,
    /// A file operation or serialization failed; pending work is retried.
    FilesNotAccessible,
}

/// A button shown with a problem.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    /// Opens Windows' background settings; the shell knows how (§5.4).
    OpenBackgroundSettings,
}

impl Action {
    /// The button's English label.
    pub fn label(&self) -> &'static str {
        match self {
            Self::OpenBackgroundSettings => "Open Settings",
        }
    }
}

impl Problem {
    /// The check this problem comes from. Kinds of one check are alternatives: a folder is missing,
    /// unreadable or empty; a single picture is missing or can't be shown, or a slideshow skipped
    /// pictures; Windows' WebP decoder is missing or fails to start; Spotlight and a missing own
    /// picture share the own-background check, because with Spotlight on no picture is restored (§5.4).
    /// SameStartTimes, DarkBeforeLight and an invalid `/schedule` share the `/schedule` value check.
    pub fn check(&self) -> Check {
        match self {
            Self::ThemeNotApplied => Check::Theme,
            Self::WallpaperNotApplied(at) => Check::Wallpaper(at.clone()),
            Self::FolderMissing(at) | Self::FolderUnreadable(at) | Self::FolderEmpty(at) => {
                Check::Folder(at.clone())
            }
            Self::PictureMissing(at) | Self::PictureNotApplied(at) | Self::PicturesSkipped(at, _) => {
                Check::Picture(at.clone())
            }
            Self::HdrNeedsNewerWindows(at, _) => Check::Hdr(at.clone()),
            Self::WebpDecoderMissing(at, _) | Self::WebpDecoderFailsToStart(at, _) => Check::Webp(at.clone()),
            Self::SpotlightWasOn(at) | Self::OwnPictureMissing(at) => Check::OwnBackground(at.clone()),
            Self::StartWithWindowsFailed => Check::StartWithWindows,
            Self::InvalidValue(pointer) => Check::ConfigValue(pointer.clone()),
            Self::SameStartTimes | Self::DarkBeforeLight => Check::ConfigValue("/schedule".into()),
            Self::ConfigUnreadable | Self::ConfigFromNewerYaw => Check::ConfigFile,
            Self::StateReset => Check::StateFile,
            Self::InternalErrorRecovered => Check::Recovery,
            Self::FilesNotAccessible => Check::Storage,
        }
    }

    /// Where the problem is shown. An invalid config value is placed by its pointer: `/schedule` and
    /// below at the schedule, `/startWithWindows` at its toggle, `/light` and `/dark` and below at that
    /// theme's shared background, anything else (such as `/recentColors/2`) in the window notice.
    /// Prefixes match whole path segments, so `/lightX` is not Light.
    pub fn setting(&self) -> Setting {
        match self {
            Self::ThemeNotApplied | Self::SameStartTimes | Self::DarkBeforeLight => Setting::Schedule,
            Self::WallpaperNotApplied(at)
            | Self::FolderMissing(at)
            | Self::FolderUnreadable(at)
            | Self::FolderEmpty(at)
            | Self::PictureMissing(at)
            | Self::PictureNotApplied(at)
            | Self::PicturesSkipped(at, _)
            | Self::HdrNeedsNewerWindows(at, _)
            | Self::WebpDecoderMissing(at, _)
            | Self::WebpDecoderFailsToStart(at, _)
            | Self::SpotlightWasOn(at)
            | Self::OwnPictureMissing(at) => Setting::Background(at.clone()),
            Self::StartWithWindowsFailed => Setting::StartWithWindows,
            Self::InvalidValue(pointer) => {
                let under = |root: &str| {
                    pointer == root
                        || pointer
                            .strip_prefix(root)
                            .is_some_and(|tail| tail.starts_with('/'))
                };
                if under("/schedule") {
                    Setting::Schedule
                } else if pointer == "/startWithWindows" {
                    Setting::StartWithWindows
                } else if under("/light") {
                    Setting::Background(BackgroundSetting::shared(Theme::Light))
                } else if under("/dark") {
                    Setting::Background(BackgroundSetting::shared(Theme::Dark))
                } else if let Some(at) = display_setting(pointer) {
                    Setting::Background(at)
                } else {
                    Setting::Window
                }
            }
            Self::ConfigUnreadable
            | Self::ConfigFromNewerYaw
            | Self::StateReset
            | Self::InternalErrorRecovered
            | Self::FilesNotAccessible => Setting::Window,
        }
    }

    /// The English text, written once here and shown by the tray and the window (§4.5).
    pub fn text(&self) -> String {
        match self {
            Self::FilesNotAccessible => r"YAW can't read or save its files in %LocalAppData%\Yaw. It keeps trying.".into(),
            Self::InternalErrorRecovered => "YAW hit an internal error and recovered.".into(),
            Self::ThemeNotApplied => "Couldn't switch the theme. YAW will try again at the next check.".into(),
            Self::WallpaperNotApplied(_) => "Couldn't change the background. YAW keeps trying.".into(),
            Self::FolderMissing(_) => "This folder doesn't exist. The current background stays.".into(),
            Self::FolderUnreadable(_) => "YAW can't read this folder. The current background stays.".into(),
            Self::FolderEmpty(_) => "This folder has no pictures YAW can show. The current background stays.".into(),
            Self::PictureMissing(_) => "This picture doesn't exist. The current background stays.".into(),
            Self::PictureNotApplied(_) => "Windows can't show this picture. The current background stays.".into(),
            Self::PicturesSkipped(_, n) if n.get() == 1 => "1 picture skipped".into(),
            Self::PicturesSkipped(_, n) => format!("{n} pictures skipped"),
            Self::HdrNeedsNewerWindows(_, n) if n.get() == 1 => "1 HDR picture needs Windows 11 24H2".into(),
            Self::HdrNeedsNewerWindows(_, n) => format!("{n} HDR pictures need Windows 11 24H2"),
            Self::WebpDecoderMissing(_, n) if n.get() == 1 => "1 WebP picture needs Windows' WebP decoder. Install WebP Image Extensions from the Microsoft Store.".into(),
            Self::WebpDecoderMissing(_, n) => format!("{n} WebP pictures need Windows' WebP decoder. Install WebP Image Extensions from the Microsoft Store."),
            Self::WebpDecoderFailsToStart(_, n) if n.get() == 1 => "1 WebP picture can't be shown because Windows' WebP decoder doesn't start. Update or reinstall WebP Image Extensions from the Microsoft Store.".into(),
            Self::WebpDecoderFailsToStart(_, n) => format!("{n} WebP pictures can't be shown because Windows' WebP decoder doesn't start. Update or reinstall WebP Image Extensions from the Microsoft Store."),
            Self::SpotlightWasOn(_) => "Windows spotlight was on. Turn it back on in Settings.".into(),
            Self::OwnPictureMissing(_) => "Your own background picture no longer exists, so YAW shows your saved color.".into(),
            Self::StartWithWindowsFailed => "YAW couldn't change whether it starts with Windows.".into(),
            Self::InvalidValue(pointer) => format!("The value at {pointer} in config.json isn't valid, so YAW uses its default."),
            Self::SameStartTimes => "In config.json, Light and Dark start at the same time, so YAW uses 07:00 and 19:00.".into(),
            Self::DarkBeforeLight => "In config.json, Dark starts before Light, so YAW uses 07:00 and 19:00.".into(),
            Self::ConfigUnreadable => r"YAW couldn't read its settings and started with the defaults. The old file is %LocalAppData%\Yaw\config.broken.json.".into(),
            Self::ConfigFromNewerYaw => r"These settings come from a newer version of YAW, so YAW started with the defaults. The old file is %LocalAppData%\Yaw\config.broken.json.".into(),
            Self::StateReset => "YAW couldn't read its saved state, so slideshows start over and any pause or manual switch has ended. Your settings are unchanged.".into(),
        }
    }

    /// The button shown with the problem: Open Settings for SpotlightWasOn, otherwise none.
    pub fn action(&self) -> Option<Action> {
        match self {
            Self::SpotlightWasOn(_) => Some(Action::OpenBackgroundSettings),
            _ => None,
        }
    }

    /// The problem for a failed folder scan: NotFound means missing, any other cause unreadable.
    pub fn folder_failure(at: BackgroundSetting, cause: FailureCause) -> Self {
        match cause {
            FailureCause::NotFound => Self::FolderMissing(at),
            _ => Self::FolderUnreadable(at),
        }
    }

    /// The problem for a failed single picture: NotFound means missing, any other cause not applied.
    pub fn picture_failure(at: BackgroundSetting, cause: FailureCause) -> Self {
        match cause {
            FailureCause::NotFound => Self::PictureMissing(at),
            _ => Self::PictureNotApplied(at),
        }
    }

    /// The problem for WebP pictures left out while the decoder is in this state: none when it works.
    pub fn webp_decoder(at: BackgroundSetting, decoder: WebpDecoder, count: NonZeroU32) -> Option<Self> {
        match decoder {
            WebpDecoder::Works => None,
            WebpDecoder::Missing => Some(Self::WebpDecoderMissing(at, count)),
            WebpDecoder::FailsToStart => Some(Self::WebpDecoderFailsToStart(at, count)),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    check: Check,
    failures: u32,
    shown: Option<Problem>,
    pending: bool,
}

/// The tray's count words: "1 problem", "{n} problems", or None for no problems (DESIGN.md §9.4).
pub fn count_text(count: usize) -> Option<String> {
    match count {
        0 => None,
        1 => Some("1 problem".into()),
        n => Some(format!("{n} problems")),
    }
}

/// The current problems, kept in memory by the engine and never saved (§4.5, §8).
///
/// Problems are listed in the order their checks started failing: a check's place is set by its
/// first failure after a clear, even a short-lived one that isn't shown yet, and a later replacement
/// keeps that place.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Problems {
    entries: Vec<Entry>,
}

impl Problems {
    /// Records one failure of the problem's check.
    ///
    /// The problem shows at once when `kind` is Lasting, and for ShortLived failures at the
    /// [`SHORT_LIVED_LIMIT`]th failure since the check last cleared. Once shown it stays until the check
    /// is cleared: a later failure of the same check, of either kind, replaces it (a new text or count)
    /// without notifying again. Conditions the rules find (an empty folder, skipped, HDR or WebP pictures,
    /// Spotlight, a missing own picture, a state reset) are recorded as Lasting.
    pub fn record(&mut self, problem: Problem, kind: FailureKind) {
        let check = problem.check();
        if let Some(entry) = self.entries.iter_mut().find(|entry| entry.check == check) {
            Self::record_entry(entry, problem, kind);
        } else {
            let mut entry = Entry {
                check,
                failures: 0,
                shown: None,
                pending: false,
            };
            Self::record_entry(&mut entry, problem, kind);
            self.entries.push(entry);
        }
    }

    fn record_entry(entry: &mut Entry, problem: Problem, kind: FailureKind) {
        entry.failures = entry.failures.saturating_add(1);
        if kind == FailureKind::Lasting || entry.failures >= SHORT_LIVED_LIMIT || entry.shown.is_some() {
            if entry.shown.is_none() {
                entry.pending = true;
            }
            entry.shown = Some(problem);
        }
    }

    /// Clears exactly this check: its problem, its failures in a row and a notification not yet taken.
    ///
    /// Call it when the check succeeds or its condition ends, for example with `Check::OwnBackground`
    /// when a "Don't change" period ends. Every other check, including one still counting short-lived
    /// failures, is untouched; a check with nothing recorded changes nothing.
    pub fn clear(&mut self, check: &Check) {
        self.entries.retain(|entry| &entry.check != check);
    }

    /// Updates the config.json problems after a load (§4.4).
    ///
    /// The value problems are replaced by this load's: a value no longer reported clears, even one
    /// still counting short-lived failures. An already shown value still reported stays without
    /// notifying again. All reported values are recorded as Lasting in the loader's order, so a
    /// retained value not yet shown appears at once and can notify. Then the file notice: Loaded
    /// and FirstRun clear it; a set-aside file records ConfigUnreadable or ConfigFromNewerYaw.
    /// Other checks are untouched.
    pub fn config_loaded(&mut self, loaded: &LoadedConfig) {
        let values: Vec<_> = loaded
            .problems
            .iter()
            .map(|problem| match problem.kind {
                ConfigProblemKind::Invalid => Problem::InvalidValue(problem.pointer.clone()),
                ConfigProblemKind::SameStartTimes => Problem::SameStartTimes,
                ConfigProblemKind::DarkBeforeLight => Problem::DarkBeforeLight,
            })
            .collect();
        self.entries.retain(|entry| {
            !matches!(entry.check, Check::ConfigValue(_))
                || values.iter().any(|problem| problem.check() == entry.check)
        });
        for problem in values {
            self.record(problem, FailureKind::Lasting);
        }
        match loaded.outcome {
            LoadOutcome::Loaded | LoadOutcome::FirstRun => self.clear(&Check::ConfigFile),
            LoadOutcome::SetAside(SetAsideReason::Unreadable) => {
                self.record(Problem::ConfigUnreadable, FailureKind::Lasting)
            }
            LoadOutcome::SetAside(SetAsideReason::Newer { .. }) => {
                self.record(Problem::ConfigFromNewerYaw, FailureKind::Lasting)
            }
        }
    }

    /// The problems shown now, in the order described on [`Problems`].
    pub fn current(&self) -> impl Iterator<Item = &Problem> {
        self.entries.iter().filter_map(|entry| entry.shown.as_ref())
    }

    /// How many problems are shown.
    pub fn len(&self) -> usize {
        self.current().count()
    }

    /// Whether no problem is shown.
    pub fn is_empty(&self) -> bool {
        self.current().next().is_none()
    }

    /// The tray's count text: "1 problem", "{n} problems", or None with no problems (§9.4).
    pub fn summary(&self) -> Option<String> {
        count_text(self.len())
    }

    /// The problems to notify about now, each once per appearance (§4.5).
    ///
    /// Returns the problems that appeared since the last call and are still shown, with their latest
    /// text, in list order. A replacement doesn't make a problem new; one that clears and comes back is
    /// new again. With `window_open` it returns nothing and drops the pending ones, because the window
    /// shows them. The engine calls it after each message.
    pub fn take_notifications(&mut self, window_open: bool) -> Vec<Problem> {
        let mut notifications = Vec::new();
        for entry in &mut self.entries {
            if entry.pending
                && let Some(problem) = &entry.shown
            {
                if !window_open {
                    notifications.push(problem.clone());
                }
                entry.pending = false;
            }
        }
        notifications
    }
}

/// The own background setting a `/displays/<key>/light` or `/displays/<key>/dark` pointer (or one below either)
/// names; the key segment is unescaped as RFC 6901 says.
fn display_setting(pointer: &str) -> Option<BackgroundSetting> {
    let rest = pointer.strip_prefix("/displays/")?;
    let mut segments = rest.splitn(3, '/');
    let key = segments.next().filter(|key| !key.is_empty())?;
    let theme = match segments.next()? {
        "light" => Theme::Light,
        "dark" => Theme::Dark,
        _ => return None,
    };
    Some(BackgroundSetting {
        theme,
        display: Some(crate::state::DisplayKey(
            key.replace("~1", "/").replace("~0", "~"),
        )),
    })
}
