#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(windows)]

//! Window commands (DESIGN.md §4.3): the runner routes a command against the current config on the
//! engine thread; an engine message is handled exactly like an inbox message (saved, reported),
//! snapshot reads and the Rust-only requests change nothing for now, and the reply is the full
//! snapshot after the command. A panicking command is dropped and recovered like any other (§4.5);
//! once the runner has stopped there is no reply. Through the inbox, a command waits behind the
//! messages queued before it and fails with `Unavailable` once the engine thread can't answer.
//! Every snapshot the runner hands out (each report and each reply) has its own, larger revision,
//! so two hand-outs of the same state are compared without it, and their revisions are ordered.
//!
//! The shell's names are imported inside each test (and inside the macros). The fakes are the
//! core's; times are UTC; nothing sleeps to show that something does not happen.

#[macro_use]
mod support;

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc;

use support::*;
use yaw_core::appearance::Theme;
use yaw_core::config::{Config, Schedule, TimeOfDay};
use yaw_core::contract::{Command, Target};
use yaw_core::engine::Message;
use yaw_core::manual_control::Action;

/// Start a runner on `fakes` at 12:00 and clear the call log of the start.
macro_rules! start_runner {
    ($fakes:expr, $reports:expr) => {{
        let runner = yaw_shell::runner::Runner::start(
            $fakes.factory(),
            yaw_core::engine::Capabilities::default(),
            $reports.sink(),
            &at("12:00"),
        );
        $fakes.take();
        runner
    }};
}

/// Start the engine thread on fakes holding `colors_config()`, with the clock fixed at 12:00 and
/// reports forwarded to `$reports_tx` (needs `test_clock!()` and `test_source!()`); the returned
/// guard stops it if the test fails before it does.
macro_rules! spawn_worker {
    (report: $report:expr, control: $control:expr, events: $events:expr $(,)?) => {{
        let worker = yaw_shell::engine_thread::spawn(yaw_shell::engine_thread::Setup {
            make: probe_factory(&colors_config(), &$events),
            capabilities: yaw_core::engine::Capabilities::default(),
            report: $report,
            clock: TestClock($control.clone()),
            events: starter!(SourceScript::default(), $control, $events),
            apartment: test_apartment(&$events),
        })
        .expect("the engine thread starts");
        crate::support::OnDrop::new(worker, |worker: yaw_shell::engine_thread::EngineThread| {
            let _ = worker.stop();
        })
    }};
}

fn time(hour: u8, minute: u8) -> TimeOfDay {
    TimeOfDay::new(hour, minute).unwrap()
}

/// Light 07:00, Dark 19:00.
fn new_schedule() -> Schedule {
    Schedule {
        light_start: time(7, 0),
        dark_start: time(19, 0),
    }
}

fn set_new_schedule() -> Command {
    Command::SetSchedule {
        light_start: time(7, 0),
        dark_start: time(19, 0),
    }
}

fn switch_dark() -> Command {
    Command::SwitchNow { theme: Theme::Dark }
}

#[test]
fn get_snapshot_replies_with_the_current_snapshot_and_changes_nothing() {
    use yaw_shell::runner::Update;

    let fakes = Fakes::with(&colors_config());
    let reports: Recorder<Update> = Recorder::new();
    let mut runner = start_runner!(fakes, reports);
    let count = reports.count();
    let config = fakes.config_content();
    let state = fakes.state_content();

    let reply = runner
        .command(Command::GetSnapshot, &at("12:00"))
        .expect("a reply");

    let (reply_payload, reply_revision) = split(&reply);
    let (report_payload, report_revision) = split(&last_snapshot!(reports));
    assert_eq!(reply_payload, report_payload, "the current snapshot");
    assert!(
        reply_revision > report_revision,
        "the reply is a later hand-out: {reply_revision} > {report_revision}"
    );
    assert_eq!(reports.count(), count, "a snapshot read reports nothing");
    assert_eq!(fakes.take(), Vec::new(), "no platform call");
    assert_eq!(fakes.config_content(), config);
    assert_eq!(fakes.state_content(), state);
}

