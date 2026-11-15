#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! The runner's report path (DESIGN.md §4.2, §4.5): after every snapshot it reports, the start and
//! each rebuild included, the runner asks once whether the settings window is open and hands over
//! the problems to notify, each once per appearance and never while the window is open; nothing is
//! asked after Stopped; a panic in the report's hooks is recovered like any other. A report can be
//! a closure that sees only updates, or be combined with a first hook that sees each update before
//! it.
//!
//! The shell's names are used only inside the tests (and the `recording!` macro expanded there),
//! so this file stands alone. Every runner works on the core's fakes; all data is synthetic.

#[macro_use]
mod support;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use support::*;
use yaw_core::appearance::Theme;
use yaw_core::contract::ProblemKind;
use yaw_core::engine::{Capabilities, Message};
use yaw_core::fakes::Op;
use yaw_core::interfaces::{Failure, FailureCause};
use yaw_core::manual_control::Action;
use yaw_core::problems::Problem;

/// What a recording report saw, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Seen {
    /// A snapshot update, with its problem kinds.
    Snapshot(Vec<ProblemKind>),
    Stopped,
    /// The first hook of a combined report saw an update (whether it was Stopped).
    First(bool),
    /// The runner asked whether the window is open.
    WindowAsked,
    Notified(Vec<Problem>),
}

/// The shared log and controls of a recording report.
#[derive(Clone, Default)]
struct Script {
    log: Rc<RefCell<Vec<Seen>>>,
    /// The answer to "is the window open".
    open: Rc<Cell<bool>>,
    /// How many of the next `notify` calls panic before they record anything.
    notify_panics: Rc<Cell<u32>>,
    /// How many of the next `window_open` calls panic after they record the question.
    window_panics: Rc<Cell<u32>>,
}

impl Script {
    /// Takes the log so far.
    fn take(&self) -> Vec<Seen> {
        std::mem::take(&mut self.log.borrow_mut())
    }
}

/// Defines `Recording`, a report that writes everything it is given into its `Script`.
macro_rules! recording {
    () => {
        struct Recording(Script);

        impl yaw_shell::runner::Report for Recording {
            fn update(&mut self, update: yaw_shell::runner::Update) {
                let seen = match update {
                    yaw_shell::runner::Update::Snapshot(snapshot) => Seen::Snapshot(problem_kinds(&snapshot)),
                    yaw_shell::runner::Update::Stopped => Seen::Stopped,
                };
                self.0.log.borrow_mut().push(seen);
            }

            fn window_open(&mut self) -> bool {
                self.0.log.borrow_mut().push(Seen::WindowAsked);
                let left = self.0.window_panics.get();
                if left > 0 {
                    self.0.window_panics.set(left - 1);
                    panic!("injected window_open panic");
                }
                self.0.open.get()
            }

            fn notify(&mut self, problems: Vec<Problem>) {
                let left = self.0.notify_panics.get();
                if left > 0 {
                    self.0.notify_panics.set(left - 1);
                    panic!("injected notify panic");
                }
                self.0.log.borrow_mut().push(Seen::Notified(problems));
            }
        }
    };
}

const THEME: ProblemKind = ProblemKind::ThemeNotApplied;
const REC: ProblemKind = ProblemKind::InternalErrorRecovered;

/// The next theme switch fails with a lasting failure, so ThemeNotApplied shows at once.
fn fail_theme(fakes: &Fakes) {
    fakes
        .log
        .fail_next(Op::ApplyTheme, Failure::lasting(FailureCause::AccessDenied));
}

fn snap(kinds: &[ProblemKind]) -> Seen {
    Seen::Snapshot(kinds.to_vec())
}

fn notified(problems: &[Problem]) -> Seen {
    Seen::Notified(problems.to_vec())
}

