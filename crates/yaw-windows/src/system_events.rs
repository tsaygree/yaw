//! Windows broadcasts delivered through an owned worker and hidden top-level window.
//!
//! Sinks must be nonblocking: only enqueue engine messages. A sink must not own/drop its
//! event source. Drop waits for current callback work and should run on another thread.

use std::cell::RefCell;
use std::mem::{forget, size_of};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::RemoteDesktop::*;
use windows::Win32::System::Threading::{CreateEventW, INFINITE, SetEvent};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PWSTR, w};
use yaw_core::engine::Message;
use yaw_core::interfaces::{Failure, FailureCause};

type Sink = Box<dyn FnMut(Message) + Send>;
thread_local! {
    static SINK: RefCell<Option<Sink>> = RefCell::new(None);
}

/// Translate only the system notifications consumed by the engine, without OS calls.
pub fn message_for(message: u32, wparam: WPARAM) -> Option<Message> {
    match message {
        WM_POWERBROADCAST
            if wparam.0 == PBT_APMRESUMEAUTOMATIC as usize || wparam.0 == PBT_APMRESUMESUSPEND as usize =>
        {
            Some(Message::Woke)
        }
        WM_WTSSESSION_CHANGE if wparam.0 == WTS_SESSION_LOCK as usize => Some(Message::Locked),
        WM_WTSSESSION_CHANGE
            if wparam.0 == WTS_SESSION_UNLOCK as usize || wparam.0 == WTS_SESSION_LOGON as usize =>
        {
            Some(Message::Unlocked)
        }
        WM_TIMECHANGE => Some(Message::ClockChanged),
        WM_DISPLAYCHANGE => Some(Message::DisplaysChanged),
        _ => None,
    }
}

/// Translate Windows 11's WTS session flags, leaving unknown state explicit.
pub fn lock_state(session_flags: i32) -> Option<Message> {
    match session_flags {
        0 => Some(Message::Locked),   // WTS_SESSIONSTATE_LOCK
        1 => Some(Message::Unlocked), // WTS_SESSIONSTATE_UNLOCK
        _ => None,
    }
}

fn not_ready() -> Failure {
    Failure::short_lived(FailureCause::NotReady)
}

/// Owns the worker, its window, and the stop event borrowed by the worker.
pub struct SystemEvents {
    window: usize,
    stop: usize,
    worker: Option<JoinHandle<()>>,
}

impl SystemEvents {
    /// Start and deliver the known initial lock state before returning successfully.
    /// All setup failures, including an unknown lock state, are retryable NotReady.
    pub fn start<F: FnMut(Message) + Send + 'static>(sink: F) -> Result<Self, Failure> {
        // SAFETY: unnamed event with no security attributes; this handle owns its lifetime.
        let stop = unsafe { CreateEventW(None, true, false, None) }.map_err(|_| not_ready())?;
        let stop_id = stop.0 as usize;
        let (sender, receiver) = mpsc::channel();
        let worker = match thread::Builder::new()
            .name("yaw-system-events".into())
            .spawn(move || run(stop_id, Box::new(sink), sender))
        {
            Ok(worker) => worker,
            Err(_) => {
                // SAFETY: no worker exists and this is the sole event owner.
                let _ = unsafe { CloseHandle(stop) };
                return Err(not_ready());
            }
        };
        if let Ok(Ok(window)) = receiver.recv() {
            return Ok(Self {
                window,
                stop: stop_id,
                worker: Some(worker),
            });
        }
        let _ = worker.join();
        // SAFETY: the joined worker can no longer use the event.
        let _ = unsafe { CloseHandle(stop) };
        Err(not_ready())
    }

    /// Borrowed observation of the window, valid only while its worker remains running.
    pub fn window(&self) -> HWND {
        HWND(self.window as *mut _)
    }

    /// Observe worker health; this does not guarantee subsequent delivery.
    pub fn is_running(&self) -> bool {
        self.worker.as_ref().is_some_and(|worker| !worker.is_finished())
    }
}

impl Drop for SystemEvents {
    fn drop(&mut self) {
        let stop = HANDLE(self.stop as *mut _);
        // SAFETY: the owning handle has not closed this event.
        let signaled = unsafe { SetEvent(stop) }.is_ok();
        if let Some(worker) = self.worker.take() {
            if !signaled || worker.thread().id() == thread::current().id() {
                // Detach and retain the native event rather than self-join, hang on a failed
                // signal, or close a handle still used by a wait.
                return;
            }
            let _ = worker.join();
            // SAFETY: the worker has ended, so it no longer borrows the event.
            let _ = unsafe { CloseHandle(stop) };
        }
    }
}

fn deliver(message: Message) {
    SINK.with(|slot| {
        if let Ok(mut slot) = slot.try_borrow_mut()
            && let Some(sink) = slot.as_mut()
            && let Err(payload) = catch_unwind(AssertUnwindSafe(|| sink(message)))
        {
            // An arbitrary panic payload may itself panic on destruction across the FFI call.
            forget(payload);
        }
    });
}