#[test]
fn engine_command_is_handled_like_an_inbox_message() {
    use yaw_shell::runner::Update;

    let fakes_a = Fakes::with(&colors_config());
    let reports_a: Recorder<Update> = Recorder::new();
    let mut runner_a = start_runner!(fakes_a, reports_a);
    let fakes_b = Fakes::with(&colors_config());
    let reports_b: Recorder<Update> = Recorder::new();
    let mut runner_b = start_runner!(fakes_b, reports_b);
    let count = reports_a.count();

    let reply = runner_a.command(switch_dark(), &at("12:00")).expect("a reply");
    runner_b.handle(Message::Control(Action::SwitchNow(Theme::Dark)), &at("12:00"));

    assert_eq!(reports_a.count(), count + 1, "one report for the command");
    let last_a = last_snapshot!(reports_a);
    let (reply_payload, reply_revision) = split(&reply);
    let (report_payload, report_revision) = split(&last_a);
    assert_eq!(
        reply_payload, report_payload,
        "the reply is the snapshot that was reported"
    );
    assert!(
        reply_revision > report_revision,
        "the reply is handed out after the report: {reply_revision} > {report_revision}"
    );
    assert_eq!(last_a, last_snapshot!(reports_b), "the same as the message");
    assert_eq!(last_a.status.theme, Theme::Dark);
    assert!(last_a.status.manual);
    assert_eq!(fakes_a.take(), fakes_b.take(), "the same platform calls");
    assert_eq!(fakes_a.config_content(), fakes_b.config_content());
    assert_eq!(fakes_a.state_content(), fakes_b.state_content());
}

#[test]
fn settings_command_is_routed_against_the_current_config() {
    use yaw_shell::runner::Update;

    let fakes = Fakes::with(&colors_config());
    let reports: Recorder<Update> = Recorder::new();
    let mut runner = start_runner!(fakes, reports);
    let count = reports.count();

    let first = runner
        .command(Command::SetStartWithWindows { on: true }, &at("12:00"))
        .expect("a reply");
    assert_eq!(reports.count(), count + 1, "one report per command");
    let (first_payload, first_revision) = split(&first);
    let (report_payload, first_report) = split(&last_snapshot!(reports));
    assert_eq!(first_payload, report_payload);
    assert!(first_revision > first_report, "the reply follows its report");

    let second = runner.command(set_new_schedule(), &at("12:00")).expect("a reply");
    assert_eq!(reports.count(), count + 2, "one report per command");
    let (second_payload, second_revision) = split(&second);
    let (report_payload, second_report) = split(&last_snapshot!(reports));
    assert_eq!(second_payload, report_payload);
    assert!(second_revision > second_report, "the reply follows its report");
    assert!(
        second_report > first_revision,
        "later hand-outs have larger revisions"
    );

    let expected = Config {
        start_with_windows: true,
        schedule: new_schedule(),
        ..colors_config()
    };
    assert_eq!(
        fakes.config_content(),
        Some(config_bytes(&expected)),
        "the second command keeps the first one's change and both backgrounds"
    );
    assert_eq!(second.config.schedule, new_schedule());
}

#[test]
fn equal_schedule_starts_change_nothing() {
    use yaw_shell::runner::Update;

    let fakes = Fakes::with(&colors_config());
    let reports: Recorder<Update> = Recorder::new();
    let mut runner = start_runner!(fakes, reports);
    let count = reports.count();
    let config = fakes.config_content();

    let reply = runner
        .command(
            Command::SetSchedule {
                light_start: time(8, 0),
                dark_start: time(8, 0),
            },
            &at("12:00"),
        )
        .expect("a reply");

    let (reply_payload, reply_revision) = split(&reply);
    let (report_payload, report_revision) = split(&last_snapshot!(reports));
    assert_eq!(reply_payload, report_payload);
    assert!(reply_revision > report_revision, "a later hand-out");
    assert_eq!(reports.count(), count, "no report");
    assert_eq!(fakes.take(), Vec::new(), "no platform call");
    assert_eq!(fakes.config_content(), config);
}

