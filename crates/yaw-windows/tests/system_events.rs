#![cfg(windows)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! The system-event source (DESIGN.md §4.2): the pure mapping from Windows messages to engine
//! messages, and the live hidden window on its own worker thread.
//!
//! The live tests send messages only to the source's own window, with `SendMessageTimeoutW` and a
//! 5 s limit; they never broadcast and never change a setting. Windows' own broadcasts (display,
//! clock, session) may reach the window while a test runs, so no test asserts that the sink saw
//! nothing else. Instead the recording sink answers each synthetic send with `ReplyMessage(tag +
//! index of the engine message)`: only the sender of that send receives the answer, so an answer
//! proves which engine message that one send produced, in which instance.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread::{self, ThreadId};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    GA_PARENT, GetAncestor, GetDesktopWindow, IsWindow, IsWindowVisible, PBT_APMPOWERSTATUSCHANGE,
    PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMECRITICAL, PBT_APMRESUMESUSPEND, PBT_APMSUSPEND,
    PBT_POWERSETTINGCHANGE, PostMessageW, ReplyMessage, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_CLOSE,
    WM_DEVICECHANGE, WM_DISPLAYCHANGE, WM_NULL, WM_POWERBROADCAST, WM_QUERYENDSESSION, WM_SETTINGCHANGE,
    WM_TIMECHANGE, WM_WTSSESSION_CHANGE, WTS_CONSOLE_CONNECT, WTS_CONSOLE_DISCONNECT, WTS_REMOTE_CONNECT,
    WTS_REMOTE_DISCONNECT, WTS_SESSION_CREATE, WTS_SESSION_LOCK, WTS_SESSION_LOGOFF, WTS_SESSION_LOGON,
    WTS_SESSION_REMOTE_CONTROL, WTS_SESSION_TERMINATE, WTS_SESSION_UNLOCK,
};
use yaw_core::engine::Message;

/// Every wait in these tests: startup, a send, a drop, a search through the records.
const WAIT: Duration = Duration::from_secs(5);
const WAIT_MS: u32 = 5000;

/// Reply tags of the two instances; the reply is the tag plus the engine message's index.
const TAG_A: usize = 0x5900;
const TAG_B: usize = 0x5A00;
/// What a panicking sink replies before it panics.
const PANIC_REPLY: usize = 0x59FF;

/// Sink modes.
const REPLY: u8 = 0;
const SILENT: u8 = 1;
const PANIC: u8 = 2;

/// One delivery: the engine message and the thread that called the sink.
type Record = (Message, ThreadId);

/// The index of an engine message in the replies; `None` for a message the source never sends.
fn index(message: &Message) -> Option<usize> {
    match message {
        Message::Woke => Some(1),
        Message::Locked => Some(2),
        Message::Unlocked => Some(3),
        Message::ClockChanged => Some(4),
        Message::DisplaysChanged => Some(5),
        _ => None,
    }
}

/// Fails the test for a message the source must never deliver.
fn known(record: &Record) {
    assert!(
        index(&record.0).is_some(),
        "the source delivered an unexpected message: {:?}",
        record.0
    );
}

/// A recording sink with its tag, the receiver of its records and its mode switch.
///
/// Reply mode records, then answers the current send with `tag + index`. Silent mode only records.
/// Panic mode records, answers `PANIC_REPLY`, then panics. An unexpected message is recorded and
/// gets no answer, so the send and `known` both fail. Outside a send (the initial lock state)
/// `ReplyMessage` has no sender and does nothing.
fn recorder(
    tag: usize,
) -> (
    impl FnMut(Message) + Send + 'static,
    Receiver<Record>,
    Arc<AtomicU8>,
) {
    let (sender, records) = mpsc::channel();
    let mode = Arc::new(AtomicU8::new(REPLY));
    let switch = Arc::clone(&mode);
    let sink = move |message: Message| {
        let current = switch.load(Ordering::SeqCst);
        let reply = index(&message).map(|index| tag + index);
        let _ = sender.send((message, thread::current().id()));
        match (current, reply) {
            (REPLY, Some(reply)) => answer(reply),
            (PANIC, _) => {
                answer(PANIC_REPLY);
                panic!("the test sink panics on purpose");
            }
            _ => {}
        }
    };
    (sink, records, mode)
}

