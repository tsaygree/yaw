//! Background preparation, partial completion and own-picture recovery.

use super::playback::{Round, count, supported};
use super::*;
use crate::interfaces::{Failure, FailureCause, FailureKind};
use crate::own_background;
use crate::state::{AppliedBackground, DisplayKey, OwnFallback, WindowsRotation};

enum Applied {
    Done,
    Deferred,
    Skip(PathBuf),
}

impl<T: SystemTheme, W: Wallpaper, F: PictureFolder, S: Store, R: Random> Engine<T, W, F, S, R> {
    pub(super) fn backgrounds(&mut self, theme: Theme, activation: bool, next: bool, now: Timestamp) {
        let at = BackgroundSetting::shared(theme);
        let mut outcomes = Outcomes::default();
        let mut round = Round::default();
        let mut value = self.desired_background(theme, activation, next, now, &mut round, &mut outcomes);
        let mut success = false;
        let mut displays = None;
        loop {
            let Some(background) = value else {
                own_background::clear_ended_periods(&BTreeMap::new(), &mut self.problems, |_| at.clone());
                break;
            };
            if displays.is_none() {
                match self.platform.wallpaper.displays() {
                    Ok(keys) => displays = Some(keys),
                    Err(error) => {
                        outcomes.wallpaper(&at, error);
                        break;
                    }
                }
            }
            let desired: BTreeMap<_, _> = displays
                .iter()
                .flatten()
                .map(|d| (d.clone(), background.clone()))
                .collect();
            own_background::clear_ended_periods(&desired, &mut self.problems, |_| at.clone());
            let changes = own_background::changes(&desired, &self.state.last_applied.backgrounds);
            let applied = if changes.is_empty() {
                Applied::Done
            } else {
                self.apply_background(theme, &background, &changes, &mut round, &mut outcomes)
            };
            match applied {
                Applied::Skip(path) => {
                    self.playback_mut(theme).skipped.insert(path);
                    value = self.refresh(theme, true, now, &mut round, &mut outcomes);
                }
                Applied::Done | Applied::Deferred => {
                    success = matches!(applied, Applied::Done);
                    if background == AppliedBackground::Own {
                        success &= self.recover_own(&desired, &at, &mut round, &mut outcomes);
                    }
                    break;
                }
            }
        }
        self.skipped_outcome(theme, &mut outcomes);
        if success && !outcomes.wallpaper_failure {
            outcomes.clear(Check::Wallpaper(at));
        }
        outcomes.publish(&mut self.problems);
    }

