//! Background preparation, partial completion and own-picture recovery.

use super::playback::{Round, supported};
use super::*;
use crate::appearance::{Color, Fit};
use crate::drawing::{self, Action, Entry, Kind, Look, Operation, Reading, Role, Value};
use crate::interfaces::{DrawFailure, Drawn, Failure, FailureCause, FailureKind, PictureFormat};
use crate::own_background;
use crate::state::{AppliedBackground, DisplayKey, OwnBackground, OwnFallback, WindowsRotation};

/// What a display's completion needs from its message (A14).
struct Done<'a> {
    entries: &'a BTreeMap<DisplayKey, Entry>,
    desired: &'a BTreeMap<DisplayKey, AppliedBackground>,
    fallbacks: &'a BTreeMap<DisplayKey, own_background::Unshown>,
    settings: &'a BTreeMap<DisplayKey, BackgroundSetting>,
    actual: Look,
}

/// A JPEG XR picture by its extension.
fn hdr_extension(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|v| v.to_str())
        .is_some_and(|v| v.eq_ignore_ascii_case(slideshow::HDR_EXTENSION))
}

/// HDR by extension or by this message's header check: never drawn (DESIGN.md §5.3).
fn is_hdr(path: &std::path::Path, round: &Round) -> bool {
    hdr_extension(path) || round.formats.get(path) == Some(&PictureFormat::JpegXr)
}

/// A missing display or drawn file is retried: Lasting/NotFound becomes short-lived.
fn short_lived_not_found(error: Failure) -> Failure {
    if error.kind == FailureKind::Lasting && error.cause == FailureCause::NotFound {
        Failure::short_lived(error.cause)
    } else {
        error
    }
}

