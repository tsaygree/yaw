#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! Properties of the engine (DESIGN.md §4.2, §5.4): the next check is always in the future and at most
//! a minute away; a check that finds nothing new changes and writes nothing; the snapshot and the
//! unfinished marks are on disk before any wallpaper change, and every wallpaper change of a message
//! comes before its theme.
//!
//! The engine is imported inside each property (its macros too). All data is synthetic; zones are UTC,
//! fixed offsets or POSIX rules (no zone database). No failures are scripted here.

#[macro_use]
mod engine_support;

use std::collections::BTreeMap;

use engine_support::*;
use jiff::tz::{self, TimeZone};
use jiff::{SignedDuration, Timestamp};
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;
use yaw_core::appearance::Theme;
use yaw_core::config::{Background, Config, Mode, Schedule, Source, TimeOfDay};
use yaw_core::fakes::Call;
use yaw_core::state::{AppliedBackground, DisplayKey, ManualSwitch, OwnBackground, Pause, Shown, State};

// ---------------------------------------------------------------------------------------------
// Generators (existing APIs only)
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Own,
    Color,
    Picture,
    Slides,
    ColorSlides,
    NoPicture,
    NoFolder,
    NoColors,
}

fn background(kind: Kind) -> Background {
    match kind {
        Kind::Own => own_bg(),
        Kind::Color => color_bg(C_NEW),
        Kind::Picture => picture_bg(P),
        Kind::Slides => slides_bg(DAY),
        Kind::ColorSlides => color_slides_bg(&[C_LIGHT, C_DARK]),
        Kind::NoPicture => {
            let mut background = own_bg();
            background.source = Source::Picture;
            background.mode = Mode::Single;
            background
        }
        Kind::NoFolder => {
            let mut background = slides_bg(DAY);
            background.picture_slideshow.folder = None;
            background
        }
        Kind::NoColors => color_slides_bg(&[]),
    }
}

fn any_kind() -> impl Strategy<Value = Kind> {
    prop_oneof![
        Just(Kind::Own),
        Just(Kind::Color),
        Just(Kind::Picture),
        Just(Kind::Slides),
        Just(Kind::ColorSlides),
        Just(Kind::NoPicture),
        Just(Kind::NoFolder),
        Just(Kind::NoColors),
    ]
}

/// Backgrounds YAW applies (a value that changes the desktop).
fn applied_kind() -> impl Strategy<Value = Kind> {
    prop_oneof![
        Just(Kind::Color),
        Just(Kind::Picture),
        Just(Kind::Slides),
        Just(Kind::ColorSlides),
    ]
}

/// Two start times at minute precision, Light first.
fn schedule_strategy() -> impl Strategy<Value = Schedule> {
    (0u16..1439)
        .prop_flat_map(|light| (Just(light), light + 1..1440))
        .prop_map(|(light, dark)| Schedule {
            light_start: TimeOfDay::new((light / 60) as u8, (light % 60) as u8).unwrap(),
            dark_start: TimeOfDay::new((dark / 60) as u8, (dark % 60) as u8).unwrap(),
        })
}

fn config_strategy(kind: BoxedStrategy<Kind>) -> impl Strategy<Value = Config> {
    (schedule_strategy(), kind.clone(), kind).prop_map(|(schedule, light, dark)| {
        let config = Config {
            schedule,
            ..Config::default()
        };
        set_bg(
            set_bg(config, Theme::Light, background(light)),
            Theme::Dark,
            background(dark),
        )
    })
}

/// Instants over the whole range, its edges included, and around now.
fn instant_strategy() -> impl Strategy<Value = Timestamp> {
    let min = Timestamp::MIN.as_second();
    let max = Timestamp::MAX.as_second();
    prop_oneof![
        (min..=max).prop_map(|second| Timestamp::from_second(second).unwrap()),
        (0i64..=400_000).prop_map(move |back| Timestamp::from_second(max - back).unwrap()),
        (0i64..=400_000).prop_map(move |on| Timestamp::from_second(min + on).unwrap()),
        (1_700_000_000i64..=1_900_000_000).prop_map(|second| Timestamp::from_second(second).unwrap()),
        Just(Timestamp::MAX),
        Just(Timestamp::MIN),
    ]
}