    fn apply_background(
        &mut self,
        theme: Theme,
        value: &AppliedBackground,
        changes: &BTreeMap<DisplayKey, AppliedBackground>,
        round: &mut Round,
        outcomes: &mut Outcomes,
    ) -> Applied {
        let at = BackgroundSetting::shared(theme);
        let bg = self.background(theme).clone();
        if let AppliedBackground::Picture { path, .. } = value
            && !round.checked.contains(path)
        {
            if bg.mode == Mode::Single {
                let extension = path.extension().and_then(|v| v.to_str()).unwrap_or("");
                if extension.eq_ignore_ascii_case(slideshow::HDR_EXTENSION) && !self.capabilities.hdr {
                    if let Some(n) = count(1) {
                        outcomes.record(Problem::HdrNeedsNewerWindows(at, n), FailureKind::Lasting);
                    }
                    return Applied::Deferred;
                }
                if !extension.eq_ignore_ascii_case(slideshow::HDR_EXTENSION)
                    && !slideshow::PICTURE_EXTENSIONS
                        .iter()
                        .any(|v| extension.eq_ignore_ascii_case(v))
                {
                    outcomes.record(Problem::PictureNotApplied(at), FailureKind::Lasting);
                    return Applied::Deferred;
                }
            }
            match self.platform.folder.check(path) {
                Ok(format) if supported(format, self.capabilities.hdr) => {
                    round.checked.insert(path.clone());
                }
                result => {
                    let failure = match result {
                        Err(error) => error,
                        _ => Failure::lasting(FailureCause::Unsupported),
                    };
                    if bg.mode == Mode::Slideshow {
                        if failure.kind == FailureKind::Lasting {
                            return Applied::Skip(path.clone());
                        }
                        outcomes.wallpaper(&at, failure);
                    } else {
                        outcomes.record(Problem::picture_failure(at, failure.cause), failure.kind);
                    }
                    return Applied::Deferred;
                }
            }
        }
        if *value == AppliedBackground::Own && self.state.own_background.is_none() {
            for display in changes.keys() {
                self.finish(display, value);
            }
            return Applied::Done;
        }
        let mut view = match self.platform.wallpaper.current() {
            Ok(view) => view,
            Err(error) => {
                outcomes.wallpaper(&at, error);
                return Applied::Deferred;
            }
        };
        let unfinished_connected = view
            .pictures
            .keys()
            .any(|d| self.state.last_applied.unfinished.contains(d));
        view.pictures
            .retain(|d, _| !self.state.last_applied.unfinished.contains(d));
        if unfinished_connected && let Some(saved) = &self.state.own_background {
            view.fit = saved.fit;
            view.color = saved.color;
            view.rotation = saved.rotation.clone();
        }
        let takeover = own_background::take_over(
            changes,
            &view,
            &self.state.last_applied.backgrounds,
            self.state.own_background.as_ref(),
            |p| self.platform.folder.exists(p).unwrap_or(true),
        );
        self.state.own_background = takeover.snapshot;
        for display in changes.keys() {
            self.state.last_applied.unfinished.insert(display.clone());
            self.state.last_applied.backgrounds.remove(display);
            self.state.last_applied.own_missing.remove(display);
        }
        if !self.save_state() {
            return Applied::Deferred;
        }
        let result = if let Some(restore) = takeover.restore {
            self.restore(&restore, changes, round)
        } else {
            self.apply_value(value, changes)
        };
        let outcome = match result {
            Ok(()) => {
                if matches!(value, AppliedBackground::Picture { .. }) && bg.mode == Mode::Single {
                    outcomes.clear(Check::Picture(at.clone()));
                    outcomes.clear(Check::Hdr(at.clone()));
                }
                Applied::Done
            }
            Err((error, picture)) => {
                let picture_failure = picture.as_ref().is_some_and(|p| {
                    error.kind == FailureKind::Lasting
                        && (matches!(
                            error.cause,
                            FailureCause::Unsupported | FailureCause::AccessDenied
                        ) || (error.cause == FailureCause::NotFound
                            && self.platform.folder.exists(p) == Ok(false)))
                });
                if picture_failure {
                    if bg.mode == Mode::Slideshow {
                        if let Some(path) = picture {
                            self.save_state();
                            return Applied::Skip(path);
                        }
                    } else {
                        outcomes.record(Problem::picture_failure(at, error.cause), FailureKind::Lasting);
                    }
                } else {
                    let error = if error.kind == FailureKind::Lasting && error.cause == FailureCause::NotFound
                    {
                        Failure::short_lived(FailureCause::NotFound)
                    } else {
                        error
                    };
                    outcomes.wallpaper(&at, error);
                }
                Applied::Deferred
            }
        };
        self.save_state();
        outcome
    }

    fn finish(&mut self, display: &DisplayKey, value: &AppliedBackground) {
        self.state
            .last_applied
            .backgrounds
            .insert(display.clone(), value.clone());
        self.state.last_applied.unfinished.remove(display);
        self.state.last_applied.own_missing.remove(display);
    }

    // The optional path labels only YAW's SetPicture, never a restore or another operation.
    fn apply_value(
        &mut self,
        value: &AppliedBackground,
        changes: &BTreeMap<DisplayKey, AppliedBackground>,
    ) -> Result<(), (Failure, Option<PathBuf>)> {
        let general = |e| (e, None);
        match value {
            AppliedBackground::Picture { path, fit, fill } => {
                self.platform.wallpaper.set_fit(*fit).map_err(general)?;
                self.platform.wallpaper.set_color(*fill).map_err(general)?;
                for display in changes.keys() {
                    self.platform
                        .wallpaper
                        .set_picture(display, path)
                        .map_err(|e| (e, Some(path.clone())))?;
                    self.finish(display, value);
                }
            }
            AppliedBackground::Color { value: color } => {
                for display in changes.keys() {
                    self.platform.wallpaper.clear_picture(display).map_err(general)?;
                }
                self.platform.wallpaper.set_color(*color).map_err(general)?;
                for display in changes.keys() {
                    self.finish(display, value);
                }
            }
            AppliedBackground::Own => {}
        }
        Ok(())
    }

