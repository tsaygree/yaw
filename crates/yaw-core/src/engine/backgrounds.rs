//! Background preparation, partial completion and own-picture recovery.

use super::playback::{Round, count, supported};
use super::*;
use crate::interfaces::{Failure, FailureCause, FailureKind};
use crate::own_background;
use crate::state::{AppliedBackground, DisplayKey, OwnFallback, WindowsRotation};

enum Applied {
    Done,
    Deferred,
    Protected,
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
                Applied::Protected => {
                    success = true;
                    break;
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
        let configured = own_background::ConfiguredPictures::from_config(&self.config);
        let takeover = own_background::take_over_group_with(
            own_background::GroupInput {
                changes,
                screen: &view,
                last_applied: &self.state.last_applied,
                saved: self.state.own_background.as_ref(),
            },
            &configured,
            |p| self.platform.folder.exists(p).unwrap_or(true),
        );
        if takeover.step == own_background::GroupAction::Defer {
            return Applied::Protected;
        }
        self.state.own_background = takeover.snapshot;
        let step = match takeover.step {
            own_background::GroupAction::Apply(step) => Some(step),
            _ => None,
        };
        let affected: Vec<_> = step
            .as_ref()
            .map(|s| s.affected.keys().cloned().collect())
            .unwrap_or_else(|| changes.keys().cloned().collect());
        for display in &affected {
            self.state.last_applied.unfinished.insert(display.clone());
            self.state.last_applied.backgrounds.remove(display);
            self.state.last_applied.own_missing.remove(display);
        }
        if !self.save_state() {
            return Applied::Deferred;
        }
        let result = if let Some(step) = step {
            self.restore_group(&step, round)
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

    fn restore_group(
        &mut self,
        step: &own_background::GroupStep,
        round: &mut Round,
    ) -> Result<(), (Failure, Option<PathBuf>)> {
        let general = |e| (e, None);
        if let Some(fit) = step.fit {
            self.platform.wallpaper.set_fit(fit).map_err(general)?;
        }
        if let Some(color) = step.color {
            self.platform.wallpaper.set_color(color).map_err(general)?;
        }
        for (display, picture) in &step.affected {
            match picture {
                Some(path) => self.platform.wallpaper.set_picture(display, path),
                None => self.platform.wallpaper.clear_picture(display),
            }
            .map_err(general)?;
        }
        if let Some(rotation) = &step.rotation {
            self.platform
                .wallpaper
                .start_rotation(rotation)
                .map_err(general)?;
        }
        for display in step.affected.keys() {
            self.finish(display, &AppliedBackground::Own);
            round.restored.insert(display.clone());
        }
        for (display, picture) in &step.fallbacks {
            if let Some(saved) = &self.state.own_background {
                self.state.last_applied.own_missing.insert(
                    display.clone(),
                    OwnFallback {
                        picture: picture.clone(),
                        color: saved.color,
                    },
                );
            }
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
        let mut success = true;
        let pending: Vec<_> = entries
            .iter()
            .filter(|(d, _)| !round.restored.contains(d))
            .collect();
        let mut known = BTreeMap::new();
        let mut ready = !pending.is_empty() && !outcomes.wallpaper_failure;
        for (_, fallback) in &pending {
            if !known.contains_key(&fallback.picture) {
                match self.platform.folder.exists(&fallback.picture) {
                    Ok(value) => {
                        known.insert(fallback.picture.clone(), value);
                        ready &= value;
                    }
                    Err(_) => {
                        known.insert(fallback.picture.clone(), false);
                        ready = false;
                    }
                }
            }
        }
        if ready {
            match self.platform.wallpaper.current() {
                Err(error) => {
                    outcomes.wallpaper(at, error);
                    success = false;
                }
                Ok(current) => {
                    let action = own_background::recover_group(
                        own_background::GroupInput {
                            changes: &BTreeMap::new(),
                            screen: &current,
                            last_applied: &self.state.last_applied,
                            saved: self.state.own_background.as_ref(),
                        },
                        |p| known.get(p).copied().unwrap_or(false),
                    );
                    match action {
                        own_background::Recovery::Nothing => {}
                        own_background::Recovery::DropFallbacks => {
                            for (d, _) in &pending {
                                if current.pictures.contains_key(d) {
                                    self.state.last_applied.own_missing.remove(d);
                                }
                            }
                        }
                        own_background::Recovery::Apply(step) => {
                            for d in step.affected.keys() {
                                self.state.last_applied.unfinished.insert(d.clone());
                                self.state.last_applied.backgrounds.remove(d);
                                self.state.last_applied.own_missing.remove(d);
                            }
                            if !self.save_state() {
                                return false;
                            }
                            match self.restore_group(&step, round) {
                                Err((error, _)) => {
                                    outcomes.wallpaper(at, error);
                                    success = false;
                                }
                                Ok(()) => {
                                    for (d, _) in &pending {
                                        if current.pictures.contains_key(d) {
                                            self.state.last_applied.own_missing.remove(d);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        if desired
            .keys()
            .any(|d| self.state.last_applied.unfinished.contains(d))
        {
            return success;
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