#[test]
fn rust_only_requests_reply_unchanged_for_now() {
    use yaw_shell::runner::Update;

    let fakes = Fakes::with(&colors_config());
    let reports: Recorder<Update> = Recorder::new();
    let mut runner = start_runner!(fakes, reports);
    let before = runner
        .command(Command::GetSnapshot, &at("12:00"))
        .expect("a reply");
    let count = reports.count();
    let config = fakes.config_content();
    let state = fakes.state_content();
    fakes.take();

    let commands = [
        Command::ChoosePicture {
            target: Target::Shared,
            theme: Theme::Light,
        },
        Command::ChooseFolder {
            target: Target::Shared,
            theme: Theme::Dark,
        },
        Command::CopyDetails,
        Command::OpenBackgroundSettings,
    ];
    let (before_payload, mut previous) = split(&before);
    for command in commands {
        let what = format!("{command:?}");
        let reply = runner.command(command, &at("12:00")).expect("a reply");
        let (payload, revision) = split(&reply);
        assert_eq!(payload, before_payload, "{what}: the snapshot is unchanged");
        assert!(
            revision > previous,
            "{what}: each reply is a new hand-out: {revision} > {previous}"
        );
        previous = revision;
        assert_eq!(reports.count(), count, "{what}: no report");
        assert_eq!(fakes.take(), Vec::new(), "{what}: no platform call");
        assert_eq!(fakes.config_content(), config, "{what}: config.json");
        assert_eq!(fakes.state_content(), state, "{what}: state.json");
    }
}

#[test]
fn panicking_command_is_dropped_and_recovered() {
    use yaw_core::fakes::Op;
    use yaw_shell::runner::Update;

    let fakes = Fakes::with(&colors_config());
    let reports: Recorder<Update> = Recorder::new();
    let mut runner = start_runner!(fakes, reports);

    fakes.trigger.arm(Op::Write);
    let reply = runner
        .command(set_new_schedule(), &at("12:00"))
        .expect("a reply after the recovery");

    assert_eq!(recovered(&reply), 1, "one recovered notice");
    assert_eq!(
        reply.config.schedule,
        schedule(),
        "the dropped command is not replayed"
    );
    assert_eq!(
        fakes.config_content(),
        Some(config_bytes(&colors_config())),
        "config.json is unchanged"
    );
    assert!(!runner.is_stopped());

    let next = runner.command(switch_dark(), &at("12:00")).expect("a reply");
    assert_eq!(next.status.theme, Theme::Dark);
}

#[test]
fn command_that_stops_the_runner_gets_no_reply() {
    use yaw_core::fakes::Op;
    use yaw_shell::runner::Update;

    let fakes = Fakes::with(&colors_config());
    let reports: Recorder<Update> = Recorder::new();
    let mut runner = start_runner!(fakes, reports);

    fakes.make_panics.set(ALWAYS);
    fakes.trigger.arm(Op::Write);
    assert_eq!(runner.command(set_new_schedule(), &at("12:00")), None);
    assert!(runner.is_stopped());
    assert!(
        reports.with_last(|update| is_stopped_update!(update)),
        "the last report is Stopped"
    );
    assert_eq!(runner.command(Command::GetSnapshot, &at("12:00")), None);
}

