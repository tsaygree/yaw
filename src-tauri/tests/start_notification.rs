#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! A problem in the first snapshot after start (DESIGN.md §4.2, §4.5): with a config.json in which
//! Dark starts before Light, the start's report hands over DarkBeforeLight to notify once, when the
//! settings window is closed, and never later; with the window open at start, it is never notified,
//! also not after the window closes.
//!
//! The shell's names are used only inside the tests (and the `recording!` macro expanded there),
//! so this file stands alone. Every runner works on the core's fakes; all data is synthetic.

#[macro_use]
mod support;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use support::*;
use yaw_core::contract::ProblemKind;
use yaw_core::engine::{Capabilities, Message};
use yaw_core::interfaces::StoreFile;
use yaw_core::problems::Problem;

/// What a recording report saw, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Seen {
    /// A snapshot update, with its problem kinds.
    Snapshot(Vec<ProblemKind>),
    Stopped,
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
                self.0.open.get()
            }

            fn notify(&mut self, problems: Vec<Problem>) {
                self.0.log.borrow_mut().push(Seen::Notified(problems));
            }
        }
    };
}

const DARK_FIRST: ProblemKind = ProblemKind::DarkBeforeLight;

/// The fakes with a config.json in which Light starts at 18:00, so Dark (17:00) comes first.
fn dark_first() -> Fakes {
    let fakes = Fakes::with(&colors_config());
    let text = String::from_utf8(config_bytes(&colors_config())).unwrap();
    assert!(text.contains("\"lightStart\": \"08:00\""), "{text}");
    let text = text.replace("\"lightStart\": \"08:00\"", "\"lightStart\": \"18:00\"");
    fakes.store.put(StoreFile::Config, text.as_bytes()).unwrap();
    fakes
}

#[test]
fn a_problem_in_the_first_snapshot_is_notified_once() {
    use yaw_shell::runner::Runner;
    recording!();

    let fakes = dark_first();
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
            Seen::Snapshot(vec![DARK_FIRST]),
            Seen::WindowAsked,
            Seen::Notified(vec![Problem::DarkBeforeLight])
        ],
        "the start's problem is notified"
    );

    runner.handle(Message::Tick, &at("12:01"));
    runner.handle(Message::Tick, &at("12:02"));
    assert_eq!(
        script.take(),
        vec![
            Seen::Snapshot(vec![DARK_FIRST]),
            Seen::WindowAsked,
            Seen::Snapshot(vec![DARK_FIRST]),
            Seen::WindowAsked
        ],
        "a problem that lasts is not notified again"
    );
}

#[test]
fn a_problem_in_the_first_snapshot_is_not_notified_while_the_window_is_open() {
    use yaw_shell::runner::Runner;
    recording!();

    let fakes = dark_first();
    let script = Script::default();
    script.open.set(true);
    let mut runner = Runner::start(
        fakes.factory(),
        Capabilities::default(),
        Recording(script.clone()),
        &at("12:00"),
    );
    assert_eq!(
        script.take(),
        vec![Seen::Snapshot(vec![DARK_FIRST]), Seen::WindowAsked],
        "the open window shows it"
    );

    script.open.set(false);
    runner.handle(Message::Tick, &at("12:01"));
    assert_eq!(
        script.take(),
        vec![Seen::Snapshot(vec![DARK_FIRST]), Seen::WindowAsked],
        "closing the window does not notify it later"
    );
}
