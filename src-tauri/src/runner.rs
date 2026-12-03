//! Engine unwind boundary and disk-backed recovery.
use jiff::{Timestamp, ZonedDateTime};
use std::panic::{AssertUnwindSafe, catch_unwind};
use yaw_core::contract::{Command, Request, Snapshot, request};
use yaw_core::engine::{Capabilities, Engine, Message, Platform};
use yaw_core::interfaces::{DisplayNames, Drawing, PictureFolder, Store, SystemTheme, Wallpaper};
use yaw_core::problems::Problem;
use yaw_core::recovery::{Panics, Verdict};
use yaw_core::slideshow::Random;

// Keep the core's complete snapshot payload at the reporting boundary.
#[allow(clippy::large_enum_variant)]
pub enum Update {
    Snapshot(Snapshot),
    Stopped,
}

/// Where the runner sends its reports (DESIGN.md §4.2, §4.5). Every `FnMut(Update)` closure is one.
pub trait Report {
    /// Every snapshot and the one Stopped update.
    fn update(&mut self, update: Update);
    /// Whether the settings window is open, asked when notifications are taken.
    fn window_open(&mut self) -> bool {
        false
    }
    /// New problems to notify about; never called with an empty list.
    fn notify(&mut self, _problems: Vec<Problem>) {}
    /// A report that gives `first` each update, then passes it to this one.
    fn and<F: FnMut(&Update)>(self, first: F) -> And<Self, F>
    where
        Self: Sized,
    {
        And { inner: self, first }
    }
}

impl<F: FnMut(Update)> Report for F {
    fn update(&mut self, update: Update) {
        self(update)
    }
}

/// A report that gives `first` each update before `inner` (see [`Report::and`]).
pub struct And<R, F> {
    inner: R,
    first: F,
}

impl<R: Report, F: FnMut(&Update)> Report for And<R, F> {
    fn update(&mut self, update: Update) {
        (self.first)(&update);
        self.inner.update(update);
    }
    fn window_open(&mut self) -> bool {
        self.inner.window_open()
    }
    fn notify(&mut self, problems: Vec<Problem>) {
        self.inner.notify(problems);
    }
}

/// The largest revision: an exact JavaScript integer. The runner stops instead of exceeding it.
pub const MAX_REVISION: u64 = (1_u64 << 53) - 1;

/// A command's answer: the reply snapshot and, for a Rust-only request, what the shell must do.
pub struct Answer {
    pub snapshot: Snapshot,
    pub shell: Option<Request>,
}

pub struct Runner<T, W, F, S, R, M, P> {
    engine: Option<Engine<T, W, F, S, R>>,
    make: M,
    report: P,
    capabilities: Capabilities,
    panics: Panics,
    locked: bool,
    stopped: bool,
    next_revision: u64,
}

impl<
    T: SystemTheme,
    W: Wallpaper + DisplayNames,
    F: PictureFolder + Drawing,
    S: Store,
    R: Random,
    M: FnMut() -> (Platform<T, W, F, S>, R),
    P: Report,