#[test]
fn new_problem_is_notified_once_per_appearance() {
    use yaw_shell::runner::Runner;
    recording!();

    let fakes = Fakes::with(&colors_config());
    fail_theme(&fakes);
    fail_theme(&fakes);
    let script = Script::default();
    let mut runner = Runner::start(
        fakes.factory(),
        Capabilities::default(),
        Recording(script.clone()),
        &at("12:00"),
    );
    assert_eq!(
        script.take(),
        vec![
            snap(&[THEME]),
            Seen::WindowAsked,
            notified(&[Problem::ThemeNotApplied])
        ],
        "the start's new problem is notified"
    );

    runner.handle(Message::Tick, &at("12:01"));
    assert_eq!(
        script.take(),
        vec![snap(&[THEME]), Seen::WindowAsked],
        "a problem that lasts is not notified again"
    );

    runner.handle(Message::Tick, &at("12:02"));
    assert_eq!(script.take(), vec![snap(&[]), Seen::WindowAsked], "cleared");

    fail_theme(&fakes);
    runner.handle(Message::Control(Action::SwitchNow(Theme::Dark)), &at("12:03"));
    assert_eq!(
        script.take(),
        vec![
            snap(&[THEME]),
            Seen::WindowAsked,
            notified(&[Problem::ThemeNotApplied])
        ],
        "a problem that comes back is notified again"
    );
}

#[test]
fn problem_appearing_while_the_window_is_open_is_never_notified() {
    use yaw_shell::runner::Runner;
    recording!();

    let fakes = Fakes::with(&colors_config());
    let script = Script::default();
    let mut runner = Runner::start(
        fakes.factory(),
        Capabilities::default(),
        Recording(script.clone()),
        &at("12:00"),
    );
    assert_eq!(script.take(), vec![snap(&[]), Seen::WindowAsked]);

    script.open.set(true);
    fail_theme(&fakes);
    fail_theme(&fakes);
    runner.handle(Message::Control(Action::SwitchNow(Theme::Dark)), &at("12:01"));
    assert_eq!(
        script.take(),
        vec![snap(&[THEME]), Seen::WindowAsked],
        "the open window shows it"
    );

    script.open.set(false);
    runner.handle(Message::Tick, &at("12:02"));
    assert_eq!(
        script.take(),
        vec![snap(&[THEME]), Seen::WindowAsked],
        "closing the window does not notify it later"
    );

    runner.handle(Message::Tick, &at("12:03"));
    assert_eq!(script.take(), vec![snap(&[]), Seen::WindowAsked], "cleared");

    fail_theme(&fakes);
    runner.handle(Message::Control(Action::BackToSchedule), &at("12:04"));
    assert_eq!(
        script.take(),
        vec![
            snap(&[THEME]),
            Seen::WindowAsked,
            notified(&[Problem::ThemeNotApplied])
        ],
        "a new appearance with the window closed is notified"
    );
}

#[test]
fn recovered_notice_is_notified_once() {
    use yaw_shell::runner::Runner;
    recording!();

    let fakes = Fakes::with(&colors_config());
    let script = Script::default();
    let mut runner = Runner::start(
        fakes.factory(),
        Capabilities::default(),
        Recording(script.clone()),
        &at("12:00"),
    );
    script.take();

    fakes.trigger.arm(Op::Modified);
    runner.handle(Message::Settings(colors_config_with(C_NEW)), &at("12:01"));
    assert_eq!(fakes.builds.get(), 2, "the engine was rebuilt");
    assert_eq!(
        script.take(),
        vec![
            snap(&[REC]),
            Seen::WindowAsked,
            notified(&[Problem::InternalErrorRecovered])
        ],
        "the rebuild's report hands over the recovered notice"
    );

    runner.handle(Message::Tick, &at("12:02"));
    assert_eq!(
        script.take(),
        vec![snap(&[REC]), Seen::WindowAsked],
        "the notice is notified once"
    );
}

#[test]
fn panic_in_notify_is_recovered() {
    use yaw_shell::runner::Runner;
    recording!();

    let fakes = Fakes::with(&colors_config());
    fail_theme(&fakes);
    let script = Script::default();
    script.notify_panics.set(1);
    let runner = Runner::start(
        fakes.factory(),
        Capabilities::default(),
        Recording(script.clone()),
        &at("12:00"),
    );
    assert!(!runner.is_stopped());
    assert_eq!(fakes.builds.get(), 2, "the panic rebuilt the engine");
    assert_eq!(
        script.take(),
        vec![
            snap(&[THEME]),
            Seen::WindowAsked,
            snap(&[REC]),
            Seen::WindowAsked,
            notified(&[Problem::InternalErrorRecovered])
        ]
    );
}

