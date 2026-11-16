#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(windows)]

//! Snapshot revisions (DESIGN.md §4.3): the runner gives every snapshot it hands out, each report
//! and each reply, the next value of one counter that starts at 1, so equal revisions mean the very
//! same hand-out and a larger one a later hand-out, whatever the snapshots contain. Read-only replies
//! report nothing and still take a revision; a recovery keeps the counter.
//!
//! The clock is the `now` passed to the runner. The shell's names are imported inside each test;
//! the fakes are the core's.

#[macro_use]
mod support;

use support::*;
use yaw_core::appearance::Theme;
use yaw_core::config::{Schedule, TimeOfDay};
use yaw_core::contract::{Command, Snapshot};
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

/// The snapshot without its revision.
fn payload(snapshot: &Snapshot) -> Snapshot {
    let mut copy = snapshot.clone();
    copy.revision = 0;
    copy
}

fn set_schedule(light: u8) -> Command {
    Command::SetSchedule {
        light_start: TimeOfDay::new(light, 0).unwrap(),
        dark_start: TimeOfDay::new(19, 0).unwrap(),
    }
}

#[test]
fn every_read_only_reply_gets_a_new_revision_without_a_report() {
    use yaw_shell::runner::Update;

    let fakes = Fakes::with(&colors_config());
    let reports: Recorder<Update> = Recorder::new();
    let mut runner = start_runner!(fakes, reports);
    assert_eq!(reports.count(), 1);
    let start = last_snapshot!(reports);
    assert_eq!(start.revision, 1, "the start's report is the first hand-out");

    let first = runner
        .command(Command::GetSnapshot, &at("12:01"))
        .expect("a reply");
    let second = runner
        .command(Command::GetSnapshot, &at("12:02"))
        .expect("a reply");
    assert_eq!(first.revision, 2);
    assert_eq!(second.revision, 3);
    assert_eq!(first.time, TimeOfDay::new(12, 1).unwrap());
    assert_eq!(second.time, TimeOfDay::new(12, 2).unwrap());
    assert_ne!(first.status, second.status, "a minute later, another status line");
    assert_eq!(reports.count(), 1, "reads report nothing");
    assert_eq!(fakes.take(), Vec::new(), "no platform call");

    // Identical payloads are still two hand-outs.
    let third = runner
        .command(Command::GetSnapshot, &at("12:02"))
        .expect("a reply");
    let fourth = runner
        .command(Command::GetSnapshot, &at("12:02"))
        .expect("a reply");
    assert_eq!(payload(&third), payload(&second));
    assert_eq!(payload(&fourth), payload(&third));
    assert!(
        second.revision < third.revision && third.revision < fourth.revision,
        "{} < {} < {}",
        second.revision,
        third.revision,
        fourth.revision
    );
    assert_eq!(reports.count(), 1, "reads report nothing");
}

#[test]
fn reports_and_replies_share_one_strictly_increasing_counter() {
    use yaw_shell::runner::Update;

    let fakes = Fakes::with(&colors_config());
    let reports: Recorder<Update> = Recorder::new();
    let mut runner = start_runner!(fakes, reports);
    let start = last_snapshot!(reports).revision;

    // An engine command: its report, then its reply, the same state.
    let reply = runner
        .command(Command::SwitchNow { theme: Theme::Dark }, &at("12:00"))
        .expect("a reply");
    assert_eq!(reports.count(), 2, "one report for the command");
    let report = last_snapshot!(reports);
    assert_eq!(payload(&reply), payload(&report));
    assert!(
        start < report.revision && report.revision < reply.revision,
        "start {start} < report {} < reply {}",
        report.revision,
        reply.revision
    );
    assert_eq!(reply.status.theme, Theme::Dark);

    // A settings command, too.
    let settings = runner.command(set_schedule(6), &at("12:00")).expect("a reply");
    let settings_report = last_snapshot!(reports);
    assert_eq!(payload(&settings), payload(&settings_report));
    assert!(reply.revision < settings_report.revision && settings_report.revision < settings.revision);

    // A handled message's report is later than every earlier reply.
    runner.handle(Message::Tick, &at("12:00"));
    let tick = last_snapshot!(reports);
    assert!(
        tick.revision > settings.revision,
        "{} > {}",
        tick.revision,
        settings.revision
    );

    // A Rust-only request takes exactly one revision: its reply's.
    let native = runner
        .command(Command::CopyDetails, &at("12:00"))
        .expect("a reply");
    assert_eq!(native.revision, tick.revision + 1, "one hand-out for the reply");
    assert_eq!(payload(&native), payload(&tick), "nothing changed");
    let count = reports.count();
    runner.handle(Message::Tick, &at("12:00"));
    assert_eq!(reports.count(), count + 1);
    assert_eq!(
        last_snapshot!(reports).revision,
        native.revision + 1,
        "no revision was taken in between"
    );
    let read = runner
        .command(Command::GetSnapshot, &at("12:00"))
        .expect("a reply");
    assert_eq!(read.revision, native.revision + 2);
}

#[test]
fn recovery_does_not_reset_revision() {
    use yaw_core::fakes::Op;
    use yaw_shell::runner::Update;

    let fakes = Fakes::with(&colors_config());
    let reports: Recorder<Update> = Recorder::new();
    let mut runner = start_runner!(fakes, reports);
    let read = runner
        .command(Command::GetSnapshot, &at("12:00"))
        .expect("a reply");
    let earlier = read.revision.max(last_snapshot!(reports).revision);

    fakes.trigger.arm(Op::Write);
    let reply = runner
        .command(set_schedule(6), &at("12:00"))
        .expect("a reply after the recovery");
    let report = last_snapshot!(reports);

    assert_eq!(recovered(&report), 1, "the rebuilt engine's report says so");
    assert_eq!(recovered(&reply), 1);
    assert_eq!(
        reply.config.schedule,
        schedule(),
        "the dropped command is not replayed"
    );
    assert_ne!(
        reply.config.schedule,
        Schedule {
            light_start: TimeOfDay::new(6, 0).unwrap(),
            dark_start: TimeOfDay::new(19, 0).unwrap(),
        }
    );
    assert!(
        report.revision > earlier,
        "the rebuild's report {} is later than {earlier}",
        report.revision
    );
    assert!(reply.revision > report.revision, "the reply follows the report");
    assert!(!runner.is_stopped());

    let next = runner
        .command(Command::GetSnapshot, &at("12:00"))
        .expect("a reply");
    assert!(
        next.revision > reply.revision,
        "{} > {}",
        next.revision,
        reply.revision
    );
}