    fn restore(
        &mut self,
        restore: &own_background::Restore,
        changes: &BTreeMap<DisplayKey, AppliedBackground>,
        round: &mut Round,
    ) -> Result<(), (Failure, Option<PathBuf>)> {
        let general = |e| (e, None);
        let background = &restore.background;
        self.platform.wallpaper.set_fit(background.fit).map_err(general)?;
        self.platform
            .wallpaper
            .set_color(background.color)
            .map_err(general)?;
        for (display, picture) in &background.pictures {
            match picture {
                Some(path) => self.platform.wallpaper.set_picture(display, path),
                None => self.platform.wallpaper.clear_picture(display),
            }
            .map_err(general)?;
        }
        if let Some(rotation) = &background.rotation {
            self.platform
                .wallpaper
                .start_rotation(rotation)
                .map_err(general)?;
        }
        for display in changes.keys() {
            self.finish(display, &AppliedBackground::Own);
            round.restored.insert(display.clone());
        }
        for (display, picture) in &restore.missing {
            self.state.last_applied.own_missing.insert(
                display.clone(),
                OwnFallback {
                    picture: picture.clone(),
                    color: background.color,
                },
            );
        }
        Ok(())
    }

    fn recover_own(
        &mut self,
        desired: &BTreeMap<DisplayKey, AppliedBackground>,
        at: &BackgroundSetting,
        round: &mut Round,
        outcomes: &mut Outcomes,
    ) -> bool {
        let displays: BTreeSet<_> = desired
            .keys()
            .filter(|d| self.state.last_applied.backgrounds.get(*d) == Some(&AppliedBackground::Own))
            .cloned()
            .collect();
        if displays.is_empty() {
            return false;
        }
        if self
            .state
            .own_background
            .as_ref()
            .is_some_and(|s| s.rotation == Some(WindowsRotation::Spotlight))
        {
            outcomes.record(Problem::SpotlightWasOn(at.clone()), FailureKind::Lasting);
            return true;
        }
        let entries: Vec<_> = self
            .state
            .last_applied
            .own_missing
            .iter()
            .filter(|(d, _)| displays.contains(*d))
            .map(|(d, f)| (d.clone(), f.clone()))
            .collect();
        let mut screen = None;
        let mut success = true;
        for (display, fallback) in entries {
            if round.restored.contains(&display) {
                continue;
            }
            if self.platform.folder.exists(&fallback.picture) != Ok(true) {
                continue;
            }
            if outcomes.wallpaper_failure {
                success = false;
                continue;
            }
            if screen.is_none() {
                match self.platform.wallpaper.current() {
                    Ok(current) => screen = Some(current),
                    Err(error) => {
                        outcomes.wallpaper(at, error);
                        success = false;
                        continue;
                    }
                }
            }
            let Some(current) = &screen else {
                continue;
            };
            let Some(picture) = current.pictures.get(&display) else {
                success = false;
                continue;
            };
            if picture.is_none()
                && current.rotation.is_none()
                && current.color == fallback.color
                && let Err(error) = self.platform.wallpaper.set_picture(&display, &fallback.picture)
            {
                outcomes.wallpaper(at, error);
                success = false;
                continue;
            }
            self.state.last_applied.own_missing.remove(&display);
        }
        if self
            .state
            .last_applied
            .own_missing
            .keys()
            .any(|d| displays.contains(d))
        {
            outcomes.record(Problem::OwnPictureMissing(at.clone()), FailureKind::Lasting);
        } else {
            outcomes.clear(Check::OwnBackground(at.clone()));
        }
        success
    }
}
