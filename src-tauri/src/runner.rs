//! Engine unwind boundary and disk-backed recovery.
use jiff::{Timestamp, Zoned};
use std::panic::{AssertUnwindSafe, catch_unwind};
use yaw_core::contract::{Command, Request, Snapshot, request};
use yaw_core::engine::{Capabilities, Engine, Message, Platform};
use yaw_core::interfaces::{PictureFolder, Store, SystemTheme, Wallpaper};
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

pub struct Runner<T, W, F, S, R, M, P> {
    engine: Option<Engine<T, W, F, S, R>>,
    make: M,
    report: P,
    capabilities: Capabilities,
    panics: Panics,
    locked: bool,
    stopped: bool,
}

impl<
    T: SystemTheme,
    W: Wallpaper,
    F: PictureFolder,
    S: Store,
    R: Random,
    M: FnMut() -> (Platform<T, W, F, S>, R),
    P: Report,
> Runner<T, W, F, S, R, M, P>
{
    pub fn start(make: M, capabilities: Capabilities, report: P, now: &Zoned) -> Self {
        let mut runner = Self {
            engine: None,
            make,
            report,
            capabilities,
            panics: Panics::default(),
            locked: false,
            stopped: false,
        };
        let result = catch_unwind(AssertUnwindSafe(|| runner.build(now, false)));
        runner.finish(result, now);
        runner
    }

    fn build(&mut self, now: &Zoned, recovered: bool) {
        let (platform, random) = (self.make)();
        self.engine = Some(Engine::start(platform, random, self.capabilities, now));
        if let Some(engine) = &mut self.engine {
            if recovered {
                engine.record_recovery();
                if self.locked {
                    engine.handle(Message::Locked, now);
                }
            }
            self.report.update(Update::Snapshot(engine.snapshot(now)));
            let problems = engine.take_notifications(self.report.window_open());
            if !problems.is_empty() {
                self.report.notify(problems);
            }
        }
    }

    pub fn handle(&mut self, message: Message, now: &Zoned) {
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
                self.report.update(Update::Snapshot(engine.snapshot(now)));
                let problems = engine.take_notifications(self.report.window_open());
                if !problems.is_empty() {
                    self.report.notify(problems);
                }
            }
        }));
        self.finish(result, now);
    }

    /// Handle one window command at `now` and return the snapshot to reply with, or None once the
    /// runner has stopped. The command is routed with the current config; an engine message is
    /// handled exactly like an inbox message. Snapshot reads and the Rust-only requests change
    /// nothing for now. A panic is recovered like any other (§4.5).
    pub fn command(&mut self, command: Command, now: &Zoned) -> Option<Snapshot> {
        if self.stopped {
            return None;
        }
        let routed = catch_unwind(AssertUnwindSafe(|| {
            self.engine
                .as_ref()
                .map(|engine| request(command, engine.config()))
        }));
        match routed {
            Ok(Some(Request::Engine(message))) => self.handle(message, now),
            // A later change routes the native dialogs, clipboard and Windows Settings.
            Ok(Some(_)) => {}
            Ok(None) => return None,
            Err(payload) => self.finish(Err(payload), now),
        }
        loop {
            if self.stopped {
                return None;
            }
            match catch_unwind(AssertUnwindSafe(|| {
                self.engine.as_ref().map(|engine| engine.snapshot(now))
            })) {
                Ok(snapshot) => return snapshot,
                Err(payload) => self.finish(Err(payload), now),
            }
        }
    }

    fn finish(&mut self, mut result: std::thread::Result<()>, now: &Zoned) {
        while let Err(payload) = result {
            std::mem::forget(payload);
            let verdict = self.panics.record(now.timestamp());
            if verdict == Verdict::Stop {
                self.stopped = true;
                // Take ownership before disposal so a failed destructor cannot leave a live engine.
                if let Err(payload) = catch_unwind(AssertUnwindSafe(|| {
                    drop(self.engine.take());
                })) {
                    std::mem::forget(payload);
                }
                if let Err(payload) = catch_unwind(AssertUnwindSafe(|| {
                    self.report.update(Update::Stopped);
                })) {
                    std::mem::forget(payload);
                }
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
