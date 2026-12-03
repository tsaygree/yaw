//! Message-driven engine. All time, randomness and platform effects enter through explicit inputs.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use jiff::{SignedDuration, Timestamp, ZonedDateTime};

use crate::appearance::Theme;
use crate::config::{Background, Config, Mode, Source};
use crate::interfaces::{
    Autostart, DisplayNames, DisplayPlace, Drawing, PictureFolder, Store, SystemTheme, Wallpaper, WebpDecoder,
};
use crate::manual_control::{self, Apply};
use crate::problems::{BackgroundSetting, Check, Problem, Problems};
use crate::slideshow::{self, Random};
use crate::state::{State, ThemeSlideshows};

mod autostart;
mod backgrounds;
mod displays;
mod files;
mod playback;
mod snapshot;

/// Platform effects owned exclusively by the engine.
pub struct Platform<T, W, F, S> {
    /// System and app theme.
    pub theme: T,
    /// Desktop wallpaper operations.
    pub wallpaper: W,
    /// Picture queries.
    pub folder: F,
    /// Named file storage.
    pub store: S,
    /// The per-user start-with-Windows entry.
    pub autostart: Box<dyn Autostart>,
}

/// Capabilities discovered by the shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, ts_rs::TS)]
pub struct Capabilities {
    /// Windows can show JPEG XR pictures.
    pub hdr: bool,
    /// Whether Windows' WebP decoder works; the engine keeps it current (DESIGN.md §6.3).
    pub webp: WebpDecoder,
}

/// A single event, evaluated with the shell's current local time and zone.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)]
pub enum Message {
    /// Timer or safety check.
    Tick,
    /// Returned from sleep.
    Woke,
    /// Lock automatic slideshow movement.
    Locked,
    /// Resume automatic slideshow movement.
    Unlocked,
    /// Clock or time zone changed.
    ClockChanged,
    /// Connected displays changed.
    DisplaysChanged,
    /// Manual theme or pause command.
    Control(manual_control::Action),
    /// Step the active slideshow.
    NextBackground,
    /// Replace settings with the command's complete configuration.
    Settings(Config),
    /// Apply a native selection after reconciling files.
    Chosen(Theme, crate::contract::Chosen),
    /// Give a listed display its own copy of the theme's shared settings.
    CustomizeDisplay(crate::state::DisplayKey, Theme),
    /// Drop a display's own settings of the theme.
    UseSharedSettings(crate::state::DisplayKey, Theme),
    /// Bring back the own settings dropped last.
    UndoUseSharedSettings(crate::state::DisplayKey, Theme),
    /// Apply a native selection to a display's own settings of the theme.
    DisplayChosen(crate::state::DisplayKey, Theme, crate::contract::Chosen),
}

#[derive(Default)]
struct Playback {
    pictures: Option<crate::contract::PictureCount>,
    refreshed: Option<Background>,
    skipped: BTreeSet<PathBuf>,
    members: Option<BTreeSet<crate::state::DisplayKey>>,
}

/// Owns the model, retry state and ordering of every platform operation.
pub struct Engine<T, W, F, S, R> {
    platform: Platform<T, W, F, S>,
    random: R,
    capabilities: Capabilities,
    config: Config,
    state: State,
    problems: Problems,
    /// The start-with-Windows value last set successfully in this run; None at start and after a failure.
    autostart_set: Option<bool>,
    files: files::Files,
    light: Playback,
    dark: Playback,
    own_playback: BTreeMap<crate::state::DisplayKey, (Playback, Playback)>,
    empty_playback: Playback,
    empty_position: ThemeSlideshows,
    connected: BTreeSet<crate::state::DisplayKey>,
    names_pending: bool,
    /// The last layout read successfully; None until one succeeds.
    layout: Option<Vec<DisplayPlace>>,
    /// Whether the layout is read at the end of the next message.
    layout_due: bool,
    /// The own settings Use the settings above again dropped last (Undo, never persisted).
    dropped: Option<displays::Dropped>,
    /// A display change asks for a fresh reading that redraws drawn displays (DESIGN.md §5.3); memory only.
    discovery: bool,
    /// Displays showing a drawn file that couldn't be redrawn yet (held, or under the Span barrier).
    candidates: BTreeSet<crate::state::DisplayKey>,
    locked: bool,
    next_check: Timestamp,
}