> Runner<T, W, F, S, R, M, P>
{
    pub fn start(make: M, capabilities: Capabilities, report: P, now: &ZonedDateTime) -> Self {
        let mut runner = Self {
            engine: None,
            make,
            report,
            capabilities,
            panics: Panics::default(),
            locked: false,
            stopped: false,
            next_revision: 1,
        };
        let result = catch_unwind(AssertUnwindSafe(|| runner.build(now, false)));
        runner.finish(result, now);
        runner
    }

    fn build(&mut self, now: &ZonedDateTime, recovered: bool) {
        let (platform, random) = (self.make)();
        self.engine = Some(Engine::start(platform, random, self.capabilities, now));
        if let Some(engine) = &mut self.engine {
            if recovered {
                engine.record_recovery();
                if self.locked {
                    engine.handle(Message::Locked, now);
                }
            }
            let snapshot = engine.snapshot(now);
            self.publish(snapshot);
            if self.stopped {
                return;
            }
            if let Some(engine) = &mut self.engine {
                let problems = engine.take_notifications(self.report.window_open());
                if !problems.is_empty() {
                    self.report.notify(problems);
                }
            }
        }
    }

    pub fn handle(&mut self, message: Message, now: &ZonedDateTime) {
        if self.stopped {
            return;
        }
        match &message {
            Message::Locked => self.locked = true,
            Message::Unlocked => self.locked = false,
            _ => {}
        }
        let result = catch_unwind(AssertUnwindSafe(|| {
            if let Some(engine) = &mut self.engine {
                engine.handle(message, now);
                let snapshot = engine.snapshot(now);
                self.publish(snapshot);
                if self.stopped {
                    return;
                }
                if let Some(engine) = &mut self.engine {
                    let problems = engine.take_notifications(self.report.window_open());
                    if !problems.is_empty() {
                        self.report.notify(problems);
                    }
                }
            }
        }));
        self.finish(result, now);
    }

    /// Handle one window command at `now` and return the snapshot to reply with, or None once the
    /// runner has stopped (see [`Runner::ask`]).
    pub fn command(&mut self, command: Command, now: &ZonedDateTime) -> Option<Snapshot> {
        self.ask(command, now).map(|answer| answer.snapshot)
    }

    /// Route one command against the current config and answer it: an engine message is handled
    /// exactly like an inbox message; snapshot reads and the Rust-only requests change nothing here,
    /// and the Rust-only ones are returned for the shell to perform. Each reply gets a new revision.
    /// A panic is recovered like any other (§4.5).
    pub fn ask(&mut self, command: Command, now: &ZonedDateTime) -> Option<Answer> {
        if self.stopped {
            return None;
        }
        let routed = catch_unwind(AssertUnwindSafe(|| {
            self.engine
                .as_ref()
                .map(|engine| request(command, engine.config()))
        }));
        let shell = match routed {
            Ok(Some(Request::Engine(message))) => {
                self.handle(message, now);
                None
            }
            Ok(Some(Request::Snapshot)) => None,
            Ok(Some(request)) => Some(request),
            Ok(None) => return None,
            Err(payload) => {
                self.finish(Err(payload), now);
                None
            }
        };
        loop {
            if self.stopped {
                return None;
            }
            match catch_unwind(AssertUnwindSafe(|| {
                self.engine.as_ref().map(|engine| engine.snapshot(now))
            })) {
                Ok(Some(snapshot)) => return self.stamp(snapshot).map(|snapshot| Answer { snapshot, shell }),
                Ok(None) => return None,
                Err(payload) => self.finish(Err(payload), now),
            }
        }
    }

    fn stamp(&mut self, mut snapshot: Snapshot) -> Option<Snapshot> {
        if self.next_revision > MAX_REVISION {
            self.stop();
            return None;
        }
        snapshot.revision = self.next_revision;
        match self.next_revision.checked_add(1) {
            Some(next) => self.next_revision = next,
            None => {
                self.stop();
                return None;
            }
        }
        Some(snapshot)
    }

    fn publish(&mut self, snapshot: Snapshot) {
        if let Some(snapshot) = self.stamp(snapshot) {
            self.report.update(Update::Snapshot(snapshot));
        }
    }

    fn stop(&mut self) {
        if self.stopped {
            return;
        }
        self.stopped = true;
        if let Err(payload) = catch_unwind(AssertUnwindSafe(|| drop(self.engine.take()))) {
            std::mem::forget(payload);
        }
        if let Err(payload) = catch_unwind(AssertUnwindSafe(|| self.report.update(Update::Stopped))) {
            std::mem::forget(payload);
        }
    }

    fn finish(&mut self, mut result: std::thread::Result<()>, now: &ZonedDateTime) {
        while let Err(payload) = result {
            std::mem::forget(payload);
            let verdict = self.panics.record(now.timestamp());
            if verdict == Verdict::Stop {
                self.stop();
                return;
            }
            result = catch_unwind(AssertUnwindSafe(|| {
                drop(self.engine.take());
                self.build(now, true);
            }));
        }
    }

    pub fn next_check(&self) -> Option<Timestamp> {
        if self.stopped {
            None
        } else {
            self.engine.as_ref().map(Engine::next_check)
        }
    }

    pub fn is_stopped(&self) -> bool {
        self.stopped
    }
}
