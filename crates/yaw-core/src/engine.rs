//! Message-driven engine. All time, randomness and platform effects enter through explicit inputs.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use jiff::{SignedDuration, Timestamp, Zoned};

use crate::appearance::Theme;
use crate::config::{Background, Config, Mode, Source};
use crate::interfaces::{Autostart, PictureFolder, Store, SystemTheme, Wallpaper, WebpDecoder};
use crate::manual_control::{self, Apply};
use crate::problems::{BackgroundSetting, Check, Problem, Problems};
use crate::slideshow::{self, Random};
use crate::state::{State, ThemeSlideshows};

mod autostart;
mod backgrounds;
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
}

#[derive(Default)]
struct Playback {
    pictures: Option<crate::contract::PictureCount>,
    refreshed: Option<Background>,
    skipped: BTreeSet<PathBuf>,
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
    locked: bool,
    next_check: Timestamp,
}

impl<T: SystemTheme, W: Wallpaper, F: PictureFolder, S: Store, R: Random> Engine<T, W, F, S, R> {
    /// Load both files and run the sign-in check, retrying failures on later messages.
    pub fn start(platform: Platform<T, W, F, S>, random: R, capabilities: Capabilities, now: &Zoned) -> Self {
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
            locked: false,
            next_check: now.timestamp(),
        };
        engine.handle(Message::Tick, now);
        engine
    }

    /// Process one message; unread files defer all commands and mutations.
    pub fn handle(&mut self, message: Message, now: &Zoned) {
        self.files.failure = None;
        self.next_check = now
            .timestamp()
            .checked_add(SignedDuration::from_secs(60))
            .unwrap_or(Timestamp::MAX);
        if !self.read_files() {
            self.publish_storage();
            return;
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
            && matches!(
                (self.background(theme).source, self.background(theme).mode),
                (Source::Picture | Source::Color, Mode::Slideshow)
            )
        {
            self.backgrounds(theme, false, true, now.timestamp());
        }
        self.save_state();
        if let Some(pause) = control.pause {
            self.deadline(pause.until, now.timestamp());
        } else {
            self.deadline(
                crate::schedule::next_switch(&self.config.schedule, now).map(|v| v.at),
                now.timestamp(),
            );
            if !self.locked {
                let bg = self.background(desired);
                let pos = self.position(desired);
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

    fn replace_config(&mut self, config: Config) {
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
        self.config = config;
    }
}

// A message publishes only the final result of each background check. None means success;
// checks absent from this list were not performed and keep their prior state.
#[derive(Default)]
struct Outcomes {
    checks: Vec<(Check, Option<(Problem, crate::interfaces::FailureKind)>)>,
    wallpaper_failure: bool,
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
        if !self.wallpaper_failure {
            self.record(Problem::WallpaperNotApplied(at.clone()), error.kind);
            self.wallpaper_failure = true;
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
