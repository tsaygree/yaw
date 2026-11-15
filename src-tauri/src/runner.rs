//! Engine unwind boundary and disk-backed recovery.
use jiff::{Timestamp, Zoned};
use std::panic::{AssertUnwindSafe, catch_unwind};
use yaw_core::contract::Snapshot;
use yaw_core::engine::{Capabilities, Engine, Message, Platform};
use yaw_core::interfaces::{PictureFolder, Store, SystemTheme, Wallpaper};
use yaw_core::recovery::{Panics, Verdict};
use yaw_core::slideshow::Random;

// Keep the core's complete snapshot payload at the reporting boundary.
#[allow(clippy::large_enum_variant)]
pub enum Update {
    Snapshot(Snapshot),
    Stopped,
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
    P: FnMut(Update),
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
            (self.report)(Update::Snapshot(engine.snapshot(now)));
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
                (self.report)(Update::Snapshot(engine.snapshot(now)));
            }
        }));
        self.finish(result, now);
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
                    (self.report)(Update::Stopped);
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
