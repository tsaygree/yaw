//! Daily wall-clock schedule rules, using only the supplied instant and time zone.
//! Skipped starts apply at the clock jump; repeated starts apply on their first pass.

use jiff::civil::{DateTime, Time};
use jiff::tz::{AmbiguousOffset, Offset, TimeZone};
use jiff::{Timestamp, ToSpan, ZonedDateTime};

use crate::appearance::Theme;
use crate::config::{Schedule, TimeOfDay};

/// An actual change of the schedule's effective theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Switch {
    /// The absolute instant of the change.
    pub at: Timestamp,
    /// The theme effective from that instant, inclusively.
    pub theme: Theme,
}

/// Returns the theme effective at `now`, evaluated in the zone carried by `now`.
pub fn theme_at(schedule: &Schedule, now: &ZonedDateTime) -> Theme {
    let times = normalized_times(schedule);
    current_theme(&starts(times, now), times, now)
}

/// Returns the first theme change strictly after `now`, in its supplied time zone.
/// Returns `None` when the supported timestamp range has no remaining switch.
pub fn next_switch(schedule: &Schedule, now: &ZonedDateTime) -> Option<Switch> {
    let times = normalized_times(schedule);
    let starts = starts(times, now);
    let current = current_theme(&starts, times, now);
    let mut future = starts
        .into_iter()
        .filter(|start| start.at > now.timestamp())
        .peekable();
    while let Some(mut start) = future.next() {
        // Only the last civil start at a shared instant is observable.
        while future.peek().is_some_and(|next| next.at == start.at) {
            if let Some(next) = future.next() {
                start = next;
            }
        }
        if start.theme != current {
            return Some(start);
        }
    }
    None
}

fn civil_time(time: TimeOfDay) -> Option<Time> {
    Time::new(
        i8::try_from(time.hour()).ok()?,
        i8::try_from(time.minute()).ok()?,
        0,
        0,
    )
    .ok()
}

fn normalized_times(schedule: &Schedule) -> (Time, Time) {
    if schedule.light_start != schedule.dark_start
        && let (Some(light), Some(dark)) = (civil_time(schedule.light_start), civil_time(schedule.dark_start))
    {
        return (light, dark);
    }
    // These compile-time checked constants are the whole default pair.
    (Time::constant(7, 0, 0, 0), Time::constant(19, 0, 0, 0))
}

fn wall_clock_theme((light, dark): (Time, Time), now: Time) -> Theme {
    let is_light = if light < dark {
        light <= now && now < dark
    } else {
        light <= now || now < dark
    };
    if is_light { Theme::Light } else { Theme::Dark }
}

fn current_theme(starts: &[Switch], times: (Time, Time), now: &ZonedDateTime) -> Theme {
    starts
        .iter()
        .rev()
        .find(|start| start.at <= now.timestamp())
        .map_or_else(|| wall_clock_theme(times, now.time()), |start| start.theme)
}

fn starts((light, dark): (Time, Time), now: &ZonedDateTime) -> Vec<Switch> {
    let pair = if light < dark {
        [(light, Theme::Light), (dark, Theme::Dark)]
    } else {
        [(dark, Theme::Dark), (light, Theme::Light)]
    };
    let mut starts = Vec::with_capacity(20);
    // Offsets can reach ±25:59:59 and a jump can skip a civil period. This
    // bounded window retains the previous effective start and next real change.
    for day in -4..=5 {
        let Ok(date) = now.date().checked_add(day.days()) else {
            continue;
        };
        for (time, theme) in pair {
            if let Some(at) = resolve_start(now.time_zone(), date.to_datetime(time)) {
                starts.push(Switch { at, theme });
            }
        }
    }
    starts
}

enum Reading {
    Below,
    At(Timestamp),
    Above,
}

impl Reading {
    fn saturated(self) -> Option<Timestamp> {
        match self {
            Self::Below => Some(Timestamp::MIN),
            Self::At(at) => Some(at),
            Self::Above => None,
        }
    }
}

fn reading(datetime: DateTime, offset: Offset) -> Reading {
    match offset.to_timestamp(datetime) {
        Ok(at) => Reading::At(at),
        Err(_) if datetime < offset.to_datetime(Timestamp::MIN) => Reading::Below,
        Err(_) => Reading::Above,
    }
}

fn resolve_start(zone: &TimeZone, datetime: DateTime) -> Option<Timestamp> {
    match zone.to_ambiguous_timestamp(datetime).offset() {
        AmbiguousOffset::Unambiguous { offset } => reading(datetime, offset).saturated(),
        AmbiguousOffset::Fold { before, .. } => reading(datetime, before).saturated(),
        AmbiguousOffset::Gap { before, after } => {
            let lower = match reading(datetime, after) {
                Reading::Above => return None,
                Reading::At(at) => at,
                // Includes a jump exactly at MIN, invisible to strict following().
                Reading::Below if zone.to_offset(Timestamp::MIN) == after => {
                    return Some(Timestamp::MIN);
                }
                Reading::Below => Timestamp::MIN,
            };
            zone.following(lower)
                .next()
                .map(|transition| transition.timestamp())
                .or_else(|| reading(datetime, before).saturated())
        }
    }
}