#[test]
fn inbox_command_replies_with_the_snapshot_after_it() {
    test_clock!();
    test_source!();
    use yaw_shell::runner::Update;

    let control = Control::fixed(at("12:00"));
    let (events, _log) = event_channel();
    let (reports_tx, reports) = report_channel::<Update>();
    let worker = spawn_worker!(
        report: reporter(reports_tx, &control),
        control: control,
        events: events,
    );
    let (first, _) = reports.next_report();
    let first = snapshot!(&first);
    let inbox = worker.get().inbox();

    let read = inbox.command(Command::GetSnapshot).expect("a reply");
    let (read_payload, read_revision) = split(&read);
    let (first_payload, first_revision) = split(&first);
    assert_eq!(read_payload, first_payload, "the current snapshot");
    assert!(read_revision > first_revision, "a later hand-out");

    let reply = inbox.command(switch_dark()).expect("a reply");
    assert_eq!(reply.status.theme, Theme::Dark);
    let (next, _) = reports.next_report();
    let (reply_payload, reply_revision) = split(&reply);
    let (report_payload, report_revision) = split(&snapshot!(&next));
    assert_eq!(
        reply_payload, report_payload,
        "the reply is the reported snapshot"
    );
    assert!(
        report_revision > read_revision && reply_revision > report_revision,
        "read {read_revision} < report {report_revision} < reply {reply_revision}"
    );

    worker.take().stop().expect("stop joins the engine thread");
}

#[test]
fn command_waits_behind_earlier_messages() {
    test_clock!();
    test_source!();
    use yaw_shell::runner::Update;

    let control = Control::fixed(at("12:00"));
    let (events, _log) = event_channel();
    let (reports_tx, reports) = report_channel::<Update>();
    let worker = spawn_worker!(
        report: reporter(reports_tx, &control),
        control: control,
        events: events,
    );
    reports.next_report();
    let inbox = worker.get().inbox();

    assert!(inbox.send(Message::Control(Action::SwitchNow(Theme::Dark))));
    let reply = inbox.command(Command::GetSnapshot).expect("a reply");
    assert_eq!(
        reply.status.theme,
        Theme::Dark,
        "the earlier message is handled first"
    );
    assert!(reply.status.manual);

    worker.take().stop().expect("stop joins the engine thread");
}

#[test]
fn command_after_stop_is_unavailable() {
    test_clock!();
    test_source!();
    use yaw_shell::engine_thread::Unavailable;
    use yaw_shell::runner::Update;

    let control = Control::fixed(at("12:00"));
    let (events, _log) = event_channel();
    let (reports_tx, reports) = report_channel::<Update>();
    let worker = spawn_worker!(
        report: reporter(reports_tx, &control),
        control: control,
        events: events,
    );
    reports.next_report();

    let inbox = worker.get().inbox();
    worker.take().stop().expect("stop joins the engine thread");
    assert_eq!(inbox.command(Command::GetSnapshot), Err(Unavailable));
}

#[test]
fn command_when_the_runner_stops_is_unavailable() {
    test_clock!();
    test_source!();
    use yaw_shell::engine_thread::Unavailable;
    use yaw_shell::runner::Update;

    let control = Control::fixed(at("12:00"));
    let (events, _log) = event_channel();
    let (first_tx, first_rx) = mpsc::channel::<Update>();
    let calls = Arc::new(AtomicU32::new(0));
    // The first update is forwarded; every later report panics.
    let report = {
        let calls = calls.clone();
        move |update: Update| {
            if calls.fetch_add(1, Ordering::SeqCst) > 0 {
                panic!("injected report panic");
            }
            let _ = first_tx.send(update);
        }
    };
    let worker = spawn_worker!(report: report, control: control, events: events);
    let first = first_rx.recv_timeout(DEADLINE).expect("the first report");
    assert!(!is_stopped_update!(first));
    let inbox = worker.get().inbox();

    // Handling succeeds, its report panics, and so do both rebuilds' reports: three panics stop
    // the runner.
    assert_eq!(inbox.command(switch_dark()), Err(Unavailable));
    assert_eq!(inbox.command(Command::GetSnapshot), Err(Unavailable));
}