/// Answers the send being handled on this thread, if there is one.
fn answer(reply: usize) {
    // SAFETY: ReplyMessage only affects the message this thread is handling; outside a send from
    // another thread it does nothing and returns false, which is ignored.
    let _ = unsafe { ReplyMessage(LRESULT(reply as isize)) };
}

/// Sends a message to this window only, with a 5 s limit, and returns the message's result.
fn send(window: HWND, message: u32, wparam: usize) -> usize {
    let mut result = 0usize;
    // SAFETY: the window belongs to this test's source; the result pointer outlives the call.
    let answered = unsafe {
        SendMessageTimeoutW(
            window,
            message,
            WPARAM(wparam),
            LPARAM(0),
            SMTO_ABORTIFHUNG,
            WAIT_MS,
            Some(&mut result),
        )
    };
    assert_ne!(
        answered.0, 0,
        "no answer within 5 s to message {message:#x} with wParam {wparam:#x}"
    );
    result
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

    fn get(&self) -> &T {
        self.0.as_ref().expect("the guard still owns its handle")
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

/// The record the sink received before `start` returned.
fn initial(records: &Receiver<Record>) -> Record {
    match records.try_recv() {
        Ok(record) => record,
        Err(error) => panic!("start returned before the sink received the lock state: {error:?}"),
    }
}

/// Drains the records until the sink is gone, under one fixed 5 s deadline. Every drained record
/// must be a message the source delivers.
fn drain_until_disconnected(records: &Receiver<Record>) {
    let deadline = Instant::now() + WAIT;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match records.recv_timeout(left) {
            Ok(record) => known(&record),
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {
                panic!("the sink was not released within 5 s of the drop")
            }
        }
    }
}

fn is_window(window: HWND) -> bool {
    // SAFETY: IsWindow accepts any handle value, including a destroyed one.
    unsafe { IsWindow(Some(window)) }.as_bool()
}

#[test]
fn message_for_maps_resume_lock_unlock_logon_clock_and_display() {
    use yaw_windows::system_events::message_for;

    let power = |code: u32| message_for(WM_POWERBROADCAST, WPARAM(code as usize));
    let session = |code: u32| message_for(WM_WTSSESSION_CHANGE, WPARAM(code as usize));

    assert_eq!(power(PBT_APMRESUMEAUTOMATIC), Some(Message::Woke));
    assert_eq!(power(PBT_APMRESUMESUSPEND), Some(Message::Woke));
    assert_eq!(session(WTS_SESSION_LOCK), Some(Message::Locked));
    assert_eq!(session(WTS_SESSION_UNLOCK), Some(Message::Unlocked));
    assert_eq!(session(WTS_SESSION_LOGON), Some(Message::Unlocked));
    for wparam in [0, usize::MAX] {
        assert_eq!(
            message_for(WM_TIMECHANGE, WPARAM(wparam)),
            Some(Message::ClockChanged),
            "WM_TIMECHANGE with wParam {wparam:#x}"
        );
        assert_eq!(
            message_for(WM_DISPLAYCHANGE, WPARAM(wparam)),
            Some(Message::DisplaysChanged),
            "WM_DISPLAYCHANGE with wParam {wparam:#x}"
        );
    }
}

#[test]
fn message_for_ignores_everything_else() {
    use yaw_windows::system_events::message_for;

    let power = [
        PBT_APMSUSPEND as usize,
        PBT_APMPOWERSTATUSCHANGE as usize,
        PBT_POWERSETTINGCHANGE as usize,
        PBT_APMRESUMECRITICAL as usize,
        0,
        usize::MAX,
    ];
    for wparam in power {
        assert_eq!(
            message_for(WM_POWERBROADCAST, WPARAM(wparam)),
            None,
            "WM_POWERBROADCAST with wParam {wparam:#x}"
        );
    }

    let session = [
        WTS_CONSOLE_CONNECT as usize,
        WTS_CONSOLE_DISCONNECT as usize,
        WTS_REMOTE_CONNECT as usize,
        WTS_REMOTE_DISCONNECT as usize,
        WTS_SESSION_LOGOFF as usize,
        WTS_SESSION_REMOTE_CONTROL as usize,
        WTS_SESSION_CREATE as usize,
        WTS_SESSION_TERMINATE as usize,
        0,
        usize::MAX,
    ];
    for wparam in session {
        assert_eq!(
            message_for(WM_WTSSESSION_CHANGE, WPARAM(wparam)),
            None,
            "WM_WTSSESSION_CHANGE with wParam {wparam:#x}"
        );
    }

    let unrelated = [
        WM_SETTINGCHANGE,
        WM_NULL,
        WM_QUERYENDSESSION,
        WM_DEVICECHANGE,
        WM_CLOSE,
        u32::MAX,
    ];
    let mapped_codes = [
        PBT_APMRESUMEAUTOMATIC,
        PBT_APMRESUMESUSPEND,
        WTS_SESSION_LOCK,
        WTS_SESSION_UNLOCK,
        WTS_SESSION_LOGON,
    ];
    for message in unrelated {
        for code in mapped_codes {
            assert_eq!(
                message_for(message, WPARAM(code as usize)),
                None,
                "message {message:#x} with wParam {code:#x}"
            );
        }
    }
}

#[test]
fn lock_state_maps_session_flags() {
    use yaw_windows::system_events::lock_state;

    // WTS_SESSIONSTATE_LOCK
    assert_eq!(lock_state(0), Some(Message::Locked));
    // WTS_SESSIONSTATE_UNLOCK
    assert_eq!(lock_state(1), Some(Message::Unlocked));
    // WTS_SESSIONSTATE_UNKNOWN (0xFFFFFFFF)
    assert_eq!(lock_state(-1), None);
    // Not a session state flag.
    assert_eq!(lock_state(2), None);
    assert_eq!(lock_state(i32::MAX), None);
}

#[test]
fn start_gives_the_lock_state_first_before_returning() {
    use yaw_windows::system_events::SystemEvents;

    let (sink, records, _mode) = recorder(TAG_A);
    let events = Guard::new(within(move || SystemEvents::start(sink)).expect("start failed"));

    let (message, worker) = initial(&records);
    assert!(
        matches!(message, Message::Locked | Message::Unlocked),
        "the first record is the lock state, not {message:?}"
    );
    assert_ne!(worker, thread::current().id());
    events.dispose();
}

#[test]
fn start_creates_a_hidden_top_level_window_and_drop_destroys_it() {
    use yaw_windows::system_events::SystemEvents;

    fn send_and_sync<T: Send + Sync>() {}
    send_and_sync::<SystemEvents>();

    let (sink, _records, _mode) = recorder(TAG_A);
    let events = Guard::new(within(move || SystemEvents::start(sink)).expect("start failed"));
    let window = events.get().window();

    assert!(is_window(window));
    // SAFETY: the window is alive (checked above); both calls only read its state.
    let (visible, parent) = unsafe { (IsWindowVisible(window), GetAncestor(window, GA_PARENT)) };
    assert!(!visible.as_bool(), "the window is hidden");
    // SAFETY: GetDesktopWindow has no preconditions.
    assert_eq!(parent, unsafe { GetDesktopWindow() }, "a top-level window");
    assert!(events.get().is_running());

    events.dispose();
    assert!(!is_window(window), "the drop destroyed the window");
}

#[test]
fn each_mapped_message_reaches_the_sink_as_its_engine_message() {
    use yaw_windows::system_events::SystemEvents;

    let (sink, _records, _mode) = recorder(TAG_A);
    let events = Guard::new(within(move || SystemEvents::start(sink)).expect("start failed"));
    let window = events.get().window();

    let mapped = [
        (WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC as usize, 1),
        (WM_POWERBROADCAST, PBT_APMRESUMESUSPEND as usize, 1),
        (WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK as usize, 2),
        (WM_WTSSESSION_CHANGE, WTS_SESSION_UNLOCK as usize, 3),
        (WM_WTSSESSION_CHANGE, WTS_SESSION_LOGON as usize, 3),
        (WM_TIMECHANGE, 0, 4),
        (WM_TIMECHANGE, usize::MAX, 4),
        (WM_DISPLAYCHANGE, 0, 5),
        (WM_DISPLAYCHANGE, usize::MAX, 5),
    ];
    for (message, wparam, index) in mapped {
        assert_eq!(
            send(window, message, wparam),
            TAG_A + index,
            "message {message:#x} with wParam {wparam:#x}"
        );
    }

    assert_eq!(
        send(window, WM_POWERBROADCAST, PBT_APMSUSPEND as usize),
        1,
        "an ignored power event still returns TRUE"
    );
    assert_eq!(
        send(window, WM_WTSSESSION_CHANGE, WTS_CONSOLE_CONNECT as usize),
        0,
        "an ignored session event gets the default result"
    );
    events.dispose();
}

#[test]
fn power_broadcast_returns_true() {
    use yaw_windows::system_events::SystemEvents;

    let (sink, _records, mode) = recorder(TAG_A);
    let events = Guard::new(within(move || SystemEvents::start(sink)).expect("start failed"));
    let window = events.get().window();
    mode.store(SILENT, Ordering::SeqCst);

    assert_eq!(
        send(window, WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC as usize),
        1
    );
    assert_eq!(send(window, WM_POWERBROADCAST, PBT_APMSUSPEND as usize), 1);
    events.dispose();
}

#[test]
fn a_panicking_sink_keeps_receiving_later_messages() {
    use yaw_windows::system_events::SystemEvents;

    let (sink, _records, mode) = recorder(TAG_A);
    let events = Guard::new(within(move || SystemEvents::start(sink)).expect("start failed"));
    let window = events.get().window();

    mode.store(PANIC, Ordering::SeqCst);
    assert_eq!(send(window, WM_TIMECHANGE, 0), PANIC_REPLY);

    mode.store(REPLY, Ordering::SeqCst);
    assert_eq!(send(window, WM_DISPLAYCHANGE, 0), TAG_A + 5);
    assert!(events.get().is_running());
    events.dispose();
}

#[test]
fn two_instances_are_independent() {
    use yaw_windows::system_events::SystemEvents;

    let (sink_a, records_a, _mode_a) = recorder(TAG_A);
    let (sink_b, records_b, _mode_b) = recorder(TAG_B);
    let a = Guard::new(within(move || SystemEvents::start(sink_a)).expect("start A failed"));
    let b = Guard::new(within(move || SystemEvents::start(sink_b)).expect("start B failed"));
    let (_, worker_a) = initial(&records_a);
    let (_, worker_b) = initial(&records_b);
    assert_ne!(worker_a, worker_b);
    assert_ne!(worker_a, thread::current().id());
    assert_ne!(worker_b, thread::current().id());

    for (events, tag) in [(&a, TAG_A), (&b, TAG_B)] {
        let window = events.get().window();
        assert_eq!(send(window, WM_TIMECHANGE, 0), tag + 4);
        assert_eq!(send(window, WM_DISPLAYCHANGE, 0), tag + 5);
    }

    a.dispose();
    b.dispose();
    for (records, worker) in [(&records_a, worker_a), (&records_b, worker_b)] {
        for record in records.try_iter() {
            known(&record);
            assert_eq!(record.1, worker, "{:?} came from another thread", record.0);
        }
    }
}

#[test]
fn outside_close_does_not_stop_the_window() {
    use yaw_windows::system_events::SystemEvents;

    let (sink, _records, _mode) = recorder(TAG_A);
    let events = Guard::new(within(move || SystemEvents::start(sink)).expect("start failed"));
    let window = events.get().window();

    assert_eq!(send(window, WM_CLOSE, 0), 0);
    assert!(is_window(window), "WM_CLOSE leaves the window alive");
    assert_eq!(send(window, WM_TIMECHANGE, 0), TAG_A + 4);
    assert!(events.get().is_running());
    events.dispose();
}

#[test]
fn drop_ends_the_worker_and_releases_the_sink() {
    use yaw_windows::system_events::SystemEvents;

    // The sink owns the channel's only sender.
    let (sink, records, _mode) = recorder(TAG_A);
    let events = Guard::new(within(move || SystemEvents::start(sink)).expect("start failed"));

    events.dispose();
    drain_until_disconnected(&records);
}

#[test]
fn drop_stops_the_worker_with_posted_messages_waiting() {
    use yaw_windows::system_events::SystemEvents;

    let (sink, _records, _mode) = recorder(TAG_A);
    let events = Guard::new(within(move || SystemEvents::start(sink)).expect("start failed"));
    let window = events.get().window();

    for _ in 0..1000 {
        // SAFETY: posts a no-op message to this test's own window; a full queue only fails the
        // post, which is ignored.
        let _ = unsafe { PostMessageW(Some(window), WM_NULL, WPARAM(0), LPARAM(0)) };
    }
    events.dispose();
    assert!(!is_window(window), "the drop destroyed the window");
}
