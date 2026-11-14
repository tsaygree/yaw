#![cfg(windows)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Opt-in desktop tests of the system-event source (DESIGN.md §4.2): real lock, sign-in, sleep
//! and wake. They change no setting, so there is nothing to restore; the maintainer supplies the
//! sign-in and the wake. Every test is ignored, so `cargo test` and every check skip them.
//!
//! Run them only with the maintainer at the PC, one at a time, single-threaded:
//!
//! ```text
//! cargo test -p yaw-windows --test desktop_events -- --ignored --test-threads=1
//! ```
//!
//! Order and the maintainer's part:
//!
//! 1. `locking_reports_locked_then_signing_in_reports_unlocked`: start it while signed in and
//!    unlocked. The test locks the screen itself. Leave the screen locked for a few seconds, so the
//!    test can start a second source while locked, then sign back in within 5 minutes.
//! 2. `sleeping_and_waking_reports_woke`: once it runs, choose Start > Power > Sleep, then wake the
//!    PC (and sign in) within 10 minutes.

use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use yaw_core::engine::Message;

#[link(name = "user32")]
unsafe extern "system" {
    /// Locks the workstation's display, like Windows+L.
    fn LockWorkStation() -> i32;
}

/// Startup, a drop, and the first record after start.
const WAIT: Duration = Duration::from_secs(5);

/// A sink that only enqueues what it receives.
fn channel_sink() -> (impl FnMut(Message) + Send + 'static, Receiver<Message>) {
    let (sender, messages) = mpsc::channel();
    let sink = move |message: Message| {
        let _ = sender.send(message);
    };
    (sink, messages)
}

/// Runs `work` on a helper thread and returns its result, failing after 5 s.
fn within<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    let (sender, result) = mpsc::channel();
    thread::spawn(move || {
        let _ = sender.send(work());
    });
    match result.recv_timeout(WAIT) {
        Ok(value) => value,
        Err(error) => panic!("the work did not finish within 5 s: {error:?}"),
    }
}

/// Drops `value` on a helper thread; true when the drop finished within 5 s.
fn drop_within<T: Send + 'static>(value: T) -> bool {
    let (sender, done) = mpsc::channel();
    thread::spawn(move || {
        drop(value);
        let _ = sender.send(());
    });
    done.recv_timeout(WAIT).is_ok()
}

/// Owns a handle so that every way out of a test drops it with the 5 s limit.
struct Guard<T: Send + 'static>(Option<T>);

impl<T: Send + 'static> Guard<T> {
    fn new(value: T) -> Self {
        Self(Some(value))
    }

    /// Drops the handle and requires the drop to finish within 5 s.
    fn dispose(mut self) {
        if let Some(value) = self.0.take() {
            assert!(drop_within(value), "the drop did not finish within 5 s");
        }
    }
}

impl<T: Send + 'static> Drop for Guard<T> {
    fn drop(&mut self) {
        if let Some(value) = self.0.take()
            && !drop_within(value)
            && !thread::panicking()
        {
            panic!("the drop did not finish within 5 s");
        }
    }
}

/// The message the sink received before `start` returned.
fn initial(messages: &Receiver<Message>) -> Message {
    match messages.try_recv() {
        Ok(message) => message,
        Err(error) => panic!("start returned before the sink received the lock state: {error:?}"),
    }
}

/// Waits for `wanted` until one fixed deadline, skipping other messages.
fn wait_for(messages: &Receiver<Message>, wanted: &Message, limit: Duration) {
    let deadline = Instant::now() + limit;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match messages.recv_timeout(left) {
            Ok(message) if &message == wanted => return,
            Ok(_) => {}
            Err(error) => panic!("no {wanted:?} within {limit:?}: {error:?}"),
        }
    }
}

#[test]
#[ignore = "desktop test: changes the real desktop; run only with the maintainer"]
fn locking_reports_locked_then_signing_in_reports_unlocked() {
    use yaw_windows::system_events::SystemEvents;

    let (sink_a, messages_a) = channel_sink();
    let a = Guard::new(within(move || SystemEvents::start(sink_a)).expect("start A failed"));
    assert_eq!(
        initial(&messages_a),
        Message::Unlocked,
        "start the test while signed in and unlocked"
    );

    // SAFETY: LockWorkStation takes no arguments and only asks Windows to lock the display.
    assert_ne!(unsafe { LockWorkStation() }, 0, "LockWorkStation failed");
    wait_for(&messages_a, &Message::Locked, Duration::from_secs(30));

    let (sink_b, messages_b) = channel_sink();
    let b = Guard::new(within(move || SystemEvents::start(sink_b)).expect("start B failed"));
    assert_eq!(initial(&messages_b), Message::Locked, "B started while locked");

    // The maintainer signs back in.
    wait_for(&messages_a, &Message::Unlocked, Duration::from_secs(5 * 60));

    let (sink_c, messages_c) = channel_sink();
    let c = Guard::new(within(move || SystemEvents::start(sink_c)).expect("start C failed"));
    assert_eq!(initial(&messages_c), Message::Unlocked, "C started after sign-in");

    a.dispose();
    b.dispose();
    c.dispose();
}

#[test]
#[ignore = "desktop test: changes the real desktop; run only with the maintainer"]
fn sleeping_and_waking_reports_woke() {
    use yaw_windows::system_events::SystemEvents;

    let (sink, messages) = channel_sink();
    let events = Guard::new(within(move || SystemEvents::start(sink)).expect("start failed"));

    // The maintainer chooses Start > Power > Sleep, then wakes the PC.
    wait_for(&messages, &Message::Woke, Duration::from_secs(10 * 60));
    events.dispose();
}