unsafe extern "system" fn window_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if message == WM_CLOSE {
        return LRESULT(0);
    }
    if let Some(message) = message_for(message, wparam) {
        deliver(message);
    }
    if message == WM_POWERBROADCAST {
        return LRESULT(1);
    }
    // SAFETY: forward the unchanged callback arguments for this native window.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

fn initial_state() -> Result<Message, Failure> {
    let mut buffer = PWSTR::null();
    let mut bytes = 0;
    // SAFETY: outputs are initialized writable locals; None denotes the current server.
    let queried = unsafe {
        WTSQuerySessionInformationW(
            None,
            WTS_CURRENT_SESSION,
            WTSSessionInfoEx,
            &mut buffer,
            &mut bytes,
        )
    };
    let state = if queried.is_ok() && !buffer.is_null() && bytes as usize >= size_of::<WTSINFOEXW>() {
        // SAFETY: WTS returned a non-null allocation large enough for this information class.
        let info = unsafe { &*buffer.0.cast::<WTSINFOEXW>() };
        if info.Level == 1 {
            // SAFETY: Level selects the level-1 union member. Read no personal fields.
            lock_state(unsafe { info.Data.WTSInfoExLevel1.SessionFlags })
        } else {
            None
        }
    } else {
        None
    };
    if !buffer.is_null() {
        // SAFETY: every non-null allocation returned by WTS is freed exactly once here.
        unsafe { WTSFreeMemory(buffer.0.cast()) };
    }
    state.ok_or_else(not_ready)
}

fn create_window() -> Result<HWND, Failure> {
    // SAFETY: no module name requests the current executable module, which remains loaded.
    let instance = HINSTANCE(unsafe { GetModuleHandleW(None) }.map_err(|_| not_ready())?.0);
    let class = WNDCLASSW {
        lpfnWndProc: Some(window_proc),
        hInstance: instance,
        lpszClassName: w!("YawSystemEvents"),
        ..Default::default()
    };
    // SAFETY: the class has a static name and callback, with the matching live module.
    if unsafe { RegisterClassW(&class) } == 0 {
        // SAFETY: read the registration failure immediately on this thread.
        if unsafe { GetLastError() } != ERROR_CLASS_ALREADY_EXISTS {
            return Err(not_ready());
        }
    }
    // SAFETY: registered static class, valid instance, no owner/parent or extra parameters.
    // No WS_VISIBLE/WS_CHILD: this is an unshown top-level broadcast recipient.
    unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("YawSystemEvents"),
            w!(""),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        )
    }
    .map_err(|_| not_ready())
}

fn cleanup(window: HWND, registered: bool) {
    let sink = SINK.with(|slot| slot.take());
    if registered {
        // SAFETY: registration succeeded for this window, which is still alive.
        let _ = unsafe { WTSUnRegisterSessionNotification(window) };
    }
    // SAFETY: only its creating worker destroys this live window; TLS is already empty.
    let _ = unsafe { DestroyWindow(window) };
    drop(sink);
}

fn run(stop: usize, sink: Sink, sender: mpsc::Sender<Result<usize, Failure>>) {
    let window = match create_window() {
        Ok(window) => window,
        Err(error) => {
            drop(sink);
            let _ = sender.send(Err(error));
            return;
        }
    };
    // SAFETY: this worker owns the live window and requests only its own session.
    let registered = unsafe { WTSRegisterSessionNotification(window, NOTIFY_FOR_THIS_SESSION) }.is_ok();
    let initial = if registered {
        initial_state()
    } else {
        Err(not_ready())
    };
    let initial = match initial {
        Ok(message) => message,
        Err(error) => {
            cleanup(window, registered);
            drop(sink);
            let _ = sender.send(Err(error));
            return;
        }
    };
    SINK.with(|slot| *slot.borrow_mut() = Some(sink));
    deliver(initial);
    if sender.send(Ok(window.0 as usize)).is_err() {
        cleanup(window, registered);
        return;
    }
    let handles = [HANDLE(stop as *mut _)];
    loop {
        // SAFETY: the owner keeps the borrowed stop event open until this worker is joined.
        let result = unsafe {
            MsgWaitForMultipleObjectsEx(Some(&handles), INFINITE, QS_ALLINPUT, MWMO_INPUTAVAILABLE)
        };
        if result.0 != WAIT_OBJECT_0.0 + 1 {
            break;
        }
        let mut message = MSG::default();
        // SAFETY: valid writable message storage, restricted to this worker's queue.
        // Remove at most one posted message before returning to the stop-aware wait.
        if unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool()
            && message.message != WM_QUIT
        {
            // SAFETY: dispatch the message just obtained from this thread's native queue.
            unsafe { DispatchMessageW(&message) };
        }
    }
    cleanup(window, registered);
}
