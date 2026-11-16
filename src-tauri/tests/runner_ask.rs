#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(windows)]

//! Asking the engine (DESIGN.md §4.2, §4.3): `Runner::ask` answers a window command with the
//! snapshot after it and the request the shell must carry out itself (the native dialogs, the
//! clipboard, Windows Settings), which changes nothing in the engine. Through the inbox, `ask`
//! queues the command at once without waiting and returns a `Pending` that owns that command's own
//! reply channel; `wait` gives exactly that command's answer, or `Unavailable` once the engine can't
//! answer, without waiting on any other request.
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
use yaw_core::contract::{Command, Request, Target};
use yaw_core::engine::Message;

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
/// reports going to `$report` (needs `test_clock!()` and `test_source!()`); the returned guard
/// stops it if the test fails before it does.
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

/// Light at `hour`:`minute`, Dark 19:00.
fn schedule_at(hour: u8, minute: u8) -> Schedule {
    Schedule {
        light_start: time(hour, minute),
        dark_start: time(19, 0),
    }
}

fn set_schedule(schedule: &Schedule) -> Command {
    Command::SetSchedule {
        light_start: schedule.light_start,
        dark_start: schedule.dark_start,
    }
}

#[test]
fn ask_returns_routed_native_requests() {
    use yaw_shell::runner::Update;

    let fakes = Fakes::with(&colors_config());
    let reports: Recorder<Update> = Recorder::new();
    let mut runner = start_runner!(fakes, reports);
    let read = runner.ask(Command::GetSnapshot, &at("12:00")).expect("an answer");
    assert_eq!(read.shell, None, "a snapshot read needs nothing from the shell");
    let (before, mut previous) = split(&read.snapshot);
    let (start, start_revision) = split(&last_snapshot!(reports));
    assert_eq!(before, start, "the current snapshot");
    assert!(previous > start_revision);
    let count = reports.count();
    let config = fakes.config_content();
    let state = fakes.state_content();

    let cases = [
        (
            Command::ChoosePicture {
                target: Target::Shared,
                theme: Theme::Light,
            },
            Request::ChoosePicture(Theme::Light),
        ),
        (
            Command::ChooseFolder {
                target: Target::Shared,
                theme: Theme::Dark,
            },
            Request::ChooseFolder(Theme::Dark),
        ),
        (Command::CopyDetails, Request::CopyDetails),
        (Command::OpenBackgroundSettings, Request::OpenBackgroundSettings),
    ];
    for (command, request) in cases {
        let what = format!("{command:?}");
        let answer = runner.ask(command, &at("12:00")).expect("an answer");
        assert_eq!(answer.shell, Some(request), "{what}: the shell's request");
        let (payload, revision) = split(&answer.snapshot);
        assert_eq!(payload, before, "{what}: the snapshot is unchanged");
        assert!(revision > previous, "{what}: a new hand-out");
        previous = revision;
        assert_eq!(reports.count(), count, "{what}: no report");
        assert_eq!(fakes.take(), Vec::new(), "{what}: no platform call");
        assert_eq!(fakes.config_content(), config, "{what}: config.json");
        assert_eq!(fakes.state_content(), state, "{what}: state.json");
    }

    // An engine command is handled like an inbox message: reported, then answered.
    let answer = runner
        .ask(Command::SwitchNow { theme: Theme::Dark }, &at("12:00"))
        .expect("an answer");
    assert_eq!(answer.shell, None, "the engine handled it");
    assert_eq!(answer.snapshot.status.theme, Theme::Dark);
    assert!(answer.snapshot.status.manual);
    assert_eq!(reports.count(), count + 1, "one report for the command");
    let (payload, revision) = split(&answer.snapshot);
    let (report, report_revision) = split(&last_snapshot!(reports));
    assert_eq!(payload, report, "the answer is the reported snapshot");
    assert!(previous < report_revision && report_revision < revision);
}

