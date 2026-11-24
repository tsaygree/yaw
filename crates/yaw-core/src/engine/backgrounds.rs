//! Background preparation, partial completion and own-picture recovery.

use super::playback::{Round, supported};
use super::*;
use crate::interfaces::{Failure, FailureCause, FailureKind};
use crate::own_background;
use crate::state::{AppliedBackground, DisplayKey, OwnFallback, WindowsRotation};

impl<T: SystemTheme, W: Wallpaper + DisplayNames, F: PictureFolder, S: Store, R: Random>
    Engine<T, W, F, S, R>
{
    pub(super) fn backgrounds(&mut self, theme: Theme, activation: bool, next: bool, now: Timestamp) {
        let shared = BackgroundSetting::shared(theme);
        let mut outcomes = Outcomes::default();
        let mut round = Round::default();
        let paused_next = next && self.state.pause.is_some();
        let own_exists = self
            .config
            .displays
            .keys()
            .any(|d| self.resolved(theme, d).display.is_some());
        let bg = self.background(theme);
        let available = match (bg.source, bg.mode) {
            (Source::None, _) | (Source::Color, Mode::Single) => true,
            (Source::Picture, Mode::Single) => bg.picture.path.is_some(),
            (Source::Picture, Mode::Slideshow) => bg.picture_slideshow.folder.is_some(),
            (Source::Color, Mode::Slideshow) => !bg.color_slideshow.colors.is_empty(),
        };
        if !own_exists && !available {
            own_background::end_periods(&mut self.problems, theme, &[shared], &[]);
            return;
        }
        if paused_next
            && !self
                .config
                .displays
                .keys()
                .map(|d| self.resolved(theme, d))
                .chain(std::iter::once(shared.clone()))
                .any(|at| {
                    let bg = self.setting_background(&at);
                    bg.source != Source::None && bg.mode == Mode::Slideshow
                })
        {
            return;
        }
        let keys = match self.platform.wallpaper.displays() {
            Ok(keys) => keys,
            Err(error) => {
                outcomes.wallpaper(&shared, error);
                outcomes.publish(&mut self.problems);
                return;
            }
        };
        self.connected = keys.iter().cloned().collect();
        let settings: BTreeMap<_, _> = keys
            .iter()
            .map(|d| (d.clone(), self.resolved(theme, d)))
            .collect();
        let evaluated: Vec<_> = settings.values().cloned().collect();
        let active: Vec<_> = settings
            .values()
            .filter(|at| self.setting_background(at).source == Source::None)
            .cloned()
            .collect();
        own_background::end_periods(&mut self.problems, theme, &evaluated, &active);
        let followers: Vec<_> = settings
            .iter()
            .filter(|(_, at)| at.display.is_none())
            .map(|(d, _)| d.clone())
            .collect();
        let different = followers.len() >= 2 && self.different(theme);
        if !different {
            self.playback_mut(theme).members = Some(BTreeSet::new());
        }
        let mut desired = BTreeMap::new();
        if !followers.is_empty()
            && (!paused_next
                || (self.background(theme).source != Source::None
                    && self.background(theme).mode == Mode::Slideshow))
        {
            if different {
                desired.extend(self.shared_cards(
                    theme,
                    &followers,
                    activation,
                    next,
                    now,
                    &mut round,
                    &mut outcomes,
                ));
            } else if let Some(value) =
                self.desired_background(&shared, activation, next, now, &mut round, &mut outcomes)
                && self.validate(&shared, &value, &mut round, &mut outcomes)
            {
                desired.extend(followers.iter().map(|d| (d.clone(), value.clone())));
            }
        }
        for (d, at) in &settings {
            if at.display.is_none() {
                continue;
            }
            let bg = self.setting_background(at);
            if paused_next && (bg.source == Source::None || bg.mode != Mode::Slideshow) {
                continue;
            }
            if let Some(value) = self.desired_background(at, activation, next, now, &mut round, &mut outcomes)
                && self.validate(at, &value, &mut round, &mut outcomes)
            {
                desired.insert(d.clone(), value);
            }
        }
        loop {
            let skipped = self.apply_targets(theme, &settings, &desired, &mut round, &mut outcomes);
            let Some((at, path)) = skipped else {
                break;
            };
            self.setting_playback_mut(&at).skipped.insert(path);
            desired.retain(|d, _| settings.get(d) != Some(&at));
            if at.display.is_none() && different {
                desired.extend(self.shared_cards(
                    theme,
                    &followers,
                    false,
                    false,
                    now,
                    &mut round,
                    &mut outcomes,
                ));
            } else if let Some(value) = self.refresh(&at, true, now, &mut round, &mut outcomes) {
                for (d, s) in &settings {
                    if *s == at {
                        desired.insert(d.clone(), value.clone());
                    }
                }
            }
        }
        for at in &evaluated {
            self.skipped_outcome(at, &mut outcomes);
            if settings
                .iter()
                .filter(|(_, s)| *s == at)
                .all(|(d, _)| desired.contains_key(d) && !self.state.last_applied.unfinished.contains(d))
                && !outcomes.wallpaper_failure.contains(at)
            {
                outcomes.clear(Check::Wallpaper(at.clone()));
            }
        }
        outcomes.publish(&mut self.problems);
    }

    fn validate(
        &mut self,
        at: &BackgroundSetting,
        value: &AppliedBackground,
        round: &mut Round,
        outcomes: &mut Outcomes,
    ) -> bool {
        let AppliedBackground::Picture { path, .. } = value else {
            return true;
        };
        if round.checked.contains(path) {
            return true;
        }
        let bg = self.setting_background(at);
        if bg.mode == Mode::Single {
            let extension = path.extension().and_then(|v| v.to_str()).unwrap_or("");
            if extension.eq_ignore_ascii_case(slideshow::HDR_EXTENSION) && !self.capabilities.hdr {
                outcomes.record(
                    Problem::HdrNeedsNewerWindows(at.clone(), std::num::NonZeroU32::MIN),
                    FailureKind::Lasting,
                );
                return false;
            }
            if !extension.eq_ignore_ascii_case(slideshow::HDR_EXTENSION)
                && !slideshow::PICTURE_EXTENSIONS
                    .iter()
                    .any(|v| extension.eq_ignore_ascii_case(v))
            {
                outcomes.record(Problem::PictureNotApplied(at.clone()), FailureKind::Lasting);
                return false;
            }
        }
        match self.platform.folder.check(path) {
            Ok(format) if supported(format, self.capabilities.hdr) => {
                round.checked.insert(path.clone());
                outcomes.clear(Check::Picture(at.clone()));
                outcomes.clear(Check::Hdr(at.clone()));
                true
            }
            result => {
                let error = result
                    .err()
                    .unwrap_or(Failure::lasting(FailureCause::Unsupported));
                outcomes.record(Problem::picture_failure(at.clone(), error.cause), error.kind);
                false
            }
        }
    }

    fn apply_targets(
        &mut self,
        _theme: Theme,
        settings: &BTreeMap<DisplayKey, BackgroundSetting>,
        desired: &BTreeMap<DisplayKey, AppliedBackground>,
        round: &mut Round,
        outcomes: &mut Outcomes,
    ) -> Option<(BackgroundSetting, PathBuf)> {
        let held = settings.keys().any(|d| !desired.contains_key(d));
        let all_own = !held && desired.values().all(|v| *v == AppliedBackground::Own);
        let mut changes = own_background::changes(desired, &self.state.last_applied.backgrounds);
        if held {
            changes.retain(|d,v| !matches!((v,self.state.last_applied.backgrounds.get(d)),(AppliedBackground::Picture { path,.. },Some(AppliedBackground::Picture { path: old,.. })) if path == old));
        }
        // Re-derive pending Own conditions without treating the old visible YAW picture as a user edit.
        if !all_own && let Some(saved) = &self.state.own_background {
            let mut pending = Vec::new();
            for (d, value) in desired {
                if *value == AppliedBackground::Own
                    && self.state.last_applied.unfinished.contains(d)
                    && let Some(reason) =
                        own_background::unshown(saved, d, |p| self.platform.folder.exists(p).unwrap_or(true))
                {
                    pending.push((d.clone(), reason));
                }
            }
            for (d, reason) in pending {
                if let Some(at) = settings.get(&d) {
                    Self::own_problem(at, Some(&reason), outcomes);
                }
                changes.remove(&d);
            }
        }
        if changes.is_empty() {
            if all_own {
                self.recover_settings(desired, settings, round, outcomes);
            }
            return None;
        }
        if all_own && self.state.own_background.is_none() {
            for d in changes.keys() {
                self.finish(d, &AppliedBackground::Own);
            }
            self.recover_settings(desired, settings, round, outcomes);
            return None;
        }
        let raw_screen = match self.platform.wallpaper.current() {
            Ok(screen) => screen,
            Err(error) => {
                Self::global_failure(&changes, settings, error, outcomes);
                return None;
            }
        };
        let raw_actual_look = (raw_screen.fit, raw_screen.color);
        let mut ownership_screen = raw_screen.clone();
        let unfinished = settings
            .keys()
            .any(|d| self.state.last_applied.unfinished.contains(d));
        let finished_own = settings
            .keys()
            .any(|d| self.state.last_applied.backgrounds.get(d) == Some(&AppliedBackground::Own));
        let finished_yaw = settings.keys().any(|d| {
            self.state
                .last_applied
                .backgrounds
                .get(d)
                .is_some_and(|v| *v != AppliedBackground::Own)
        });
        // Judged on the raw reading: the freeze below may copy the saved rotation into this one, and the takeover
        // trusts YAW's last-applied pictures only without a rotation.
        ownership_screen.pictures.retain(|d,picture| {
            !self.state.last_applied.unfinished.contains(d) && !(self.state.own_background.is_some() && raw_screen.rotation.is_none() && self.state.last_applied.backgrounds.values().any(|v| matches!((&*picture,v), (Some(p),AppliedBackground::Picture { path,.. }) if p == path)))
        });
        let mixed = !all_own && desired.values().any(|v| *v == AppliedBackground::Own);
        if (unfinished || mixed || (finished_own && finished_yaw))
            && let Some(saved) = &self.state.own_background
        {
            ownership_screen.fit = saved.fit;
            ownership_screen.color = saved.color;
            ownership_screen.rotation = saved.rotation.clone();
        }
        let configured = own_background::ConfiguredPictures::from_config(&self.config);
        let input = own_background::GroupInput {
            changes: &changes,
            screen: &ownership_screen,
            last_applied: &self.state.last_applied,
            saved: self.state.own_background.as_ref(),
        };
        let mut restore = BTreeMap::new();
        let mut unshown = BTreeMap::new();
        let mut untouched = BTreeSet::new();
        let group = if !mixed {
            let takeover = own_background::take_over_group_with(input, &configured, |p| {
                self.platform.folder.exists(p).unwrap_or(true)
            });
            if takeover.step == own_background::GroupAction::Defer {
                return None;
            }
            self.state.own_background = takeover.snapshot;
            match takeover.step {
                own_background::GroupAction::Apply(step) => Some(step),
                _ => None,
            }
        } else {
            let initial = self.state.own_background.is_none();
            let takeover = own_background::take_over_mixed(input, &configured, |p| {
                self.platform.folder.exists(p).unwrap_or(true)
            });
            self.state.own_background = takeover.snapshot;
            restore = takeover.restore;
            unshown = takeover.unshown;
            untouched = takeover.untouched;
            if initial {
                for (d, v) in &changes {
                    if *v == AppliedBackground::Own && !untouched.contains(d) {
                        unshown.insert(d.clone(), own_background::Unshown::NoPicture);
                    }
                }
            }
            None
        };
        let affected: Vec<_> = group
            .as_ref()
            .map(|s| s.affected.keys().cloned().collect())
            .unwrap_or_else(|| changes.keys().cloned().collect());
        for d in &affected {
            if untouched.contains(d) {
                self.finish(d, &AppliedBackground::Own);
            } else {
                self.state.last_applied.unfinished.insert(d.clone());
                self.state.last_applied.backgrounds.remove(d);
                self.state.last_applied.own_missing.remove(d);
            }
        }
        if !self.save_state() {
            return None;
        }
        if let Some(step) = group {
            match self.restore_group(&step, round) {
                Ok(()) => self.recover_settings(desired, settings, round, outcomes),
                Err((error, _)) => Self::global_failure(&changes, settings, error, outcomes),
            }
            self.save_state();
            return None;
        }
        for (d, reason) in &unshown {
            if let Some(at) = settings.get(d) {
                Self::own_problem(at, Some(reason), outcomes);
            }
        }
        // A shared follower supplies the native look before customized targets.
        let lead = desired
            .iter()
            .filter(|(_, v)| matches!(v, AppliedBackground::Picture { .. }))
            .min_by_key(|(d, _)| {
                (
                    settings.get(*d).is_none_or(|at| at.display.is_some()),
                    (*d).clone(),
                )
            })
            .map(|(_, v)| v.clone());
        if !held
            && let Some(AppliedBackground::Picture { fit, fill, .. }) = lead
            && let Err(error) = self
                .platform
                .wallpaper
                .set_fit(fit)
                .and_then(|()| self.platform.wallpaper.set_color(fill))
        {
            Self::global_failure(&changes, settings, error, outcomes);
            return None;
        }
        let all_colors = settings.keys().all(|d| {
            desired
                .get(d)
                .or_else(|| self.state.last_applied.backgrounds.get(d))
                .is_some_and(|v| matches!(v, AppliedBackground::Color { .. }))
        });
        for (d, value) in &changes {
            let Some(at) = settings.get(d) else {
                continue;
            };
            let result = match value {
                AppliedBackground::Picture { path, .. } => self.platform.wallpaper.set_picture(d, path),
                AppliedBackground::Own => {
                    if let Some(path) = restore.get(d) {
                        self.platform.wallpaper.set_picture(d, path)
                    } else {
                        continue;
                    }
                }
                AppliedBackground::Color { .. } if all_colors => self.platform.wallpaper.clear_picture(d),
                AppliedBackground::Color { .. } => Ok(()),
            };
            match result {
                Ok(()) => {
                    match value {
                        AppliedBackground::Picture { path, .. } if held => self.finish(
                            d,
                            &AppliedBackground::Picture {
                                path: path.clone(),
                                fit: raw_actual_look.0,
                                fill: raw_actual_look.1,
                            },
                        ),
                        AppliedBackground::Color { .. } if all_colors => {}
                        _ => self.finish(d, value),
                    }
                    if *value == AppliedBackground::Own {
                        Self::own_problem(at, None, outcomes);
                    }
                }
                Err(error) => {
                    if let AppliedBackground::Picture { path, .. } = value {
                        let lasting = error.kind == FailureKind::Lasting
                            && (matches!(
                                error.cause,
                                FailureCause::Unsupported | FailureCause::AccessDenied
                            ) || (error.cause == FailureCause::NotFound
                                && self.platform.folder.exists(path) == Ok(false)));
                        if lasting {
                            if self.setting_background(at).mode == Mode::Slideshow {
                                self.save_state();
                                return Some((at.clone(), path.clone()));
                            }
                            outcomes.record(Problem::picture_failure(at.clone(), error.cause), error.kind);
                        } else {
                            outcomes.wallpaper(
                                at,
                                if error.kind == FailureKind::Lasting && error.cause == FailureCause::NotFound
                                {
                                    Failure::short_lived(error.cause)
                                } else {
                                    error
                                },
                            );
                        }
                    } else {
                        outcomes.wallpaper(at, error);
                    }
                    self.save_state();
                    return None;
                }
            }
        }
        if all_colors {
            let lead_color = desired
                .iter()
                .filter_map(|(d, v)| match v {
                    AppliedBackground::Color { value } => Some((d, *value)),
                    _ => None,
                })
                .min_by_key(|(d, _)| {
                    (
                        settings.get(*d).is_none_or(|at| at.display.is_some()),
                        (*d).clone(),
                    )
                })
                .map(|(_, v)| v);
            if !held
                && let Some(color) = lead_color
                && let Err(error) = self.platform.wallpaper.set_color(color)
            {
                Self::global_failure(&changes, settings, error, outcomes);
                return None;
            }
            for (d, value) in &changes {
                if matches!(value, AppliedBackground::Color { .. }) {
                    self.finish(
                        d,
                        &if held {
                            AppliedBackground::Color {
                                value: raw_actual_look.1,
                            }
                        } else {
                            value.clone()
                        },
                    );
                }
            }
        }
        self.save_state();
        None
    }

    fn own_problem(
        at: &BackgroundSetting,
        reason: Option<&own_background::Unshown>,
        outcomes: &mut Outcomes,
    ) {
        match reason {
            Some(own_background::Unshown::Spotlight) => {
                outcomes.record(Problem::SpotlightWasOn(at.clone()), FailureKind::Lasting)
            }
            Some(own_background::Unshown::Missing(_)) => {
                outcomes.record(Problem::OwnPictureMissing(at.clone()), FailureKind::Lasting)
            }
            _ => outcomes.clear(Check::OwnBackground(at.clone())),
        }
    }
    fn global_failure(
        changes: &BTreeMap<DisplayKey, AppliedBackground>,
        settings: &BTreeMap<DisplayKey, BackgroundSetting>,
        error: Failure,
        outcomes: &mut Outcomes,
    ) {
        for d in changes.keys() {
            if let Some(at) = settings.get(d) {
                outcomes.wallpaper(at, error);
            }
        }
    }
    fn recover_settings(
        &mut self,
        desired: &BTreeMap<DisplayKey, AppliedBackground>,
        settings: &BTreeMap<DisplayKey, BackgroundSetting>,
        round: &mut Round,
        outcomes: &mut Outcomes,
    ) {
        // Recovery remains indivisible across all connected Own displays.
        let at = BackgroundSetting::shared(settings.values().next().map_or(Theme::Light, |at| at.theme));
        let mut recovered = Outcomes::default();
        self.recover_own(desired, &at, round, &mut recovered);
        for (check, result) in recovered.checks {
            for setting in settings.values() {
                let mapped = match &check {
                    Check::OwnBackground(_) => Check::OwnBackground(setting.clone()),
                    Check::Wallpaper(_) => Check::Wallpaper(setting.clone()),
                    _ => check.clone(),
                };
                let result = result.as_ref().map(|(p, k)| {
                    (
                        match p {
                            Problem::OwnPictureMissing(_) => Problem::OwnPictureMissing(setting.clone()),
                            Problem::SpotlightWasOn(_) => Problem::SpotlightWasOn(setting.clone()),
                            Problem::WallpaperNotApplied(_) => Problem::WallpaperNotApplied(setting.clone()),
                            _ => p.clone(),
                        },
                        *k,
                    )
                });
                if matches!(mapped, Check::Wallpaper(_))
                    && result.is_some()
                    && !outcomes.wallpaper_failure.contains(setting)
                {
                    outcomes.wallpaper_failure.push(setting.clone());
                }
                outcomes.set(mapped, result);
            }
        }
    }
    fn finish(&mut self, display: &DisplayKey, value: &AppliedBackground) {
        self.state
            .last_applied
            .backgrounds
            .insert(display.clone(), value.clone());
        self.state.last_applied.unfinished.remove(display);
        self.state.last_applied.own_missing.remove(display);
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
        let mut ready = !pending.is_empty() && !outcomes.wallpaper_failure.contains(at);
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
