#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! Light starts before Dark (DESIGN.md §6.1): a config.json with Dark first loads as the default
//! schedule with the DarkBeforeLight problem at the schedule (§6.6), the file is left alone, and
//! `setSchedule` refuses Dark first (§4.3).

#[macro_use]
mod engine_support;

use engine_support::*;
use yaw_core::appearance::Theme;
use yaw_core::config::{Config, ConfigProblem, ConfigProblemKind, LoadOutcome, Schedule, TimeOfDay};
use yaw_core::fakes::Call;
use yaw_core::interfaces::StoreFile;

fn time(text: &str) -> TimeOfDay {
    text.parse().unwrap()
}

fn json(light: &str, dark: &str) -> String {
    format!(r#"{{"version":1,"schedule":{{"lightStart":"{light}","darkStart":"{dark}"}}}}"#)
}

fn dark_before_light() -> ConfigProblem {
    ConfigProblem {
        pointer: "/schedule".to_owned(),
        kind: ConfigProblemKind::DarkBeforeLight,
    }
}

fn schedule_of(light: &str, dark: &str) -> Schedule {
    Schedule {
        light_start: time(light),
        dark_start: time(dark),
    }
}

#[test]
fn dark_first_loads_as_the_default_schedule_with_a_problem() {
    for (light, dark) in [
        ("02:40", "00:00"),
        ("22:00", "06:00"),
        ("23:59", "00:00"),
        ("17:01", "17:00"),
    ] {
        let loaded = Config::load(Some(json(light, dark).as_bytes()));
        assert_eq!(loaded.outcome, LoadOutcome::Loaded, "{light}/{dark}");
        assert_eq!(loaded.config.schedule, Schedule::default(), "{light}/{dark}");
        assert_eq!(loaded.problems, vec![dark_before_light()], "{light}/{dark}");
    }
}

#[test]
fn light_first_loads_as_written() {
    for (light, dark) in [
        ("00:00", "23:59"),
        ("16:59", "17:00"),
        ("00:00", "00:01"),
        ("08:00", "17:00"),
    ] {
        let loaded = Config::load(Some(json(light, dark).as_bytes()));
        assert_eq!(loaded.config.schedule, schedule_of(light, dark), "{light}/{dark}");
        assert!(
            loaded.problems.is_empty(),
            "{light}/{dark}: {:?}",
            loaded.problems
        );
    }
}

#[test]
fn the_check_uses_the_effective_times() {
    // An invalid Light start falls back to 07:00, after a valid Dark start of 06:00.
    let loaded = Config::load(Some(json("bad", "06:00").as_bytes()));
    assert_eq!(loaded.config.schedule, Schedule::default());
    assert_eq!(
        loaded.problems,
        vec![
            ConfigProblem {
                pointer: "/schedule/lightStart".to_owned(),
                kind: ConfigProblemKind::Invalid,
            },
            dark_before_light(),
        ]
    );
}

#[test]
fn the_problem_shows_at_the_schedule_and_replaces_same_start_times() {
    use yaw_core::problems::{Check, Problem, Problems, Setting};

    assert_eq!(
        Problem::DarkBeforeLight.text(),
        "In config.json, Dark starts before Light, so YAW uses 07:00 and 19:00."
    );
    assert_eq!(Problem::DarkBeforeLight.setting(), Setting::Schedule);
    assert_eq!(
        Problem::DarkBeforeLight.check(),
        Check::ConfigValue("/schedule".to_owned())
    );
    assert_eq!(Problem::DarkBeforeLight.action(), None);

    let mut problems = Problems::default();
    problems.config_loaded(&Config::load(Some(json("08:00", "08:00").as_bytes())));
    assert_eq!(problems.take_notifications(false), vec![Problem::SameStartTimes]);

    // The same check: DarkBeforeLight replaces SameStartTimes with no new notification.
    problems.config_loaded(&Config::load(Some(json("09:00", "08:00").as_bytes())));
    assert_eq!(
        problems.current().cloned().collect::<Vec<_>>(),
        vec![Problem::DarkBeforeLight]
    );
    assert_eq!(problems.take_notifications(false), Vec::<Problem>::new());

    problems.config_loaded(&Config::load(Some(json("08:00", "09:00").as_bytes())));
    assert_eq!(problems.current().count(), 0);
}

#[test]
fn the_view_names_the_kind() {
    use yaw_core::contract::{ProblemKind, ProblemPlace, ProblemView};
    use yaw_core::problems::Problem;

    let view = ProblemView::from(&Problem::DarkBeforeLight);
    assert_eq!(view.kind, ProblemKind::DarkBeforeLight);
    assert_eq!(view.at, ProblemPlace::Schedule);
    assert_eq!(view.action, None);
    assert_eq!(serde_json::to_value(view.kind).unwrap(), "darkBeforeLight");
}

#[test]
fn set_schedule_refuses_dark_first() {
    use yaw_core::contract::{Command, Request, request};
    use yaw_core::engine::Message;

    let config = Config::default();
    for (light, dark) in [
        ("22:00", "04:00"),
        ("02:40", "00:00"),
        ("23:59", "00:00"),
        ("12:01", "12:00"),
    ] {
        let command = Command::SetSchedule {
            light_start: time(light),
            dark_start: time(dark),
        };
        assert_eq!(request(command, &config), Request::Snapshot, "{light}/{dark}");
    }
    for (light, dark) in [("00:00", "23:59"), ("11:59", "12:00")] {
        let mut expected = config.clone();
        expected.schedule = schedule_of(light, dark);
        let command = Command::SetSchedule {
            light_start: time(light),
            dark_start: time(dark),
        };
        assert_eq!(
            request(command, &config),
            Request::Engine(Message::Settings(expected)),
            "{light}/{dark}"
        );
    }
}

#[test]
fn times_order_by_the_clock_and_light_comes_first() {
    assert!(time("00:00") < time("00:01"));
    assert!(time("09:59") < time("10:00"));
    assert!(time("23:58") < time("23:59"));

    assert!(schedule_of("00:00", "23:59").light_first());
    assert!(schedule_of("11:59", "12:00").light_first());
    assert!(!schedule_of("12:00", "12:00").light_first());
    assert!(!schedule_of("12:01", "12:00").light_first());
}

#[test]
fn the_engine_uses_the_default_schedule_without_rewriting_the_file() {
    use yaw_core::engine::Message;
    use yaw_core::problems::Problem;

    let mut wrapped = config();
    wrapped.schedule = schedule_of("22:00", "06:00");
    let world = World::with(&wrapped);
    let before = world.config_content();
    let now = at("23:00");
    let mut engine = start!(world, now);

    assert_eq!(engine.snapshot(&now).config.schedule, Schedule::default());
    // The file's schedule would give Light at 23:00.
    assert_eq!(themes(&world.calls()), vec![Theme::Dark]);
    assert_eq!(shown!(engine), vec![Problem::DarkBeforeLight]);
    assert_eq!(notified!(engine), vec![Problem::DarkBeforeLight]);
    assert_eq!(count(&world.calls(), &Call::Write(StoreFile::Config)), 0);
    assert_eq!(world.config_content(), before);

    // Setting a Light-first schedule writes the config and clears the problem.
    let mut fixed = engine.config().clone();
    fixed.schedule = schedule_of("06:00", "22:00");
    engine.handle(Message::Settings(fixed.clone()), &now);
    assert_eq!(shown!(engine), Vec::<Problem>::new());
    assert_eq!(world.config_on_disk(), fixed);
}
