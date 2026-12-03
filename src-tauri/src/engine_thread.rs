//! The single engine owner, inbox, bounded timer and event-source lifecycle.
use crate::runner::{Answer, Report, Runner};
use jiff::{SignedDuration, Timestamp, ZonedDateTime};
use std::io;
use std::marker::PhantomData;
use std::rc::Rc;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use yaw_core::contract::{Command, Snapshot};
use yaw_core::engine::{Capabilities, Message, Platform};
use yaw_core::interfaces::{DisplayNames, Drawing, Failure, PictureFolder, Store, SystemTheme, Wallpaper};
use yaw_core::slideshow::Random;

pub const SAFETY_CHECK: Duration = Duration::from_secs(60);

pub fn wait_time(next: Timestamp, now: Timestamp) -> Duration {
    if next <= now {
        return Duration::ZERO;
    }
    Duration::try_from(next.duration_since(now))
        .unwrap_or(SAFETY_CHECK)
        .min(SAFETY_CHECK)
}

pub trait Clock {
    fn now(&mut self) -> ZonedDateTime;
    fn zone_changed(&mut self);
}

#[derive(Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&mut self) -> ZonedDateTime {
        ZonedDateTime::now()
    }
    fn zone_changed(&mut self) {
        jiff::tz::reset_system_time_zone_cache();
    }
}

pub trait EventSource {
    fn is_running(&self) -> bool;
}

impl EventSource for yaw_windows::system_events::SystemEvents {
    fn is_running(&self) -> bool {
        self.is_running()
    }
}

pub struct ComApartment {
    _thread_affine: PhantomData<Rc<()>>,
}

impl ComApartment {
    pub fn enter() -> io::Result<Self> {
        // SAFETY: called on the owning worker; each successful call is balanced by Drop there.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
            .ok()
            .map_err(io::Error::other)?;
        Ok(Self {
            _thread_affine: PhantomData,
        })
    }
}

impl Drop for ComApartment {
    fn drop(&mut self) {
        // SAFETY: this non-Send guard owns one successful initialization on this thread.
        unsafe {
            CoUninitialize();
        }
    }
}

pub struct Setup<M, P, C, E, A> {
    pub make: M,
    pub capabilities: Capabilities,
    pub report: P,
    pub clock: C,
    pub events: E,
    pub apartment: A,
}

// Keep messages by value, as at the core's message boundary.
#[allow(clippy::large_enum_variant)]
enum Input {
    Message(Message),
    Ask(Command, Sender<Option<Answer>>),
    Stop,
}

/// The engine thread can't answer a command: it has ended, or its runner stopped after repeated
/// internal errors (DESIGN.md §4.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unavailable;

impl std::fmt::Display for Unavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the engine is not running")
    }
}

impl std::error::Error for Unavailable {}

#[derive(Clone)]
pub struct Inbox {
    sender: Sender<Input>,
}

/// A queued request's own reply channel (see [`Inbox::ask`]).
pub struct Pending {
    receiver: mpsc::Receiver<Option<Answer>>,
}
impl Pending {
    /// Block until this request's answer arrives; `Unavailable` once the engine has stopped.
    pub fn wait(self) -> Result<Answer, Unavailable> {
        self.receiver.recv().map_err(|_| Unavailable)?.ok_or(Unavailable)
    }
}

impl Inbox {
    pub fn send(&self, message: Message) -> bool {
        self.sender.send(Input::Message(message)).is_ok()
    }

    /// Send a window command and wait for the engine's reply: the full snapshot after it. Blocks
    /// until the engine thread has handled everything queued before it, so never call it on
    /// Tauri's main thread.
    pub fn command(&self, command: Command) -> Result<Snapshot, Unavailable> {
        self.ask(command)?.wait().map(|answer| answer.snapshot)
    }

    /// Queue a command in order with the messages without waiting; the answer comes through the
    /// returned [`Pending`], whose channel belongs to this request alone.
    pub fn ask(&self, command: Command) -> Result<Pending, Unavailable> {
        let (reply, answer) = mpsc::channel();
        self.sender
            .send(Input::Ask(command, reply))
            .map_err(|_| Unavailable)?;
        // A receive error means the worker ended before answering and dropped the queued input.
        Ok(Pending { receiver: answer })
    }
}

