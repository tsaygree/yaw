#![cfg(windows)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Mica for the settings window (DESIGN.md §9.6): `backdrop::apply_mica` asks Windows for the main
//! window's system backdrop and extends the frame through the client area, and reports a failure
//! when Windows refuses. The windows here are hidden top-level STATIC windows, never shown, and
//! destroyed on the thread that created them, even when an assertion fails. Nothing else on the
//! desktop changes.
//!
//! The backdrop type is read through a local `DwmGetWindowAttribute` declaration, so this file
//! needs no Windows binding feature the crate doesn't already use. The new API is imported inside
//! each test.

use std::ffi::c_void;

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WS_OVERLAPPEDWINDOW,
};
use windows::core::w;

/// The first Windows build with a documented Win32 system backdrop (Windows 11 22H2).
const MICA_BUILD: u32 = 22_621;
/// `DWMWA_SYSTEMBACKDROP_TYPE`.
const SYSTEMBACKDROP_TYPE: u32 = 38;
/// `DWMSBT_MAINWINDOW`: Mica.
const MAINWINDOW: u32 = 2;

#[link(name = "dwmapi", kind = "raw-dylib")]
unsafe extern "system" {
    /// Read a DWM attribute of a window into `value`, `size` bytes.
    fn DwmGetWindowAttribute(window: *mut c_void, attribute: u32, value: *mut c_void, size: u32) -> i32;
}

/// A hidden top-level STATIC window, destroyed when dropped.
struct HiddenWindow(Option<HWND>);

impl HiddenWindow {
    /// Create the window on this thread: overlapped style, never `WS_VISIBLE`.
    fn new() -> Self {
        // SAFETY: STATIC is a system class; the class and window names are static NUL-terminated
        // literals; there is no parent, menu, instance or creation parameter. Without WS_VISIBLE
        // the window is never shown.
        let window = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!("YAW backdrop test"),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                200,
                200,
                None,
                None,
                None,
                None,
            )
        }
        .expect("a hidden window is created");
        Self(Some(window))
    }

    /// The window's handle as the API takes it.
    fn handle(&self) -> isize {
        self.0.expect("the window is alive").0 as isize
    }

    /// Destroy the window now and return its former handle.
    fn destroy(mut self) -> isize {
        let window = self.0.take().expect("the window is alive");
        // SAFETY: this thread created the window, and it has not been destroyed yet.
        unsafe { DestroyWindow(window) }.expect("the window is destroyed");
        window.0 as isize
    }

    /// The window's `DWMWA_SYSTEMBACKDROP_TYPE`.
    fn backdrop_type(&self) -> u32 {
        let window = self.0.expect("the window is alive");
        let mut value: u32 = u32::MAX;
        let size = u32::try_from(std::mem::size_of::<u32>()).unwrap();
        // SAFETY: `window` is a live window created on this thread; `value` is a live, aligned u32
        // of `size` bytes that outlives the call.
        let result = unsafe {
            DwmGetWindowAttribute(
                window.0,
                SYSTEMBACKDROP_TYPE,
                (&raw mut value).cast::<c_void>(),
                size,
            )
        };
        assert!(
            result >= 0,
            "DwmGetWindowAttribute(DWMWA_SYSTEMBACKDROP_TYPE) failed: HRESULT {result:#010x}"
        );
        value
    }
}

impl Drop for HiddenWindow {
    fn drop(&mut self) {
        if let Some(window) = self.0.take() {
            // SAFETY: this thread created the window, and it has not been destroyed yet.
            let _ = unsafe { DestroyWindow(window) };
        }
    }
}

#[test]
fn mica_applies_to_a_window() {
    use yaw_windows::backdrop::apply_mica;

    let build = yaw_windows::capability::build().expect("the Windows build is readable");
    if build < MICA_BUILD {
        // The shell decides from the build whether to ask (src-tauri/tests/backdrop.rs). Below
        // 22621 Windows documents no system backdrop, so there is nothing to assert here.
        return;
    }
    let window = HiddenWindow::new();
    assert_eq!(
        apply_mica(window.handle()),
        Ok(()),
        "build {build}: Mica applies to a live window"
    );
    assert_eq!(
        window.backdrop_type(),
        MAINWINDOW,
        "build {build}: the system backdrop is DWMSBT_MAINWINDOW"
    );
}

#[test]
fn mica_fails_without_a_live_window() {
    use yaw_windows::backdrop::apply_mica;

    let former = HiddenWindow::new().destroy();
    assert!(apply_mica(former).is_err(), "a destroyed window's handle fails");
    assert!(apply_mica(0).is_err(), "no window fails");
}