fn zone_strategy() -> impl Strategy<Value = TimeZone> {
    prop_oneof![
        Just(TimeZone::UTC),
        (-12i8..=14).prop_map(|hours| TimeZone::fixed(tz::offset(hours))),
        Just(TimeZone::posix("EST5EDT,M3.2.0,M11.1.0").unwrap()),
        Just(TimeZone::posix("CET-1CEST,M3.5.0,M10.5.0/3").unwrap()),
    ]
}

fn back(now: Timestamp, seconds: i64) -> Timestamp {
    now.checked_sub(SignedDuration::from_secs(seconds))
        .unwrap_or(Timestamp::MIN)
}

fn ahead(now: Timestamp, seconds: i64) -> Timestamp {
    now.checked_add(SignedDuration::from_secs(seconds))
        .unwrap_or(Timestamp::MAX)
}

#[derive(Debug, Clone)]
struct Rules {
    manual: Option<(Theme, i64)>,
    pause: Option<(u8, i64)>,
    shown: Option<i64>,
}

fn rules_strategy() -> impl Strategy<Value = Rules> {
    (
        proptest::option::of((prop_oneof![Just(Theme::Light), Just(Theme::Dark)], 0i64..=200_000)),
        proptest::option::of((0u8..3, -7_200i64..=7_200)),
        proptest::option::of(0i64..=1_000),
    )
        .prop_map(|(manual, pause, shown)| Rules { manual, pause, shown })
}

/// Saved rules and positions relative to `now`.
fn state_for(now: Timestamp, rules: &Rules) -> State {
    let mut state = State {
        manual_switch: rules.manual.map(|(theme, age)| ManualSwitch {
            theme,
            since: back(now, age),
        }),
        pause: rules.pause.map(|(kind, offset)| match kind {
            0 => Pause::Timed {
                until: if offset >= 0 {
                    ahead(now, offset)
                } else {
                    back(now, -offset)
                },
            },
            1 => Pause::NextSwitch {
                since: back(now, offset.abs()),
            },
            _ => Pause::UntilResumed,
        }),
        ..State::default()
    };
    if let Some(age) = rules.shown {
        let at = back(now, age);
        for theme in [
            &mut state.slideshows.shared.light,
            &mut state.slideshows.shared.dark,
        ] {
            theme.picture.current = Some(Shown {
                item: day("a.jpg"),
                at,
            });
            theme.color.current = Some(Shown { item: C_LIGHT, at });
        }
    }
    state
}

#[derive(Debug, Clone)]
struct Case {
    now: Timestamp,
    zone: TimeZone,
    config: Config,
    state: State,
    desktop: OwnBackground,
}

impl Case {
    fn world(&self) -> World {
        World::seeded(&self.config, &self.state, self.desktop.clone())
    }
}

fn desktop_strategy() -> impl Strategy<Value = OwnBackground> {
    prop_oneof![Just(original_desktop()), Just(two_displays())]
}

fn case_strategy() -> impl Strategy<Value = Case> {
    (
        instant_strategy(),
        zone_strategy(),
        config_strategy(any_kind().boxed()),
        rules_strategy(),
        desktop_strategy(),
    )
        .prop_map(|(now, zone, config, rules, desktop)| Case {
            state: state_for(now, &rules),
            now,
            zone,
            config,
            desktop,
        })
}

