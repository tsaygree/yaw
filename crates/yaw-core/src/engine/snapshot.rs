//! Pure presentation of the evaluated engine model.
use super::*;
use crate::config::TimeOfDay;
use crate::contract::{Snapshot, Status, ThemeView};
use crate::schedule;
use crate::state::Pause;

impl<T: SystemTheme, W: Wallpaper + DisplayNames, F: PictureFolder + Drawing, S: Store, R: Random>
    Engine<T, W, F, S, R>
{
    /// Read the presentation model without advancing the engine or querying the platform.
    pub fn snapshot(&self, now: &ZonedDateTime) -> Snapshot {
        Snapshot {
            version: env!("CARGO_PKG_VERSION").into(),
            time: TimeOfDay::new(now.hour().unsigned_abs(), now.minute().unsigned_abs())
                .unwrap_or(self.config.schedule.light_start),
            config: self.config.clone(),
            status: self.status(now),
            light: self.theme_view(Theme::Light),
            dark: self.theme_view(Theme::Dark),
            displays: self.display_views(),
            problems: self.problems.current().map(Into::into).collect(),
            capabilities: self.capabilities,
            revision: 0,
        }
    }

    fn theme_view(&self, theme: Theme) -> ThemeView {
        let bg = self.background(theme);
        ThemeView {
            current: super::displays::current_of(bg, self.position(theme)),
            pictures: if bg.source == Source::Picture && bg.mode == Mode::Slideshow {
                self.playback(theme).pictures
            } else {
                None
            },
        }
    }

    fn status(&self, now: &ZonedDateTime) -> Status {
        let control = manual_control::control_at(
            &self.config.schedule,
            self.state.manual_switch,
            self.state.pause,
            now,
        );
        let theme = if control.pause.is_some() {
            self.state.last_applied.theme.unwrap_or(control.theme)
        } else {
            control.theme
        };
        let name = theme_name(theme);
        let manual = control.manual_switch.is_some();
        let (text, tray) = if let Some(pause) = control.pause {
            let wording = match pause.rule {
                Pause::UntilResumed => "until you resume".into(),
                Pause::NextSwitch { .. } => pause.until.map_or_else(
                    || "until the next switch".into(),
                    |at| format!("until the next switch at {}", clock(at, now)),
                ),
                Pause::Timed { until } => format!("until {}", clock(until, now)),
            };
            (
                format!("Paused {wording}. {name} and the current background stay as they are."),
                format!("{name}, paused {wording}"),
            )
        } else {
            let event = if let Some(rule) = control.manual_switch {
                rule.until.and_then(|at| {
                    let end = at.to_zoned_datetime(now.time_zone().clone());
                    let theme = schedule::theme_at(&self.config.schedule, &end);
                    if theme != control.theme {
                        Some(schedule::Switch { at, theme })
                    } else {
                        schedule::next_switch(&self.config.schedule, &end)
                    }
                })
            } else {
                schedule::next_switch(&self.config.schedule, now)
            };
            match (manual, event) {
                (true, Some(event)) => {
                    let time = clock(event.at, now);
                    let duration = duration(event.at, now.timestamp());
                    let other = theme_name(event.theme);
                    (
                        format!("{name} now, switched manually. {other} returns at {time}, in {duration}."),
                        format!("{name} until {time} (manual)"),
                    )
                }
                (false, Some(event)) => {
                    let time = clock(event.at, now);
                    let duration = duration(event.at, now.timestamp());
                    let other = theme_name(event.theme);
                    (
                        format!("{name} now. {other} starts at {time}, in {duration}."),
                        format!("{name} until {time}"),
                    )
                }
                (true, None) => (
                    format!("{name} now, switched manually."),
                    format!("{name} (manual)"),
                ),
                (false, None) => (format!("{name} now."), name.into()),
            }
        };
        Status {
            theme,
            manual,
            paused: control.pause.is_some(),
            text,
            tray,
        }
    }
}

fn theme_name(theme: Theme) -> &'static str {
    match theme {
        Theme::Light => "Light",
        Theme::Dark => "Dark",
    }
}

fn clock(at: Timestamp, now: &ZonedDateTime) -> String {
    let local = at.to_zoned_datetime(now.time_zone().clone());
    format!("{:02}:{:02}", local.hour(), local.minute())
}

fn duration(at: Timestamp, now: Timestamp) -> String {
    let nanos = (at.as_nanosecond() - now.as_nanosecond()).max(0);
    let minute = 60_000_000_000_i128;
    let minutes = (nanos + minute - 1) / minute;
    if minutes < 60 {
        format!("{minutes} min")
    } else {
        format!("{} h {} min", minutes / 60, minutes % 60)
    }
}