#[test]
fn pending_is_queued_before_wait_and_keeps_each_reply() {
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

    let a = schedule_at(6, 10);
    let b = schedule_at(6, 20);
    let c = schedule_at(6, 30);
    let pending_a = inbox.ask(set_schedule(&a)).expect("A is queued");
    let pending_b = inbox.ask(set_schedule(&b)).expect("B is queued");
    // Sent after both asks returned and before anyone waits: handled after them.
    let direct = Config {
        schedule: c.clone(),
        ..colors_config()
    };
    assert!(inbox.send(Message::Settings(direct)));

    let answer_b = pending_b.wait().expect("B's answer");
    let answer_a = pending_a.wait().expect("A's answer");
    assert_eq!(answer_b.snapshot.config.schedule, b, "B's own reply");
    assert_eq!(answer_a.snapshot.config.schedule, a, "A's own reply");
    assert_eq!(answer_a.shell, None);
    assert_eq!(answer_b.shell, None);
    let (_, revision_a) = split(&answer_a.snapshot);
    let (_, revision_b) = split(&answer_b.snapshot);
    assert!(revision_a < revision_b, "A was answered first");

    let last = inbox.command(Command::GetSnapshot).expect("a snapshot");
    assert_eq!(last.config.schedule, c, "the direct message came last");

    worker.take().stop().expect("stop joins the engine thread");
}

#[test]
fn pending_requests_become_unavailable_when_runner_stops() {
    test_clock!();
    test_source!();
    use yaw_shell::engine_thread::Unavailable;
    use yaw_shell::runner::Update;

    let control = Control::fixed(at("12:00"));
    let (events, _log) = event_channel();
    let (first_tx, first_rx) = mpsc::channel::<Update>();
    let (gate_tx, gate_rx) = mpsc::channel::<()>();
    let calls = Arc::new(AtomicU32::new(0));
    // The first update is forwarded and then waits (bounded) for the gate, so every ask below is
    // queued before the engine handles any; every later report panics.
    let report = {
        let calls = calls.clone();
        move |update: Update| {
            if calls.fetch_add(1, Ordering::SeqCst) > 0 {
                panic!("injected report panic");
            }
            let _ = first_tx.send(update);
            let _ = gate_rx.recv_timeout(DEADLINE);
        }
    };
    let worker = spawn_worker!(report: report, control: control, events: events);
    let first = first_rx.recv_timeout(DEADLINE).expect("the first report");
    assert!(!is_stopped_update!(first));
    let inbox = worker.get().inbox();

    // Handling the first succeeds, its report panics, and so do both rebuilds' reports: three
    // panics stop the runner with the other two still queued.
    let queued = [
        inbox
            .ask(Command::SwitchNow { theme: Theme::Dark })
            .expect("queued"),
        inbox.ask(Command::GetSnapshot).expect("queued"),
        inbox.ask(set_schedule(&schedule_at(6, 40))).expect("queued"),
    ];
    let (results_tx, results_rx) = mpsc::channel();
    for (index, pending) in queued.into_iter().enumerate() {
        let results_tx = results_tx.clone();
        std::thread::spawn(move || {
            let _ = results_tx.send((index, pending.wait().map(|answer| answer.snapshot)));
        });
    }
    drop(results_tx);
    gate_tx.send(()).expect("the engine waits at the gate");

    let mut results = Vec::new();
    for _ in 0..3 {
        results.push(
            results_rx
                .recv_timeout(DEADLINE)
                .expect("every wait ends without waiting forever"),
        );
    }
    results.sort_by_key(|(index, _)| *index);
    for (index, result) in results {
        assert_eq!(result, Err(Unavailable), "request {index} is unavailable");
    }

    // The engine thread has ended; join it, then a later ask fails at once.
    let worker = worker.take();
    worker.stop().expect("stop joins the ended engine thread");
    assert!(
        inbox.ask(Command::GetSnapshot).is_err(),
        "a later ask is unavailable"
    );
    assert_eq!(inbox.command(Command::GetSnapshot), Err(Unavailable));
}
