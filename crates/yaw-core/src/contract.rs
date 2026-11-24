//! The window's path-free commands and read-only presentation model.

use crate::appearance::{Color, Fit, Theme};
use crate::config::{self, Background, Config, Interval, Mode, Schedule, Source, Spread, TimeOfDay};
use crate::engine::{Capabilities, Message};
use crate::manual_control::{Action, PauseKind};
use crate::problems::{self, Problem, Setting};
use crate::state::DisplayKey;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use ts_rs::TS;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Command {
    GetSnapshot,
    SetSchedule {
        light_start: TimeOfDay,
        dark_start: TimeOfDay,
    },
    SetBackground {
        target: Target,
        theme: Theme,
        settings: BackgroundSettings,
    },
    ChoosePicture {
        target: Target,
        theme: Theme,
    },
    ChooseFolder {
        target: Target,
        theme: Theme,
    },
    SwitchNow {
        theme: Theme,
    },
    BackToSchedule,
    NextBackground,
    Pause {
        kind: PauseKind,
    },
    Resume,
    SetStartWithWindows {
        on: bool,
    },
    ResetAll,
    CopyDetails,
    OpenBackgroundSettings,
    AddRecentColor {
        color: Color,
    },
    CustomizeDisplay {
        key: DisplayKey,
        theme: Theme,
    },
    UseSharedSettings {
        key: DisplayKey,
        theme: Theme,
    },
    UndoUseSharedSettings {
        key: DisplayKey,
        theme: Theme,
    },
    SetSpread {
        theme: Theme,
        slideshow: SlideshowKind,
        spread: Spread,
    },
    IdentifyDisplays,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Target {
    Shared,
    Display { key: DisplayKey },
}

/// Which shared slideshow a `setSpread` changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum SlideshowKind {
    Picture,
    Color,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundSettings {
    pub source: Source,
    pub mode: Mode,
    pub picture: PictureSettings,
    pub picture_slideshow: PictureSlideshowSettings,
    pub color: config::SingleColor,
    pub color_slideshow: config::ColorSlideshow,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PictureSettings {
    pub fit: Fit,
    pub fill: Color,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PictureSlideshowSettings {
    pub include_subfolders: bool,
    pub interval_minutes: Interval,
    pub shuffle: bool,
    pub fit: Fit,
    pub fill: Color,
}

/// A request interpreted by the shell, with paths supplied only by native dialogs.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)]
pub enum Request {
    Snapshot,
    Engine(Message),
    ChoosePicture(Theme),
    ChooseFolder(Theme),
    ChooseDisplayPicture(DisplayKey, Theme),
    ChooseDisplayFolder(DisplayKey, Theme),
    IdentifyDisplays,
    CopyDetails,
    OpenBackgroundSettings,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Chosen {
    Picture(PathBuf),
    Folder(PathBuf),
}

fn background_mut(config: &mut Config, theme: Theme) -> &mut Background {
    match theme {
        Theme::Light => &mut config.light.background,
        Theme::Dark => &mut config.dark.background,
    }
}

fn own_mut<'a>(config: &'a mut Config, key: &DisplayKey, theme: Theme) -> Option<&'a mut Background> {
    let display = config.displays.get_mut(key)?;
    let own = match theme {
        Theme::Light => display.light.as_mut(),
        Theme::Dark => display.dark.as_mut(),
    };
    own.map(|own| &mut own.background)
}

fn has_own(config: &Config, key: &DisplayKey, theme: Theme) -> bool {
    config.displays.get(key).is_some_and(|display| match theme {
        Theme::Light => display.light.is_some(),
        Theme::Dark => display.dark.is_some(),
    })
}

fn set_background(bg: &mut Background, settings: BackgroundSettings) {
    bg.source = settings.source;
    bg.mode = settings.mode;
    bg.picture.fit = settings.picture.fit;
    bg.picture.fill = settings.picture.fill;
    bg.picture_slideshow.include_subfolders = settings.picture_slideshow.include_subfolders;
    bg.picture_slideshow.interval_minutes = settings.picture_slideshow.interval_minutes;
    bg.picture_slideshow.shuffle = settings.picture_slideshow.shuffle;
    bg.picture_slideshow.fit = settings.picture_slideshow.fit;
    bg.picture_slideshow.fill = settings.picture_slideshow.fill;
    bg.color = settings.color;
    bg.color_slideshow = settings.color_slideshow;
}

/// Route a validated command without accessing any platform interface.
pub fn request(command: Command, config: &Config) -> Request {
    let mut updated = config.clone();
    match command {
        Command::GetSnapshot => return Request::Snapshot,
        Command::ChoosePicture { target, theme } => {
            return match target {
                Target::Shared => Request::ChoosePicture(theme),
                Target::Display { key } if has_own(config, &key, theme) => {
                    Request::ChooseDisplayPicture(key, theme)
                }
                Target::Display { .. } => Request::Snapshot,
            };
        }
        Command::ChooseFolder { target, theme } => {
            return match target {
                Target::Shared => Request::ChooseFolder(theme),
                Target::Display { key } if has_own(config, &key, theme) => {
                    Request::ChooseDisplayFolder(key, theme)
                }
                Target::Display { .. } => Request::Snapshot,
            };
        }
        Command::IdentifyDisplays => return Request::IdentifyDisplays,
        Command::CustomizeDisplay { key, theme } => {
            return Request::Engine(Message::CustomizeDisplay(key, theme));
        }
        Command::UseSharedSettings { key, theme } => {
            return Request::Engine(Message::UseSharedSettings(key, theme));
        }
        Command::UndoUseSharedSettings { key, theme } => {
            return Request::Engine(Message::UndoUseSharedSettings(key, theme));
        }
        Command::SetSpread {
            theme,
            slideshow,
            spread,
        } => {
            let settings = match theme {
                Theme::Light => &mut updated.light.spread,
                Theme::Dark => &mut updated.dark.spread,
            };
            match slideshow {
                SlideshowKind::Picture => settings.picture_slideshow = spread,
                SlideshowKind::Color => settings.color_slideshow = spread,
            }
        }
        Command::CopyDetails => return Request::CopyDetails,
        Command::OpenBackgroundSettings => return Request::OpenBackgroundSettings,
        Command::SwitchNow { theme } => return Request::Engine(Message::Control(Action::SwitchNow(theme))),
        Command::BackToSchedule => return Request::Engine(Message::Control(Action::BackToSchedule)),
        Command::Pause { kind } => return Request::Engine(Message::Control(Action::Pause(kind))),
        Command::Resume => return Request::Engine(Message::Control(Action::Resume)),
        Command::NextBackground => return Request::Engine(Message::NextBackground),
        Command::SetSchedule {
            light_start,
            dark_start,
        } => {
            let schedule = Schedule {
                light_start,
                dark_start,
            };
            if !schedule.light_first() {
                return Request::Snapshot;
            }
            updated.schedule = schedule;
        }
        Command::SetStartWithWindows { on } => updated.start_with_windows = on,
        Command::ResetAll => {
            updated.schedule = Schedule::default();
            updated.light = config::ThemeSettings::defaults(Theme::Light);
            updated.dark = config::ThemeSettings::defaults(Theme::Dark);
            updated.displays.clear();
        }
        Command::SetBackground {
            target,
            theme,
            settings,
        } => {
            let bg = match target {
                Target::Shared => background_mut(&mut updated, theme),
                Target::Display { key } => match own_mut(&mut updated, &key, theme) {
                    Some(bg) => bg,
                    None => return Request::Snapshot,
                },
            };
            set_background(bg, settings);
        }
        Command::AddRecentColor { color } => {
            updated.recent_colors = std::iter::once(color)
                .chain(config.recent_colors.iter().copied().filter(|old| *old != color))
                .take(8)
                .collect();
        }
    }
    Request::Engine(Message::Settings(updated))
}

/// Incorporate one native dialog result without changing the selected source or mode.
pub fn chosen(config: &Config, theme: Theme, chosen: Chosen) -> Message {
    let mut updated = config.clone();
    let bg = background_mut(&mut updated, theme);
    match chosen {
        Chosen::Picture(path) => bg.picture.path = Some(path),
        Chosen::Folder(path) => bg.picture_slideshow.folder = Some(path),
    }
    Message::Settings(updated)
}

/// Incorporate a native dialog result into a display's own settings of `theme`; without own settings for
/// `theme` the configuration is returned unchanged.
pub fn display_chosen(config: &Config, key: &DisplayKey, theme: Theme, chosen: Chosen) -> Config {
    let mut updated = config.clone();
    if let Some(bg) = own_mut(&mut updated, key, theme) {
        match chosen {
            Chosen::Picture(path) => bg.picture.path = Some(path),
            Chosen::Folder(path) => bg.picture_slideshow.folder = Some(path),
        }
    }
    updated
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub version: String,
    pub time: TimeOfDay,
    pub config: Config,
    pub status: Status,
    pub light: ThemeView,
    pub dark: ThemeView,
    pub displays: Vec<DisplayView>,
    pub problems: Vec<ProblemView>,
    pub capabilities: Capabilities,
    /// Shell-issued strictly increasing hand-out identity, at most 2^53-1; direct engine reads use 0.
    #[ts(type = "number")]
    pub revision: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub theme: Theme,
    pub manual: bool,
    pub paused: bool,
    pub text: String,
    pub tray: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ThemeView {
    pub current: Current,
    pub pictures: Option<PictureCount>,
}

/// A listed display (DESIGN.md §9.5): its number, its name, whether it is connected, its size while it is
/// connected, and what it shows in each theme.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DisplayView {
    pub key: DisplayKey,
    pub number: u32,
    pub name: Option<String>,
    pub connected: bool,
    pub size: Option<DisplaySize>,
    pub light: DisplayThemeView,
    pub dark: DisplayThemeView,
}

/// A connected display's size in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DisplaySize {
    pub width: u32,
    pub height: u32,
}

/// What a listed display shows in one theme, and its own picture slideshow's count.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DisplayThemeView {
    pub current: Current,
    pub pictures: Option<PictureCount>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PictureCount {
    pub pictures: u32,
    pub hdr: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Current {
    Own,
    Picture { path: PathBuf, fit: Fit, fill: Color },
    Color { value: Color },
    Nothing,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ProblemView {
    pub kind: ProblemKind,
    pub text: String,
    pub at: ProblemPlace,
    pub action: Option<ProblemAction>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum ProblemKind {
    ThemeNotApplied,
    WallpaperNotApplied,
    FolderMissing,
    FolderUnreadable,
    FolderEmpty,
    PictureMissing,
    PictureNotApplied,
    PicturesSkipped,
    HdrNeedsNewerWindows,
    WebpDecoderMissing,
    WebpDecoderFailsToStart,
    SpotlightWasOn,
    OwnPictureMissing,
    StartWithWindowsFailed,
    InvalidValue,
    SameStartTimes,
    DarkBeforeLight,
    ConfigUnreadable,
    ConfigFromNewerYaw,
    StateReset,
    InternalErrorRecovered,
    FilesNotAccessible,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum ProblemPlace {
    Schedule,
    Background { theme: Theme, display: Option<String> },
    StartWithWindows,
    Window,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ProblemAction {
    pub kind: ProblemActionKind,
    pub label: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum ProblemActionKind {
    OpenBackgroundSettings,
}

impl From<&Problem> for ProblemView {
    fn from(problem: &Problem) -> Self {
        let kind = match problem {
            Problem::ThemeNotApplied => ProblemKind::ThemeNotApplied,
            Problem::WallpaperNotApplied(_) => ProblemKind::WallpaperNotApplied,
            Problem::FolderMissing(_) => ProblemKind::FolderMissing,
            Problem::FolderUnreadable(_) => ProblemKind::FolderUnreadable,
            Problem::FolderEmpty(_) => ProblemKind::FolderEmpty,
            Problem::PictureMissing(_) => ProblemKind::PictureMissing,
            Problem::PictureNotApplied(_) => ProblemKind::PictureNotApplied,
            Problem::PicturesSkipped(..) => ProblemKind::PicturesSkipped,
            Problem::HdrNeedsNewerWindows(..) => ProblemKind::HdrNeedsNewerWindows,
            Problem::WebpDecoderMissing(..) => ProblemKind::WebpDecoderMissing,
            Problem::WebpDecoderFailsToStart(..) => ProblemKind::WebpDecoderFailsToStart,
            Problem::SpotlightWasOn(_) => ProblemKind::SpotlightWasOn,
            Problem::OwnPictureMissing(_) => ProblemKind::OwnPictureMissing,
            Problem::StartWithWindowsFailed => ProblemKind::StartWithWindowsFailed,
            Problem::InvalidValue(_) => ProblemKind::InvalidValue,
            Problem::SameStartTimes => ProblemKind::SameStartTimes,
            Problem::DarkBeforeLight => ProblemKind::DarkBeforeLight,
            Problem::ConfigUnreadable => ProblemKind::ConfigUnreadable,
            Problem::ConfigFromNewerYaw => ProblemKind::ConfigFromNewerYaw,
            Problem::StateReset => ProblemKind::StateReset,
            Problem::InternalErrorRecovered => ProblemKind::InternalErrorRecovered,
            Problem::FilesNotAccessible => ProblemKind::FilesNotAccessible,
        };
        let at = match problem.setting() {
            Setting::Schedule => ProblemPlace::Schedule,
            Setting::Background(at) => ProblemPlace::Background {
                theme: at.theme,
                display: at.display.map(|key| key.0),
            },
            Setting::StartWithWindows => ProblemPlace::StartWithWindows,
            Setting::Window => ProblemPlace::Window,
        };
        Self {
            kind,
            text: problem.text(),
            at,
            action: problem.action().map(|action| ProblemAction {
                kind: match action {
                    problems::Action::OpenBackgroundSettings => ProblemActionKind::OpenBackgroundSettings,
                },
                label: action.label().into(),
            }),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Thumbnails {
    pub theme: Theme,
    #[ts(type = "string")]
    pub folder: PathBuf,
    pub include_subfolders: bool,
    pub pictures: Vec<Thumbnail>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Thumbnail {
    #[ts(type = "string")]
    pub path: PathBuf,
    pub hdr: bool,
    pub image: Option<String>,
}

/// The image of one theme's current picture for the window's preview (`preview` event): a display path
/// and a PNG data URL, null when the picture can't be decoded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PreviewImage {
    pub theme: Theme,
    #[ts(type = "string")]
    pub path: PathBuf,
    pub image: Option<String>,
}