impl<T: SystemTheme, W: Wallpaper + DisplayNames, F: PictureFolder + Drawing, S: Store, R: Random>
    Engine<T, W, F, S, R>
{
    /// Load both files and run the sign-in check, retrying failures on later messages.
    pub fn start(
        platform: Platform<T, W, F, S>,
        random: R,
        capabilities: Capabilities,
        now: &ZonedDateTime,
    ) -> Self {
        let mut engine = Self {
            platform,
            random,
            capabilities,
            config: Config::default(),
            state: State::default(),
            problems: Problems::default(),
            autostart_set: None,
            files: files::Files::default(),
            light: Playback::default(),
            dark: Playback::default(),
            own_playback: BTreeMap::new(),
            empty_playback: Playback::default(),
            empty_position: ThemeSlideshows::default(),
            connected: BTreeSet::new(),
            names_pending: true,
            layout: None,
            layout_due: true,
            dropped: None,
            discovery: false,
            candidates: BTreeSet::new(),
            locked: false,
            next_check: now.timestamp(),
        };
        engine.handle(Message::Tick, now);
        engine
    }

    /// Process one message; unread files defer all commands and mutations.
    pub fn handle(&mut self, message: Message, now: &ZonedDateTime) {
        self.files.failure = None;
        self.next_check = now
            .timestamp()
            .checked_add(SignedDuration::from_secs(60))
            .unwrap_or(Timestamp::MAX);
        if !self.read_files() {
            self.publish_storage();
            return;
        }
        if message == Message::DisplaysChanged {
            self.names_pending = true;
            self.layout_due = true;
            self.discovery = true;
        }
        let next = message == Message::NextBackground;
        let mut apply = Apply::Recheck;
        match message {
            Message::Settings(config) => self.replace_config(config),
            Message::Chosen(theme, chosen) => {
                if let Message::Settings(config) = crate::contract::chosen(&self.config, theme, chosen) {
                    self.replace_config(config);
                }
            }
            Message::CustomizeDisplay(key, theme) => self.customize(key, theme),
            Message::UseSharedSettings(key, theme) => self.use_shared(key, theme),
            Message::UndoUseSharedSettings(key, theme) => self.undo_use_shared(key, theme),
            Message::DisplayChosen(key, theme, chosen) => {
                let config = crate::contract::display_chosen(&self.config, &key, theme, chosen);
                self.replace_config(config);
            }
            Message::Control(action) => {
                let outcome = manual_control::handle(
                    action,
                    &self.config.schedule,
                    self.state.manual_switch,
                    self.state.pause,
                    now,
                );
                self.state.manual_switch = outcome.manual_switch;
                self.state.pause = outcome.pause;
                apply = outcome.apply;
            }
            Message::Locked => self.locked = true,
            Message::Unlocked => self.locked = false,
            _ => {}
        }
        if self.names_pending
            && !self.config.displays.is_empty()
            && let Ok(names) = self.platform.wallpaper.display_names()
        {
            for (key, name) in names {
                if let Some(entry) = self.config.displays.get_mut(&key) {
                    entry.name = Some(name);
                }
            }
            self.names_pending = false;
        }
        self.save_config();
        self.apply_autostart();
        let control = manual_control::control_at(
            &self.config.schedule,
            self.state.manual_switch,
            self.state.pause,
            now,
        );
        self.state.manual_switch = control.manual_switch.map(|v| v.rule);
        self.state.pause = control.pause.map(|v| v.rule);
        let once = match apply {
            Apply::Once(theme) => Some(theme),
            _ => None,
        };
        let desired = once.unwrap_or(control.theme);
        if apply != Apply::Nothing && (control.pause.is_none() || once.is_some()) {
            let activation = self.state.last_applied.theme != Some(desired);
            self.backgrounds(desired, activation, next, now.timestamp());
            if activation {
                match self.platform.theme.apply(desired) {
                    Ok(()) => {
                        self.state.last_applied.theme = Some(desired);
                        self.problems.clear(&Check::Theme);
                    }
                    Err(error) => self.problems.record(Problem::ThemeNotApplied, error.kind),
                }
            }
        } else if next
            && control.pause.is_some()
            && once.is_none()
            && let Some(theme) = self.state.last_applied.theme
        {
            self.backgrounds(theme, false, true, now.timestamp());
        }
        self.save_state();
        if self.layout_due
            && let Ok(places) = self.platform.wallpaper.display_layout()
        {
            self.layout = Some(places);
            self.layout_due = false;
        }
        if let Some(pause) = control.pause {
            self.deadline(pause.until, now.timestamp());
        } else {
            self.deadline(
                crate::schedule::next_switch(&self.config.schedule, now).map(|v| v.at),
                now.timestamp(),
            );
            if !self.locked {
                let settings: Vec<_> = self.connected.iter().map(|d| self.resolved(desired, d)).collect();
                for at in settings {
                    let bg = self.setting_background(&at);
                    let pos = self.setting_position(&at);
                    let deadline = match (bg.source, bg.mode) {
                        (Source::Picture, Mode::Slideshow) => {
                            slideshow::next_change(&pos.picture, bg.picture_slideshow.interval_minutes)
                        }
                        (Source::Color, Mode::Slideshow) => {
                            slideshow::next_change(&pos.color, bg.color_slideshow.interval_minutes)
                        }
                        _ => None,
                    };
                    self.deadline(deadline, now.timestamp());
                }
            }
        }
        self.publish_storage();
    }

    fn deadline(&mut self, at: Option<Timestamp>, now: Timestamp) {
        if let Some(at) = at
            && at > now
            && at < self.next_check
        {
            self.next_check = at;
        }
    }

    /// Next required Tick, including the bounded safety check.
    pub fn next_check(&self) -> Timestamp {
        self.next_check
    }
    /// Current settings.
    pub fn config(&self) -> &Config {
        &self.config
    }
    /// Current persisted runtime model, including deferred writes.
    pub fn state(&self) -> &State {
        &self.state
    }
    /// Current in-memory problems.
    pub fn problems(&self) -> &Problems {
        &self.problems
    }
    /// Consume new problem notifications after a message.
    pub fn take_notifications(&mut self, window_open: bool) -> Vec<Problem> {
        self.problems.take_notifications(window_open)
    }
    /// Record the shell's successful engine rebuild without writing or changing the desktop.
    pub fn record_recovery(&mut self) {
        self.problems.record(
            Problem::InternalErrorRecovered,
            crate::interfaces::FailureKind::Lasting,
        );
    }

    fn background(&self, theme: Theme) -> &Background {
        match theme {
            Theme::Light => &self.config.light.background,
            Theme::Dark => &self.config.dark.background,
        }
    }
    fn position(&self, theme: Theme) -> &ThemeSlideshows {
        match theme {
            Theme::Light => &self.state.slideshows.shared.light,
            Theme::Dark => &self.state.slideshows.shared.dark,
        }
    }
    fn position_mut(&mut self, theme: Theme) -> &mut ThemeSlideshows {
        match theme {
            Theme::Light => &mut self.state.slideshows.shared.light,
            Theme::Dark => &mut self.state.slideshows.shared.dark,
        }
    }
    fn playback(&self, theme: Theme) -> &Playback {
        match theme {
            Theme::Light => &self.light,
            Theme::Dark => &self.dark,
        }
    }
    fn playback_mut(&mut self, theme: Theme) -> &mut Playback {
        match theme {
            Theme::Light => &mut self.light,
            Theme::Dark => &mut self.dark,
        }
    }

    fn resolved(&self, theme: Theme, display: &crate::state::DisplayKey) -> BackgroundSetting {
        let own = self.config.displays.get(display).and_then(|d| match theme {
            Theme::Light => d.light.as_ref(),
            Theme::Dark => d.dark.as_ref(),
        });
        BackgroundSetting {
            theme,
            display: own.map(|_| display.clone()),
        }
    }
    fn setting_background(&self, at: &BackgroundSetting) -> &Background {
        at.display
            .as_ref()
            .and_then(|key| self.config.displays.get(key))
            .and_then(|d| match at.theme {
                Theme::Light => d.light.as_ref(),
                Theme::Dark => d.dark.as_ref(),
            })
            .map(|d| &d.background)
            .unwrap_or_else(|| self.background(at.theme))
    }
    fn setting_position(&self, at: &BackgroundSetting) -> &ThemeSlideshows {
        if let Some(key) = &at.display {
            return self
                .state
                .slideshows
                .displays
                .get(key)
                .map(|v| match at.theme {
                    Theme::Light => &v.light,
                    Theme::Dark => &v.dark,
                })
                .unwrap_or(&self.empty_position);
        }
        self.position(at.theme)
    }
    fn setting_position_mut(&mut self, at: &BackgroundSetting) -> &mut ThemeSlideshows {
        if let Some(key) = &at.display {
            let v = self.state.slideshows.displays.entry(key.clone()).or_default();
            return match at.theme {
                Theme::Light => &mut v.light,
                Theme::Dark => &mut v.dark,
            };
        }
        self.position_mut(at.theme)
    }
    fn setting_playback(&self, at: &BackgroundSetting) -> &Playback {
        if let Some(key) = &at.display {
            return self
                .own_playback
                .get(key)
                .map(|v| match at.theme {
                    Theme::Light => &v.0,
                    Theme::Dark => &v.1,
                })
                .unwrap_or(&self.empty_playback);
        }
        self.playback(at.theme)
    }
    fn setting_playback_mut(&mut self, at: &BackgroundSetting) -> &mut Playback {
        if let Some(key) = &at.display {
            let v = self.own_playback.entry(key.clone()).or_default();
            return match at.theme {
                Theme::Light => &mut v.0,
                Theme::Dark => &mut v.1,
            };
        }
        self.playback_mut(at.theme)
    }

    fn replace_config(&mut self, config: Config) {
        if !self.config.displays.keys().eq(config.displays.keys()) {
            self.names_pending = true;
        }
        for theme in [Theme::Light, Theme::Dark] {
            let old = self.background(theme);
            let new = match theme {
                Theme::Light => &config.light.background,
                Theme::Dark => &config.dark.background,
            };
            if old.source != new.source
                || old.mode != new.mode
                || old.picture.path != new.picture.path
                || old.picture_slideshow.folder != new.picture_slideshow.folder
                || old.picture_slideshow.include_subfolders != new.picture_slideshow.include_subfolders
            {
                let at = BackgroundSetting::shared(theme);
                for check in [
                    Check::Folder(at.clone()),
                    Check::Picture(at.clone()),
                    Check::Hdr(at.clone()),
                    Check::Webp(at),
                ] {
                    self.problems.clear(&check);
                }
                self.playback_mut(theme).skipped.clear();
                self.playback_mut(theme).pictures = None;
            }
        }
        let keys: BTreeSet<_> = self
            .config
            .displays
            .keys()
            .chain(config.displays.keys())
            .cloned()
            .collect();
        for key in keys {
            for theme in [Theme::Light, Theme::Dark] {
                let background = |config: &Config| {
                    config
                        .displays
                        .get(&key)
                        .and_then(|d| match theme {
                            Theme::Light => d.light.clone(),
                            Theme::Dark => d.dark.clone(),
                        })
                        .map(|d| d.background)
                };
                let old = background(&self.config);
                let new = background(&config);
                let at = BackgroundSetting {
                    theme,
                    display: Some(key.clone()),
                };
                if old.is_some() != new.is_some() {
                    let checks: Vec<_> = self.problems.current().map(Problem::check).filter(|c| matches!(c,Check::Folder(a) | Check::Picture(a) | Check::Hdr(a) | Check::Webp(a) | Check::Wallpaper(a) | Check::OwnBackground(a) if *a == at)).collect();
                    for check in checks {
                        self.problems.clear(&check);
                    }
                    *self.setting_playback_mut(&at) = Playback::default();
                } else if let (Some(old), Some(new)) = (old, new)
                    && selection_changed(&old, &new)
                {
                    for check in [
                        Check::Folder(at.clone()),
                        Check::Picture(at.clone()),
                        Check::Hdr(at.clone()),
                        Check::Webp(at.clone()),
                    ] {
                        self.problems.clear(&check);
                    }
                    let playback = self.setting_playback_mut(&at);
                    playback.skipped.clear();
                    playback.pictures = None;
                    playback.refreshed = None;
                }
            }
        }
        for theme in [Theme::Light, Theme::Dark] {
            let old = match theme {
                Theme::Light => &self.config.light,
                Theme::Dark => &self.config.dark,
            };
            let new = match theme {
                Theme::Light => &config.light,
                Theme::Dark => &config.dark,
            };
            if self.files.config_read
                && (old.background.source != new.background.source
                    || old.background.mode != new.background.mode
                    || old.spread != new.spread)
            {
                self.playback_mut(theme).members = Some(BTreeSet::new());
            }
        }
        self.config = config;
    }
}

