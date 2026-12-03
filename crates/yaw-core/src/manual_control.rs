//! Pure manual-switch and pause rules, evaluated with the supplied schedule and time zone.
//! Desired themes are independent of the desktop frozen by a pause; the engine applies outcomes.

use jiff::{SignedDuration, Timestamp, ZonedDateTime};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::appearance::Theme;
use crate::config::Schedule;
use crate::schedule;
use crate::state::{ManualSwitch, Pause};

/// The end rule chosen when pausing automatic changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum PauseKind {
    /// One hour of elapsed time, saturating at the supported timestamp limit.
    OneHour,
    /// The first scheduled switch after the moment of pausing.
    NextSwitch,
    /// No automatic end; only an explicit resume clears this pause.
    UntilResumed,
}

/// A manual-control command, independent of its UI source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Choose a theme until the next scheduled switch, preserving any active pause.
    SwitchNow(Theme),
    /// Clear the manual switch, preserving any active pause.
    BackToSchedule,
    /// Replace the pause, preserving any active manual switch.
    Pause(PauseKind),
    /// Clear the pause and request an immediate recheck.
    Resume,
}

/// An unchanged stored rule and its currently evaluated end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InEffect<T> {
    /// The original rule to retain in runtime state.
    pub rule: T,
    /// The exclusive end; `None` means no end in the supported timestamp range.
    pub until: Option<Timestamp>,
}

/// Desired theme and the rules still active at the supplied instant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Control {
    /// Desired theme, even while the on-screen theme is frozen by a pause.
    pub theme: Theme,
    /// Active manual switch, with its freshly evaluated end.
    pub manual_switch: Option<InEffect<ManualSwitch>>,
    /// Active pause; its presence freezes automatic theme and background changes.
    pub pause: Option<InEffect<Pause>>,
}

/// What the engine should apply after a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Apply {
    /// Recheck the desired theme and background immediately.
    Recheck,
    /// Apply this theme and its background once, leaving automatic changes paused.
    Once(Theme),
    /// Keep the theme and background frozen without applying anything now.
    Nothing,
}

/// Retained runtime rules and the engine's application decision after a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Outcome {
    /// Manual switch to persist, or `None` to discard a cleared or ended rule.
    pub manual_switch: Option<ManualSwitch>,
    /// Pause to persist, or `None` to discard a cleared or ended rule.
    pub pause: Option<Pause>,
    /// Application requested by the command; this module performs no application.
    pub apply: Apply,
}

/// Evaluate rules without applying anything or reading the clock.
///
/// Anchored ends are recomputed from their original instant in `now`'s time zone,
/// using the current schedule. Schedule edits and zone changes can move those ends.
/// A rule ends inclusively at its end instant, including after sleep; `None` means
/// no end. Callers retain the returned original rules and discard ended ones.
/// The desired theme is returned even while a pause freezes the on-screen theme.
pub fn control_at(
    schedule: &Schedule,
    manual_switch: Option<ManualSwitch>,
    pause: Option<Pause>,
    now: &ZonedDateTime,
) -> Control {
    let manual_switch =
        manual_switch.and_then(|rule| retain(rule, anchored_end(schedule, rule.since, now), now.timestamp()));
    let pause = pause.and_then(|rule| {
        let until = match rule {
            Pause::Timed { until } => Some(until),
            Pause::NextSwitch { since } => anchored_end(schedule, since, now),
            Pause::UntilResumed => None,
        };
        retain(rule, until, now.timestamp())
    });
    Control {
        theme: manual_switch.map_or_else(|| schedule::theme_at(schedule, now), |rule| rule.rule.theme),
        manual_switch,
        pause,
    }
}

/// Normalize incoming rules, perform a command, then normalize the resulting rules.
///
/// Pausing and resuming preserve an active manual switch's original anchor. While
/// paused, a theme command requests one application and leaves the pause in place.
/// A one-hour pause uses elapsed time; saturation at `Timestamp::MAX` may already
/// be ended at `now`, so the post-command normalization also discards it.
pub fn handle(
    action: Action,
    schedule: &Schedule,
    manual_switch: Option<ManualSwitch>,
    pause: Option<Pause>,
    now: &ZonedDateTime,
) -> Outcome {
    let control = control_at(schedule, manual_switch, pause, now);
    let mut manual_switch = control.manual_switch.map(|active| active.rule);
    let mut pause = control.pause.map(|active| active.rule);
    match action {
        Action::SwitchNow(theme) => {
            manual_switch = (theme != schedule::theme_at(schedule, now)).then_some(ManualSwitch {
                theme,
                since: now.timestamp(),
            });
        }
        Action::BackToSchedule => manual_switch = None,
        Action::Pause(kind) => {
            pause = Some(match kind {
                PauseKind::OneHour => Pause::Timed {
                    until: now
                        .timestamp()
                        .checked_add(SignedDuration::from_hours(1))
                        .unwrap_or(Timestamp::MAX),
                },
                PauseKind::NextSwitch => Pause::NextSwitch {
                    since: now.timestamp(),
                },
                PauseKind::UntilResumed => Pause::UntilResumed,
            });
        }
        Action::Resume => pause = None,
    }
    let control = control_at(schedule, manual_switch, pause, now);
    let apply = if control.pause.is_none() {
        Apply::Recheck
    } else {
        match action {
            Action::SwitchNow(_) | Action::BackToSchedule => Apply::Once(control.theme),
            Action::Pause(_) => Apply::Nothing,
            Action::Resume => Apply::Recheck,
        }
    };
    Outcome {
        manual_switch: control.manual_switch.map(|active| active.rule),
        pause: control.pause.map(|active| active.rule),
        apply,
    }
}

fn anchored_end(schedule: &Schedule, since: Timestamp, now: &ZonedDateTime) -> Option<Timestamp> {
    let anchor = since.to_zoned_datetime(now.time_zone().clone());
    schedule::next_switch(schedule, &anchor).map(|switch| switch.at)
}

fn retain<T>(rule: T, until: Option<Timestamp>, now: Timestamp) -> Option<InEffect<T>> {
    if until.is_none_or(|end| now < end) {
        Some(InEffect { rule, until })
    } else {
        None
    }
}