impl<T: SystemTheme, W: Wallpaper + DisplayNames, F: PictureFolder + Drawing, S: Store, R: Random>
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
        // Span works while no connected display has own settings for the theme (DESIGN.md §5.3).
        let span_works = {
            let bg = self.background(theme);
            bg.source == Source::Picture
                && bg.mode == Mode::Slideshow
                && bg.picture_slideshow.fit == Fit::Span
                && settings.values().all(|at| at.display.is_none())
        };
        let different = followers.len() >= 2 && self.different(theme) && !span_works;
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
                round.formats.insert(path.clone(), format);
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
        // A1: beside own settings a Span picture shows as Fill; the configuration keeps Span.
        let mut desired = desired.clone();
        if settings.values().any(|at| at.display.is_some()) {
            for value in desired.values_mut() {
                if let AppliedBackground::Picture { fit, .. } = value
                    && *fit == Fit::Span
                {
                    *fit = Fit::Fill;
                }
            }
        }
        // A2: changes; with a held display, a same-path HDR look change isn't one (cpu's rule, kept for HDR).
        let held = settings.keys().any(|d| !desired.contains_key(d));
        let all_own = !held && desired.values().all(|v| *v == AppliedBackground::Own);
        let mut changes = own_background::changes(&desired, &self.state.last_applied.backgrounds);
        if held {
            let last = &self.state.last_applied.backgrounds;
            changes.retain(|d, v| {
                !matches!((&*v, last.get(d)), (AppliedBackground::Picture { path, .. }, Some(AppliedBackground::Picture { path: old, .. })) if path == old && is_hdr(path, round))
            });
        }
        // A3: pending "Don't change" displays; only a missing picture whose fallback is shown waits.
        let mut pending_shown = BTreeMap::new();
        if !all_own && let Some(saved) = &self.state.own_background {
            let saved_color = saved.color;
            let mut pending = Vec::new();
            // A finished "Don't change" display shows the saved color under Spotlight: its problem is derived again
            // after a restart (no file is probed for it).
            if saved.rotation == Some(WindowsRotation::Spotlight) {
                for (d, value) in &desired {
                    if *value == AppliedBackground::Own
                        && self.state.last_applied.backgrounds.get(d) == Some(&AppliedBackground::Own)
                        && let Some(at) = settings.get(d)
                    {
                        Self::own_problem(at, Some(&own_background::Unshown::Spotlight), outcomes);
                    }
                }
            }
            for (d, value) in &desired {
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
                if let own_background::Unshown::Missing(picture) = &reason
                    && self.state.last_applied.own_missing.get(&d)
                        == Some(&OwnFallback {
                            picture: picture.clone(),
                            color: saved_color,
                        })
                {
                    changes.remove(&d);
                    pending_shown.insert(d, reason);
                }
            }
        }
        // A4: is there work?
        self.candidates.retain(|d| settings.contains_key(d));
        let discovery_due = self.discovery && !all_own;
        let candidate_due = !all_own && self.candidates.iter().any(|d| desired.contains_key(d));
        if changes.is_empty() && !discovery_due && !candidate_due {
            if all_own {
                self.recover_settings(&desired, settings, round, outcomes);
            }
            return None;
        }
        if all_own && self.state.own_background.is_none() {
            for d in changes.keys() {
                self.finish(d, &AppliedBackground::Own);
            }
            self.recover_settings(&desired, settings, round, outcomes);
            return None;
        }
        // A5: one reading.
        let raw_screen = match self.platform.wallpaper.current() {
            Ok(screen) => screen,
            Err(error) => {
                if !changes.is_empty() {
                    Self::global_failure(&changes, settings, error, outcomes);
                }
                return None;
            }
        };
        let actual = Look {
            fit: raw_screen.fit,
            color: raw_screen.color,
        };
        // A6: drawn displays found on this reading are redrawn, or kept as candidates.
        let barrier = held && raw_screen.fit == Fit::Span;
        let drawn_on: BTreeSet<DisplayKey> = raw_screen
            .pictures
            .iter()
            .filter(|(d, p)| {
                settings.contains_key(*d) && p.as_deref().is_some_and(|p| self.platform.folder.is_drawn(p))
            })
            .map(|(d, _)| d.clone())
            .collect();
        let mut reshows = BTreeSet::new();
        if discovery_due {
            for d in &drawn_on {
                if desired.contains_key(d) && !changes.contains_key(d) && !barrier {
                    reshows.insert(d.clone());
                } else {
                    self.candidates.insert(d.clone());
                }
            }
            self.candidates.retain(|d| drawn_on.contains(d));
            self.discovery = false;
        }
        let due: Vec<_> = self
            .candidates
            .iter()
            .filter(|d| desired.contains_key(*d))
            .cloned()
            .collect();
        for d in due {
            if changes.contains_key(&d) || !drawn_on.contains(&d) {
                self.candidates.remove(&d);
            } else if !barrier {
                self.candidates.remove(&d);
                reshows.insert(d);
            }
        }
        // A re-shown "Don't change" display shows the saved color again while it still can't show its picture.
        let mut fallbacks: BTreeMap<DisplayKey, own_background::Unshown> = BTreeMap::new();
        let own_reshows: Vec<_> = reshows
            .iter()
            .filter(|d| desired.get(*d) == Some(&AppliedBackground::Own))
            .cloned()
            .collect();
        for d in own_reshows {
            let reason = if let Some(reason) = pending_shown.get(&d) {
                Some(reason.clone())
            } else if self.state.last_applied.backgrounds.get(&d) == Some(&AppliedBackground::Own)
                && !self.state.last_applied.unfinished.contains(&d)
                && let Some(saved) = &self.state.own_background
            {
                own_background::unshown(saved, &d, |p| self.platform.folder.exists(p).unwrap_or(true))
            } else {
                None
            };
            match reason {
                Some(reason) => {
                    fallbacks.insert(d, reason);
                }
                None => {
                    reshows.remove(&d);
                }
            }
        }
        if changes.is_empty() && reshows.is_empty() {
            return None;
        }
        // A7: the ownership reading; drawn files and unfinished displays are never the user's.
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
            !drawn_on.contains(d) && !self.state.last_applied.unfinished.contains(d) && !(self.state.own_background.is_some() && raw_screen.rotation.is_none() && self.state.last_applied.backgrounds.values().any(|v| matches!((&*picture,v), (Some(p),AppliedBackground::Picture { path,.. }) if p == path)))
        });
        let mixed = !all_own && desired.values().any(|v| *v == AppliedBackground::Own);
        if (unfinished || mixed || (finished_own && finished_yaw))
            && let Some(saved) = &self.state.own_background
        {
            ownership_screen.fit = saved.fit;
            ownership_screen.color = saved.color;
            ownership_screen.rotation = saved.rotation.clone();
        }
        // A8: takeover.
        let configured = own_background::ConfiguredPictures::from_config(&self.config);
        let input = own_background::GroupInput {
            changes: &changes,
            screen: &ownership_screen,
            last_applied: &self.state.last_applied,
            saved: self.state.own_background.as_ref(),
        };
        let mut restore = BTreeMap::new();
        let mut untouched = BTreeSet::new();
        if !mixed {
            let takeover = own_background::take_over_group_with(input, &configured, |p| {
                self.platform.folder.exists(p).unwrap_or(true)
            });
            if takeover.step == own_background::GroupAction::Defer {
                return None;
            }
            self.state.own_background = takeover.snapshot;
            if let own_background::GroupAction::Apply(step) = takeover.step {
                let affected = step.affected.keys().cloned().collect();
                self.mark(&affected);
                if !self.save_state() {
                    return None;
                }
                match self.restore_group(&step, round) {
                    Ok(()) => self.recover_settings(&desired, settings, round, outcomes),
                    Err((error, _)) => Self::global_failure(&changes, settings, error, outcomes),
                }
                self.save_state();
                return None;
            }
        } else {
            let initial = self.state.own_background.is_none();
            let takeover = own_background::take_over_mixed(input, &configured, |p| {
                self.platform.folder.exists(p).unwrap_or(true)
            });
            self.state.own_background = takeover.snapshot;
            restore = takeover.restore;
            untouched = takeover.untouched;
            let mut unshown = takeover.unshown;
            if initial {
                for (d, v) in &changes {
                    if *v == AppliedBackground::Own && !untouched.contains(d) {
                        unshown.insert(d.clone(), own_background::Unshown::NoPicture);
                    }
                }
            }
            fallbacks.extend(unshown);
        }
        let saved_color = self
            .state
            .own_background
            .as_ref()
            .map_or(actual.color, |s| s.color);
        // A9-A11: decide and draw; a setting whose source can't be drawn is held and the decision made again.
        let mut drawn_files: BTreeMap<DisplayKey, (Drawn, PathBuf)> = BTreeMap::new();
        let mut failed_reshows = BTreeSet::new();
        let (plan, entries) = loop {
            // (display, source, failure, the display's operation was a re-show)
            let mut failure: Option<(DisplayKey, PathBuf, Failure, bool)> = None;
            for (d, value) in &desired {
                if let AppliedBackground::Picture { path, .. } = value
                    && !hdr_extension(path)
                    && !round.formats.contains_key(path)
                {
                    match self.platform.folder.check(path) {
                        Ok(format) => {
                            round.formats.insert(path.clone(), format);
                        }
                        Err(error) => {
                            failure = Some((d.clone(), path.clone(), error, reshows.contains(d)));
                            break;
                        }
                    }
                }
            }
            if failure.is_none() {
                let entries = self.drawing_entries(
                    settings,
                    &desired,
                    &changes,
                    &reshows,
                    &restore,
                    &fallbacks,
                    saved_color,
                    &raw_screen,
                    &drawn_on,
                    round,
                );
                let plan = drawing::decide(&drawing::Input {
                    displays: entries.clone(),
                    actual,
                });
                for (d, operation) in &plan.operations {
                    let Action::Draw(drawing) = &operation.action else {
                        continue;
                    };
                    if drawn_files.get(d).is_some_and(|(done, _)| done == drawing) {
                        continue;
                    }
                    let shown = raw_screen.pictures.get(d).cloned().flatten();
                    match self.platform.folder.draw(d, drawing, shown.as_deref()) {
                        Ok(file) => {
                            drawn_files.insert(d.clone(), (drawing.clone(), file));
                        }
                        Err(DrawFailure::Picture(error)) => {
                            if let Drawn::Picture { path, .. } = drawing {
                                failure =
                                    Some((d.clone(), path.clone(), error, operation.kind == Kind::Reshow));
                            }
                            break;
                        }
                        Err(DrawFailure::Output(error)) => {
                            let error = short_lived_not_found(error);
                            for (d, operation) in &plan.operations {
                                if operation.kind == Kind::Preserve || operation.action == Action::Defer {
                                    continue;
                                }
                                if operation.kind == Kind::Reshow {
                                    failed_reshows.insert(d.clone());
                                }
                                if let Some(at) = settings.get(d) {
                                    outcomes.wallpaper(at, error);
                                }
                            }
                            self.mark(&failed_reshows);
                            self.save_state();
                            return None;
                        }
                    }
                }
                if failure.is_none() {
                    break (plan, entries);
                }
            }
            // A source that can't be drawn: a slideshow skips the picture; otherwise the setting is held.
            let (d, path, error, reshow) = failure?;
            let at = settings.get(&d).cloned()?;
            if reshow {
                failed_reshows.insert(d.clone());
            }
            let slideshow = self.setting_background(&at).mode == Mode::Slideshow;
            if error.kind == FailureKind::Lasting {
                if slideshow {
                    self.mark(&failed_reshows);
                    self.save_state();
                    return Some((at, path));
                }
                outcomes.record(
                    Problem::picture_failure(at.clone(), error.cause),
                    FailureKind::Lasting,
                );
            } else if slideshow {
                outcomes.wallpaper(&at, error);
            } else {
                outcomes.record(
                    Problem::picture_failure(at.clone(), error.cause),
                    FailureKind::ShortLived,
                );
            }
            let members: Vec<_> = settings
                .iter()
                .filter(|(_, s)| **s == at)
                .map(|(d, _)| d.clone())
                .collect();
            for d in members {
                desired.remove(&d);
                changes.remove(&d);
                reshows.remove(&d);
            }
        };
        // A12: marks before the first call; a deferred missing-picture fallback is marked too.
        let mut marked: BTreeSet<DisplayKey> = plan
            .operations
            .iter()
            .filter(|(d, o)| {
                (o.kind != Kind::Preserve && o.action != Action::Defer)
                    || (o.kind == Kind::Change
                        && entries
                            .get(*d)
                            .is_some_and(|e| matches!(e.value, Value::Fallback(_))))
            })
            .map(|(d, _)| d.clone())
            .collect();
        marked.extend(failed_reshows.iter().cloned());
        self.mark(&marked);
        for d in &untouched {
            if desired.contains_key(d) {
                self.finish(d, &AppliedBackground::Own);
            }
        }
        for (d, entry) in &entries {
            if entry.role == Role::Change
                && matches!(entry.value, Value::Fallback(_))
                && let (Some(at), Some(reason)) = (settings.get(d), fallbacks.get(d))
            {
                Self::own_problem(at, Some(reason), outcomes);
            }
        }
        if !self.save_state() {
            return None;
        }
        // A13: calls, each completed (A14) after its own setter.
        let done = Done {
            entries: &entries,
            desired: &desired,
            fallbacks: &fallbacks,
            settings,
            actual,
        };
        let active: Vec<_> = plan
            .operations
            .iter()
            .filter(|(_, o)| o.kind != Kind::Preserve && o.action != Action::Defer)
            .filter_map(|(d, _)| settings.get(d).cloned())
            .collect();
        let general = |error: Failure, outcomes: &mut Outcomes| {
            for at in &active {
                outcomes.wallpaper(at, error);
            }
        };
        if let Some(fit) = plan.fit
            && let Err(error) = self.platform.wallpaper.set_fit(fit)
        {
            general(error, outcomes);
            self.save_state();
            return None;
        }
        for (d, operation) in &plan.operations {
            let Action::Draw(drawing @ Drawn::Color(_)) = &operation.action else {
                continue;
            };
            let Some((_, file)) = drawn_files.get(d).filter(|(drawn, _)| drawn == drawing) else {
                continue;
            };
            if let Err(error) = self.platform.wallpaper.set_picture(d, file) {
                general(error, outcomes);
                self.save_state();
                return None;
            }
            self.complete(d, operation, &done, outcomes);
        }
        if let Some(color) = plan.color
            && let Err(error) = self.platform.wallpaper.set_color(color)
        {
            general(error, outcomes);
            self.save_state();
            return None;
        }
        // Under Span one call sets the picture on every display, then Span is set again: Windows doesn't
        // span a picture set one display at a time, and after such pictures it ends up on Fill even when
        // one call then sets them all (DESIGN.md §5.3).
        let span_group = if plan.fit == Some(Fit::Span) {
            let natives: Vec<_> = plan
                .operations
                .iter()
                .filter_map(|(d, o)| match &o.action {
                    Action::Native(path) => Some((d, path)),
                    _ => None,
                })
                .collect();
            match natives.first() {
                Some((_, path)) if natives.iter().all(|(_, p)| p == path) => {
                    Some(natives.iter().map(|(d, _)| (*d).clone()).collect::<Vec<_>>())
                }
                _ => None,
            }
        } else {
            None
        };
        for (d, operation) in &plan.operations {
            let group = span_group.as_ref().filter(|members| members.contains(d));
            if group.is_some_and(|members| members.first() != Some(d)) {
                // Already set and completed with the group's first display.
                continue;
            }
            let Some(at) = settings.get(d) else {
                continue;
            };
            let (result, source) = match &operation.action {
                Action::Native(path) | Action::NativeActualLook(path) => {
                    let source = matches!(entries.get(d).map(|e| &e.value), Some(Value::Picture { .. }));
                    let result = match group {
                        Some(members) => self.platform.wallpaper.set_picture_everywhere(members, path),
                        None => self.platform.wallpaper.set_picture(d, path),
                    };
                    (result, source.then(|| path.clone()))
                }
                Action::Draw(drawing @ Drawn::Picture { .. }) => {
                    let Some((_, file)) = drawn_files.get(d).filter(|(drawn, _)| drawn == drawing) else {
                        continue;
                    };
                    (
                        self.platform
                            .wallpaper
                            .set_picture(d, file)
                            .map_err(short_lived_not_found),
                        None,
                    )
                }
                _ => continue,
            };
            match result {
                Ok(()) => match group {
                    Some(members) => {
                        if let Err(error) = self.platform.wallpaper.set_fit(Fit::Span) {
                            general(error, outcomes);
                            self.save_state();
                            return None;
                        }
                        for g in members {
                            if let Some(own) = plan.operations.get(g) {
                                self.complete(g, own, &done, outcomes);
                            }
                        }
                    }
                    None => self.complete(d, operation, &done, outcomes),
                },
                Err(error) => {
                    if let Some(path) = source {
                        let lasting = error.kind == FailureKind::Lasting
                            && (matches!(
                                error.cause,
                                FailureCause::Unsupported | FailureCause::AccessDenied
                            ) || (error.cause == FailureCause::NotFound
                                && self.platform.folder.exists(&path) == Ok(false)));
                        if lasting {
                            if self.setting_background(at).mode == Mode::Slideshow {
                                self.save_state();
                                return Some((at.clone(), path));
                            }
                            outcomes.record(Problem::picture_failure(at.clone(), error.cause), error.kind);
                        } else {
                            outcomes.wallpaper(at, short_lived_not_found(error));
                        }
                    } else {
                        outcomes.wallpaper(at, error);
                    }
                    self.save_state();
                    return None;
                }
            }
        }
        let clears: Vec<_> = plan
            .operations
            .iter()
            .filter(|(_, o)| o.action == Action::Clear)
            .collect();
        for (d, _) in &clears {
            if let Err(error) = self.platform.wallpaper.clear_picture(d) {
                if let Some(at) = settings.get(*d) {
                    outcomes.wallpaper(at, error);
                }
                self.save_state();
                return None;
            }
        }
        if let Some(color) = plan.native_color
            && let Err(error) = self.platform.wallpaper.set_color(color)
        {
            general(error, outcomes);
            self.save_state();
            return None;
        }
        for (d, operation) in clears {
            self.complete(d, operation, &done, outcomes);
        }
        self.save_state();
        None
    }

    /// cpu's mark before a display's call: unfinished, without a last-applied value or a fallback marker.
    fn mark(&mut self, displays: &BTreeSet<DisplayKey>) {
        for d in displays {
            self.state.last_applied.unfinished.insert(d.clone());
            self.state.last_applied.backgrounds.remove(d);
            self.state.last_applied.own_missing.remove(d);
        }
    }

    /// A14: what a display's successful setter finishes.
    fn complete(&mut self, d: &DisplayKey, operation: &Operation, done: &Done<'_>, outcomes: &mut Outcomes) {
        if operation.kind == Kind::Preserve {
            return;
        }
        let Some(entry) = done.entries.get(d) else {
            return;
        };
        match &entry.value {
            Value::Picture { path, .. } if matches!(operation.action, Action::NativeActualLook(_)) => self
                .finish(
                    d,
                    &AppliedBackground::Picture {
                        path: path.clone(),
                        fit: done.actual.fit,
                        fill: done.actual.color,
                    },
                ),
            Value::Picture { .. } | Value::Color(_) => {
                if let Some(value) = done.desired.get(d) {
                    self.finish(d, value);
                }
            }
            Value::Restore(_) => {
                self.finish(d, &AppliedBackground::Own);
                if let Some(at) = done.settings.get(d) {
                    Self::own_problem(at, None, outcomes);
                }
            }
            Value::Fallback(color) => match done.fallbacks.get(d) {
                Some(own_background::Unshown::Missing(picture)) => {
                    self.state.last_applied.own_missing.insert(
                        d.clone(),
                        OwnFallback {
                            picture: picture.clone(),
                            color: *color,
                        },
                    );
                }
                _ => self.finish(d, &AppliedBackground::Own),
            },
            Value::Own | Value::Unknown => {}
        }
    }

    /// A9: one decision entry per connected display.
    #[allow(clippy::too_many_arguments)]
    fn drawing_entries(
        &self,
        settings: &BTreeMap<DisplayKey, BackgroundSetting>,
        desired: &BTreeMap<DisplayKey, AppliedBackground>,
        changes: &BTreeMap<DisplayKey, AppliedBackground>,
        reshows: &BTreeSet<DisplayKey>,
        restore: &BTreeMap<DisplayKey, PathBuf>,
        fallbacks: &BTreeMap<DisplayKey, own_background::Unshown>,
        saved_color: Color,
        screen: &OwnBackground,
        drawn_on: &BTreeSet<DisplayKey>,
        round: &Round,
    ) -> BTreeMap<DisplayKey, Entry> {
        let mut entries = BTreeMap::new();
        for (d, at) in settings {
            let last = self.state.last_applied.backgrounds.get(d);
            let finished = !self.state.last_applied.unfinished.contains(d);
            let (value, target) = match desired.get(d) {
                Some(AppliedBackground::Picture { path, fit, fill }) => (
                    Value::Picture {
                        path: path.clone(),
                        look: Look {
                            fit: *fit,
                            color: *fill,
                        },
                        hdr: is_hdr(path, round),
                    },
                    true,
                ),
                Some(AppliedBackground::Color { value }) => (Value::Color(*value), true),
                Some(AppliedBackground::Own) => (
                    if let Some(path) = restore.get(d) {
                        Value::Restore(path.clone())
                    } else if fallbacks.contains_key(d) {
                        Value::Fallback(saved_color)
                    } else {
                        Value::Own
                    },
                    true,
                ),
                None => (
                    match last {
                        Some(AppliedBackground::Picture { path, fit, fill }) if finished => Value::Picture {
                            path: path.clone(),
                            look: Look {
                                fit: *fit,
                                color: *fill,
                            },
                            hdr: hdr_extension(path),
                        },
                        Some(AppliedBackground::Color { value }) if finished => Value::Color(*value),
                        Some(AppliedBackground::Own) if finished => Value::Own,
                        _ => Value::Unknown,
                    },
                    false,
                ),
            };
            let role = if changes.contains_key(d) && value != Value::Own {
                Role::Change
            } else if reshows.contains(d) {
                Role::Reshow
            } else {
                Role::Keep
            };
            let same_path = role == Role::Change
                && matches!((&value, last), (Value::Picture { path, .. }, Some(AppliedBackground::Picture { path: old, .. })) if path == old);
            let reading = match screen.pictures.get(d) {
                Some(None) => Reading::Nothing,
                Some(Some(_)) if drawn_on.contains(d) => Reading::Drawn,
                Some(Some(p)) => Reading::Picture {
                    last_applied: matches!(last, Some(AppliedBackground::Picture { path, .. }) if path == p),
                },
                None => Reading::Picture { last_applied: false },
            };
            entries.insert(
                d.clone(),
                Entry {
                    value,
                    role,
                    target,
                    follower: at.display.is_none(),
                    same_path,
                    reading,
                },
            );
        }
        entries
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
                Ok(mut current) => {
                    current
                        .pictures
                        .retain(|_, p| !p.as_deref().is_some_and(|p| self.platform.folder.is_drawn(p)));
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
