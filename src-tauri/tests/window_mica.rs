#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(windows)]

//! The settings window keeps the backdrop it got when it opened (DESIGN.md §4.6, §9.6), on a real
//! hidden window:
//! - when the native layer refuses Mica, the window stays solid and its WebView2 follows both theme
//!   changes in the window color, without asking for Mica again;
//! - when Windows accepts Mica (build 22621 or later), the window's system backdrop is Mica, its
//!   WebView2 background is fully transparent, and a theme change paints no opaque color over it.
//!
//! This checks what the window asks Windows and WebView2 for, not what the compositor shows: the
//! visible Mica in light and dark stays a manual check. Below build 22621 the success case can't be
//! exercised; the window then stays solid.
//!
//! The windows are hidden and never focused, and their page never loads (the test build has no dev
//! server, so its dev URL is removed and the navigation handler refuses the app URL). The refusing
//! native layer is a double that makes no Windows call. Every wait polls with a deadline and only
//! fails the test; the controller always tells the app to exit, so a failure never hangs.

mod support;

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use support::TempDir;

/// How long one step may take.
const STEP_DEADLINE: Duration = Duration::from_secs(30);
/// How often a wait looks again.
const POLL: Duration = Duration::from_millis(100);

/// The first Windows build with a documented Win32 system backdrop (Windows 11 22H2).
const FIRST_MICA_BUILD: u32 = 22_621;
/// `DWMWA_SYSTEMBACKDROP_TYPE`.
const SYSTEMBACKDROP_TYPE: u32 = 38;
/// `DWMSBT_AUTO`: Windows chooses, which is no backdrop for a normal window.
const BACKDROP_AUTO: u32 = 0;
/// `DWMSBT_MAINWINDOW`: Mica.
const BACKDROP_MICA: u32 = 2;

/// WebView2's background as `[A, R, G, B]`.
const DARK: [u8; 4] = [0xff, 0x20, 0x20, 0x20];
const LIGHT: [u8; 4] = [0xff, 0xf3, 0xf3, 0xf3];
const TRANSPARENT: [u8; 4] = [0x00, 0x00, 0x00, 0x00];

#[link(name = "dwmapi", kind = "raw-dylib")]
unsafe extern "system" {
    /// Read a DWM attribute of a window into `value`, `size` bytes.
    fn DwmGetWindowAttribute(window: *mut c_void, attribute: u32, value: *mut c_void, size: u32) -> i32;
}

/// Poll `done` until it holds or the step deadline passes.
fn wait_until(what: &str, done: impl Fn() -> bool) -> Result<(), String> {
    let end = Instant::now() + STEP_DEADLINE;
    loop {
        if done() {
            return Ok(());
        }
        if Instant::now() >= end {
            return Err(format!("timed out waiting until {what}"));
        }
        thread::sleep(POLL);
    }
}