fn check_bounds(next: Timestamp, now: Timestamp) -> Result<(), TestCaseError> {
    if now == Timestamp::MAX {
        prop_assert_eq!(next, Timestamp::MAX);
    } else {
        prop_assert!(now < next, "next check {} not after {}", next, now);
        prop_assert!(
            next <= ahead(now, 60),
            "next check {} more than a minute after {}",
            next,
            now
        );
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// P1 and P2
// ---------------------------------------------------------------------------------------------

proptest! {
    #[test]
    fn next_check_is_bounded_and_future(case in case_strategy(), later in 0i64..=180, locked in any::<bool>()) {
        use yaw_core::engine::Message;

        let world = case.world();
        let mut engine = start!(world, case.now.to_zoned_datetime(case.zone.clone()));
        check_bounds(engine.next_check(), case.now)?;

        let next = ahead(case.now, later);
        let message = if locked { Message::Locked } else { Message::Tick };
        engine.handle(message, &next.to_zoned_datetime(case.zone.clone()));
        check_bounds(engine.next_check(), next)?;
    }

    #[test]
    fn unchanged_tick_has_no_mutation_or_write(case in case_strategy()) {
        use yaw_core::engine::Message;

        let world = case.world();
        let now = case.now.to_zoned_datetime(case.zone.clone());
        let mut engine = start!(world, now);
        world.take();

        engine.handle(Message::Tick, &now);
        let calls = world.take();
        prop_assert_eq!(themes(&calls), Vec::<Theme>::new());
        prop_assert_eq!(mutations(&calls), Vec::<Call>::new());
        prop_assert!(
            !calls.iter().any(|call| matches!(call, Call::Write(_) | Call::SetAsideConfig)),
            "a write in {:?}",
            calls
        );
    }
}

// ---------------------------------------------------------------------------------------------
// P3
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct Takeover {
    case: Case,
    restore: bool,
}

/// Fresh takeovers of the user's desktop, and "Don't change" restores over a YAW color.
fn takeover_strategy() -> impl Strategy<Value = Takeover> {
    let fresh = (
        0i64..86_400,
        config_strategy(applied_kind().boxed()),
        desktop_strategy(),
    )
        .prop_map(|(second, config, desktop)| Takeover {
            case: Case {
                now: ahead(ts("2026-11-14T00:00:00Z"), second),
                zone: TimeZone::UTC,
                config,
                state: State::default(),
                desktop,
            },
            restore: false,
        });
    let restore = (
        0i64..86_400,
        schedule_strategy(),
        desktop_strategy(),
        any::<bool>(),
        proptest::option::of(prop_oneof![Just(Theme::Light), Just(Theme::Dark)]),
    )
        .prop_map(|(second, schedule, snapshot, rotating, theme)| {
            let snapshot = OwnBackground {
                rotation: rotating.then(windows_slideshow),
                ..snapshot
            };
            let displays: Vec<DisplayKey> = snapshot.pictures.keys().cloned().collect();
            let mut state = State {
                own_background: Some(snapshot),
                ..State::default()
            };
            state.last_applied.theme = theme;
            for display in &displays {
                state
                    .last_applied
                    .backgrounds
                    .insert(display.clone(), AppliedBackground::Color { value: C_OTHER });
            }
            let desktop = OwnBackground {
                pictures: displays
                    .iter()
                    .map(|display| (display.clone(), None))
                    .collect::<BTreeMap<_, _>>(),
                fit: PIC_FIT,
                color: C_OTHER,
                rotation: None,
            };
            Takeover {
                case: Case {
                    now: ahead(ts("2026-11-14T00:00:00Z"), second),
                    zone: TimeZone::UTC,
                    config: Config {
                        schedule,
                        ..Config::default()
                    },
                    state,
                    desktop,
                },
                restore: true,
            }
        });
    prop_oneof![fresh, restore]
}

fn targets(call: &Call) -> Option<&DisplayKey> {
    match call {
        Call::SetPicture { display, .. } | Call::ClearPicture { display } => Some(display),
        _ => None,
    }
}

proptest! {
    #[test]
    fn snapshot_before_wallpaper_before_theme(takeover in takeover_strategy()) {
        let case = takeover.case;
        let world = case.world();
        let _engine = start!(world, case.now.to_zoned_datetime(case.zone.clone()));

        let calls = world.calls();
        let writes = world.state_writes();
        prop_assert!(first_mutation(&calls).is_some(), "no change in {:?} (restore {})", calls, takeover.restore);
        for (at, call) in calls.iter().enumerate().filter(|(_, call)| is_mutation(call)) {
            let prepared = writes.iter().any(|(index, state)| {
                *index < at
                    && state.own_background.is_some()
                    && match targets(call) {
                        Some(display) => state.last_applied.unfinished.contains(display),
                        None => !state.last_applied.unfinished.is_empty(),
                    }
            });
            prop_assert!(prepared, "{:?} at {} without a prepared state write in {:?}", call, at, calls);
        }
        if let Some(theme_at) = calls.iter().position(|call| matches!(call, Call::ApplyTheme(_))) {
            prop_assert!(last_mutation(&calls).unwrap() < theme_at, "a change after the theme in {:?}", calls);
        }
    }
}