// A message publishes only the final result of each background check. None means success;
// checks absent from this list were not performed and keep their prior state.
#[derive(Default)]
struct Outcomes {
    checks: Vec<(Check, Option<(Problem, crate::interfaces::FailureKind)>)>,
    wallpaper_failure: Vec<BackgroundSetting>,
}

impl Outcomes {
    fn set(&mut self, check: Check, result: Option<(Problem, crate::interfaces::FailureKind)>) {
        if let Some(entry) = self.checks.iter_mut().find(|v| v.0 == check) {
            entry.1 = result;
        } else {
            self.checks.push((check, result));
        }
    }
    fn record(&mut self, problem: Problem, kind: crate::interfaces::FailureKind) {
        self.set(problem.check(), Some((problem, kind)));
    }
    fn clear(&mut self, check: Check) {
        self.set(check, None);
    }
    fn wallpaper(&mut self, at: &BackgroundSetting, error: crate::interfaces::Failure) {
        if !self.wallpaper_failure.contains(at) {
            self.record(Problem::WallpaperNotApplied(at.clone()), error.kind);
            self.wallpaper_failure.push(at.clone());
        }
    }
    fn publish(self, problems: &mut Problems) {
        for (check, result) in self.checks {
            match result {
                Some((problem, kind)) => problems.record(problem, kind),
                None => problems.clear(&check),
            }
        }
    }
}

fn selection_changed(old: &Background, new: &Background) -> bool {
    old.source != new.source
        || old.mode != new.mode
        || old.picture.path != new.picture.path
        || old.picture_slideshow.folder != new.picture_slideshow.folder
        || old.picture_slideshow.include_subfolders != new.picture_slideshow.include_subfolders
}