#[test]
fn settings_window_keeps_its_effective_backdrop() {
    use std::sync::{Arc, Mutex};
    use tauri::webview::PlatformWebview;
    use tauri::{AppHandle, Manager, Wry};
    use yaw_core::appearance::Theme;
    use yaw_core::interfaces::{Failure, FailureCause};
    use yaw_shell::bridge::{
        Backdrop, SETTINGS, apply_backdrop, is_open, keep_running, theme_changed, window,
    };
    use yaw_shell::native::{Native, WindowsNative};

    /// A native layer on build 26100 that refuses Mica without any Windows call, and records the
    /// window handles it was asked for.
    #[derive(Default)]
    struct FailingNative {
        calls: Mutex<Vec<isize>>,
    }

    impl Native for FailingNative {
        fn choose_picture(
            &self,
            _owner: Option<isize>,
            _spec: &yaw_core::native::DialogSpec,
        ) -> Result<Option<PathBuf>, Failure> {
            Ok(None)
        }

        fn choose_folder(
            &self,
            _owner: Option<isize>,
            _spec: &yaw_core::native::DialogSpec,
        ) -> Result<Option<PathBuf>, Failure> {
            Ok(None)
        }

        fn copy_text(&self, _owner: Option<isize>, _text: &str) -> Result<(), Failure> {
            Ok(())
        }

        fn open_background_settings(&self) -> Result<(), Failure> {
            Ok(())
        }

        fn windows_build(&self) -> Option<u32> {
            Some(26_100)
        }

        fn scan(&self, _folder: &Path, _include_subfolders: bool) -> Result<Vec<PathBuf>, Failure> {
            Err(Failure::lasting(FailureCause::NotFound))
        }

        fn thumbnail(&self, _path: &Path, _size: u32) -> Result<Vec<u8>, Failure> {
            Err(Failure::lasting(FailureCause::NotFound))
        }

        fn apply_mica(&self, window: isize) -> Result<(), Failure> {
            self.calls.lock().unwrap().push(window);
            Err(Failure::short_lived(FailureCause::Other))
        }
    }

    impl FailingNative {
        fn calls(&self) -> Vec<isize> {
            self.calls.lock().unwrap().clone()
        }
    }

    /// Run `job` on the main thread and wait for its result.
    fn on_main<T: Send + 'static>(
        handle: &AppHandle<Wry>,
        what: &str,
        job: impl FnOnce(&AppHandle<Wry>) -> Result<T, String> + Send + 'static,
    ) -> Result<T, String> {
        let (tx, rx) = mpsc::channel::<Result<T, String>>();
        let main = handle.clone();
        handle
            .run_on_main_thread(move || {
                let _ = tx.send(job(&main));
            })
            .map_err(|error| format!("{what}: the main thread is gone: {error}"))?;
        rx.recv_timeout(STEP_DEADLINE)
            .map_err(|_| format!("{what}: the main thread didn't answer"))?
            .map_err(|error| format!("{what}: {error}"))
    }

    /// WebView2's `DefaultBackgroundColor` as `[A, R, G, B]`, read through
    /// `ICoreWebView2Controller2` (vtable slot 26). Runs on the main thread.
    fn default_background(webview: &PlatformWebview) -> Result<[u8; 4], String> {
        use windows::core::{GUID, HRESULT, Interface};

        type GetColor = unsafe extern "system" fn(*mut c_void, *mut [u8; 4]) -> HRESULT;
        type Release = unsafe extern "system" fn(*mut c_void) -> u32;

        let controller = webview.controller();
        let iid = GUID::from_u128(0xc979_903e_d4ca_4228_92eb_47ee_3fa9_6eab);
        let mut pointer: *mut c_void = std::ptr::null_mut();
        // SAFETY: `iid` and `pointer` outlive the call; on success `pointer` holds one reference.
        let queried = unsafe { controller.query(&iid, &mut pointer) };
        if queried.is_err() || pointer.is_null() {
            return Err(format!("ICoreWebView2Controller2 isn't available: {queried:?}"));
        }
        let mut color = [0u8; 4];
        // SAFETY: `pointer` is a live ICoreWebView2Controller2; its vtable's slot 26 is
        // get_DefaultBackgroundColor(this, *mut COREWEBVIEW2_COLOR { A, R, G, B }) and slot 2 is
        // Release, called once for the reference `query` added.
        let got = unsafe {
            let table = *pointer.cast::<*const usize>();
            let get = std::mem::transmute::<usize, GetColor>(*table.add(26));
            let result = get(pointer, &mut color);
            let release = std::mem::transmute::<usize, Release>(*table.add(2));
            release(pointer);
            result
        };
        got.ok()
            .map_err(|error| format!("get_DefaultBackgroundColor failed: {error}"))?;
        Ok(color)
    }

    /// The settings window's WebView2 background as `[A, R, G, B]`.
    fn background_of(handle: &AppHandle<Wry>, what: &str) -> Result<[u8; 4], String> {
        let (tx, rx) = mpsc::channel::<Result<[u8; 4], String>>();
        on_main(handle, what, move |main| {
            let window = main
                .get_webview_window(SETTINGS)
                .ok_or("the settings window doesn't exist")?;
            window
                .with_webview(move |webview| {
                    let _ = tx.send(default_background(&webview));
                })
                .map_err(|error| format!("with_webview failed: {error}"))
        })?;
        rx.recv_timeout(STEP_DEADLINE)
            .map_err(|_| format!("{what}: the WebView2 background wasn't read"))?
            .map_err(|error| format!("{what}: {error}"))
    }

    /// Poll the WebView2 background until it is `expected` (color changes are dispatched).
    fn wait_for_background(handle: &AppHandle<Wry>, expected: [u8; 4], what: &str) -> Result<(), String> {
        let end = Instant::now() + STEP_DEADLINE;
        loop {
            let actual = background_of(handle, what)?;
            if actual == expected {
                return Ok(());
            }
            if Instant::now() >= end {
                return Err(format!(
                    "{what}: WebView2's background is ARGB {actual:02x?}, expected {expected:02x?}"
                ));
            }
            thread::sleep(POLL);
        }
    }

    /// The WebView2 background must still be `expected`. Read after the main-thread job that could
    /// have changed it has returned.
    fn expect_background(handle: &AppHandle<Wry>, expected: [u8; 4], what: &str) -> Result<(), String> {
        let actual = background_of(handle, what)?;
        if actual == expected {
            Ok(())
        } else {
            Err(format!(
                "{what}: WebView2's background is ARGB {actual:02x?}, expected {expected:02x?}"
            ))
        }
    }

    /// The settings window's `DWMWA_SYSTEMBACKDROP_TYPE`, read on the main thread.
    fn backdrop_type(handle: &AppHandle<Wry>, what: &str) -> Result<u32, String> {
        on_main(handle, what, |main| {
            let window = main
                .get_webview_window(SETTINGS)
                .ok_or("the settings window doesn't exist")?;
            let hwnd = window
                .hwnd()
                .map_err(|error| format!("no window handle: {error}"))?;
            let mut value: u32 = u32::MAX;
            let size = u32::try_from(std::mem::size_of::<u32>()).map_err(|error| error.to_string())?;
            // SAFETY: `hwnd` is the live settings window, read on its own thread; `value` is a
            // live, aligned u32 of `size` bytes that outlives the call.
            let result = unsafe {
                DwmGetWindowAttribute(
                    hwnd.0,
                    SYSTEMBACKDROP_TYPE,
                    (&raw mut value).cast::<c_void>(),
                    size,
                )
            };
            if result < 0 {
                return Err(format!(
                    "DwmGetWindowAttribute(DWMWA_SYSTEMBACKDROP_TYPE) failed: HRESULT {result:#010x}"
                ));
            }
            Ok(value)
        })
    }

    fn expect_backdrop_type(handle: &AppHandle<Wry>, expected: u32, what: &str) -> Result<(), String> {
        let actual = backdrop_type(handle, what)?;
        if actual == expected {
            Ok(())
        } else {
            Err(format!(
                "{what}: the system backdrop type is {actual}, expected {expected}"
            ))
        }
    }

    /// Build the settings window in `theme`, hidden and unfocused, and apply its backdrop through
    /// `native`, as `open` does. Returns the backdrop and the window's handle.
    fn build(
        handle: &AppHandle<Wry>,
        folder: &Path,
        theme: Theme,
        native: Arc<dyn Native>,
        what: &str,
    ) -> Result<(Backdrop, isize), String> {
        let path = folder.to_path_buf();
        on_main(handle, what, move |main| {
            let built = window(main, path, theme)
                .visible(false)
                .focused(false)
                .build()
                .map_err(|error| format!("building the window failed: {error}"))?;
            let hwnd = built
                .hwnd()
                .map_err(|error| format!("no window handle: {error}"))?
                .0 as isize;
            Ok((apply_backdrop(&built, Some(native.as_ref())), hwnd))
        })
    }

    /// Tell the open window that the app theme is now `theme`, with its backdrop.
    fn change_theme(
        handle: &AppHandle<Wry>,
        backdrop: Backdrop,
        theme: Theme,
        what: &str,
    ) -> Result<(), String> {
        on_main(handle, what, move |main| {
            let window = main
                .get_webview_window(SETTINGS)
                .ok_or("the settings window doesn't exist")?;
            theme_changed(&window, backdrop, theme);
            Ok(())
        })
    }

    /// Close the settings window and wait until it is gone.
    fn close(handle: &AppHandle<Wry>, what: &str) -> Result<(), String> {
        handle
            .get_webview_window(SETTINGS)
            .ok_or_else(|| format!("{what}: the settings window doesn't exist"))?
            .close()
            .map_err(|error| format!("{what}: closing the window failed: {error}"))?;
        wait_until("the window is gone", || !is_open(handle)).map_err(|error| format!("{what}: {error}"))
    }

    /// The controller's steps; the first failure ends them.
    fn steps(handle: &AppHandle<Wry>, folder: &Path) -> Result<(), String> {
        let windows_build = yaw_windows::capability::build()
            .map_err(|error| format!("the Windows build can't be read: {error:?}"))?;
        let eligible = windows_build >= FIRST_MICA_BUILD;

        // 1. The native layer refuses Mica: the window stays solid and follows the theme both ways,
        //    without asking again.
        let failing = Arc::new(FailingNative::default());
        let (backdrop, hwnd) = build(handle, folder, Theme::Dark, failing.clone(), "step 1")?;
        if backdrop != Backdrop::Solid {
            return Err(format!(
                "step 1: a refused Mica gives {backdrop:?}, expected Solid"
            ));
        }
        if failing.calls() != vec![hwnd] {
            return Err(format!(
                "step 1: Mica was asked for {:?}, expected once for the window {hwnd}",
                failing.calls()
            ));
        }
        wait_for_background(handle, DARK, "step 1, refused in Dark")?;
        if eligible {
            expect_backdrop_type(handle, BACKDROP_AUTO, "step 1, refused")?;
        }
        change_theme(handle, backdrop, Theme::Light, "step 1, to Light")?;
        wait_for_background(handle, LIGHT, "step 1, followed Light")?;
        change_theme(handle, backdrop, Theme::Dark, "step 1, to Dark")?;
        wait_for_background(handle, DARK, "step 1, followed Dark")?;
        if failing.calls().len() != 1 {
            return Err(format!(
                "step 1: Mica was asked for again on a theme change: {:?}",
                failing.calls()
            ));
        }
        close(handle, "step 1")?;

        // 2. The real native layer: Mica from build 22621, and no opaque color over it.
        let native: Arc<dyn Native> = Arc::new(WindowsNative);
        let (backdrop, _) = build(handle, folder, Theme::Dark, native, "step 2")?;
        if eligible {
            if backdrop != Backdrop::Mica {
                return Err(format!(
                    "step 2: build {windows_build} gives {backdrop:?}, expected Mica"
                ));
            }
            wait_for_background(handle, TRANSPARENT, "step 2, Mica")?;
            expect_backdrop_type(handle, BACKDROP_MICA, "step 2, Mica")?;
            for (theme, what) in [(Theme::Light, "step 2, Light"), (Theme::Dark, "step 2, Dark")] {
                change_theme(handle, backdrop, theme, what)?;
                expect_background(handle, TRANSPARENT, what)?;
                expect_backdrop_type(handle, BACKDROP_MICA, what)?;
            }
        } else {
            if backdrop != Backdrop::Solid {
                return Err(format!(
                    "step 2: build {windows_build} gives {backdrop:?}, expected Solid"
                ));
            }
            wait_for_background(handle, DARK, "step 2, solid below 22621")?;
        }
        close(handle, "step 2")?;
        Ok(())
    }

    let dir = TempDir::new();
    let folder: PathBuf = dir.join("WebView2");
    let mut context = tauri::generate_context!();
    // No dev server in tests: the page URL becomes http://tauri.localhost/.
    context.config_mut().build.dev_url = None;
    let (outcome_tx, outcome_rx) = mpsc::channel::<Result<(), String>>();

    let app = tauri::Builder::default()
        .any_thread()
        .setup({
            let folder = folder.clone();
            move |app| {
                let handle = app.handle().clone();
                thread::spawn(move || {
                    let outcome = steps(&handle, &folder);
                    let code = if outcome.is_ok() { 0 } else { 1 };
                    let _ = outcome_tx.send(outcome);
                    handle.exit(code);
                });
                Ok(())
            }
        })
        .build(context)
        .expect("the app builds");
    let code = app.run_return(|_, event| keep_running(&event));

    let outcome = outcome_rx
        .recv_timeout(STEP_DEADLINE)
        .expect("the controller reports its outcome");
    assert_eq!(outcome, Ok(()), "every step passes");
    assert_eq!(code, 0, "the app exits with the controller's code");
    // WebView2 may still be releasing its folder for a moment after the app exits.
    let removed = wait_until("WebView2 released its folder", || {
        std::fs::remove_dir_all(&folder).is_ok() || !folder.exists()
    });
    assert_eq!(removed, Ok(()), "the WebView2 folder is removed");
}