#[test]
fn panic_in_window_open_is_recovered() {
    use yaw_shell::runner::Runner;
    recording!();

    let fakes = Fakes::with(&colors_config());
    fail_theme(&fakes);
    let script = Script::default();
    script.window_panics.set(1);
    let runner = Runner::start(
        fakes.factory(),
        Capabilities::default(),
        Recording(script.clone()),
        &at("12:00"),
    );
    assert!(!runner.is_stopped());
    assert_eq!(fakes.builds.get(), 2, "the panic rebuilt the engine");
    assert_eq!(
        script.take(),
        vec![
            snap(&[THEME]),
            Seen::WindowAsked,
            snap(&[REC]),
            Seen::WindowAsked,
            notified(&[Problem::InternalErrorRecovered])
        ]
    );
}

#[test]
fn nothing_is_taken_after_stopped() {
    use yaw_shell::runner::Runner;
    recording!();

    let fakes = Fakes::with(&colors_config());
    fakes.make_panics.set(ALWAYS);
    let script = Script::default();
    let mut runner = Runner::start(
        fakes.factory(),
        Capabilities::default(),
        Recording(script.clone()),
        &at("12:00"),
    );
    assert!(runner.is_stopped());
    assert_eq!(script.take(), vec![Seen::Stopped], "no question, no notification");

    runner.handle(Message::Tick, &at("12:01"));
    assert_eq!(
        script.take(),
        Vec::<Seen>::new(),
        "a stopped runner reports nothing"
    );
}

#[test]
fn and_gives_first_each_update_before_the_report() {
    use yaw_shell::runner::{Report, Runner, Update};
    recording!();

    let fakes = Fakes::with(&colors_config());
    fail_theme(&fakes);
    let script = Script::default();
    let log = script.log.clone();
    let report = Recording(script.clone()).and(move |update: &Update| {
        log.borrow_mut()
            .push(Seen::First(matches!(update, Update::Stopped)));
    });
    let mut runner = Runner::start(fakes.factory(), Capabilities::default(), report, &at("12:00"));
    assert_eq!(
        script.take(),
        vec![
            Seen::First(false),
            snap(&[THEME]),
            Seen::WindowAsked,
            notified(&[Problem::ThemeNotApplied])
        ]
    );

    script.open.set(true);
    fail_theme(&fakes);
    runner.handle(Message::Tick, &at("12:01"));
    assert_eq!(
        script.take(),
        vec![Seen::First(false), snap(&[THEME]), Seen::WindowAsked],
        "the window's state reaches the inner report"
    );

    let stopping = Fakes::with(&colors_config());
    stopping.make_panics.set(ALWAYS);
    let script = Script::default();
    let log = script.log.clone();
    let report = Recording(script.clone()).and(move |update: &Update| {
        log.borrow_mut()
            .push(Seen::First(matches!(update, Update::Stopped)));
    });
    let runner = Runner::start(stopping.factory(), Capabilities::default(), report, &at("12:00"));
    assert!(runner.is_stopped());
    assert_eq!(script.take(), vec![Seen::First(true), Seen::Stopped]);
}

#[test]
fn closure_report_sees_only_updates() {
    use yaw_shell::runner::{Runner, Update};

    let fakes = Fakes::with(&colors_config());
    fail_theme(&fakes);
    let reports: Recorder<Update> = Recorder::new();
    let mut runner = Runner::start(
        fakes.factory(),
        Capabilities::default(),
        reports.sink(),
        &at("12:00"),
    );
    assert_eq!(reports.count(), 1);
    assert_eq!(problem_kinds(&last_snapshot!(reports)), vec![THEME]);

    runner.handle(Message::Tick, &at("12:01"));
    assert_eq!(reports.count(), 2);
}