pub struct EngineThread {
    inbox: Inbox,
    worker: JoinHandle<()>,
}

fn join(worker: JoinHandle<()>) -> io::Result<()> {
    worker.join().map_err(|payload| {
        std::mem::forget(payload);
        io::Error::other("engine worker ended unexpectedly")
    })
}

impl EngineThread {
    pub fn inbox(&self) -> Inbox {
        self.inbox.clone()
    }
    pub fn is_running(&self) -> bool {
        !self.worker.is_finished()
    }
    pub fn stop(self) -> io::Result<()> {
        let _ = self.inbox.sender.send(Input::Stop);
        join(self.worker)
    }
}

pub fn spawn<T, W, F, S, R, M, P, C, E, A, H, G>(setup: Setup<M, P, C, E, A>) -> io::Result<EngineThread>
where
    T: SystemTheme + 'static,
    W: Wallpaper + DisplayNames + 'static,
    F: PictureFolder + Drawing + 'static,
    S: Store + 'static,
    R: Random + 'static,
    M: FnMut() -> (Platform<T, W, F, S>, R) + Send + 'static,
    P: Report + Send + 'static,
    C: Clock + Send + 'static,
    E: FnMut(Inbox) -> Result<H, Failure> + Send + 'static,
    H: EventSource + 'static,
    A: FnOnce() -> io::Result<G> + Send + 'static,
    G: 'static,
{
    let (sender, receiver) = mpsc::channel();
    let inbox = Inbox { sender };
    let source_inbox = inbox.clone();
    let (ready, readiness) = mpsc::channel();
    let worker = thread::Builder::new().name("yaw-engine".into()).spawn(move || {
        let apartment = match (setup.apartment)() {
            Ok(guard) => guard,
            Err(error) => {
                let _ = ready.send(Err(error));
                return;
            }
        };
        if ready.send(Ok(())).is_err() {
            return;
        }
        let mut clock = setup.clock;
        let mut events = setup.events;
        let mut runner = Runner::start(setup.make, setup.capabilities, setup.report, &clock.now());
        let mut source: Option<H> = None;
        let mut last_attempt: Option<Timestamp> = None;
        loop {
            if runner.is_stopped() {
                break;
            }
            let now = clock.now().timestamp();
            if source.as_ref().is_some_and(|handle| !handle.is_running()) {
                source = None;
            }
            let retry = last_attempt.and_then(|at| at.checked_add(SignedDuration::from_secs(60)).ok());
            if source.is_none()
                && (last_attempt.is_none_or(|at| now < at) || retry.is_some_and(|at| now >= at))
            {
                last_attempt = Some(now);
                source = events(source_inbox.clone()).ok();
            }
            let mut deadline = runner.next_check().unwrap_or(Timestamp::MAX);
            if source.is_none()
                && let Some(retry) =
                    last_attempt.and_then(|at| at.checked_add(SignedDuration::from_secs(60)).ok())
            {
                deadline = deadline.min(retry);
            }
            match receiver.recv_timeout(wait_time(deadline, now)) {
                Ok(Input::Message(message)) => {
                    if matches!(&message, Message::ClockChanged) {
                        clock.zone_changed();
                    }
                    runner.handle(message, &clock.now());
                }
                Ok(Input::Ask(command, reply)) => {
                    let _ = reply.send(runner.ask(command, &clock.now()));
                }
                Err(RecvTimeoutError::Timeout) => runner.handle(Message::Tick, &clock.now()),
                Ok(Input::Stop) | Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        drop(source);
        drop(runner);
        drop(apartment);
    })?;
    match readiness.recv() {
        Ok(Ok(())) => Ok(EngineThread { inbox, worker }),
        Ok(Err(error)) => {
            let _ = join(worker);
            Err(error)
        }
        Err(_) => {
            let _ = join(worker);
            Err(io::Error::other("engine apartment readiness disconnected"))
        }
    }
}
