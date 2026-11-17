#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(windows)]

//! The settings window's look before its page paints (DESIGN.md §4.6, §9.1): the window and its
//! WebView2 get the window color of the theme they are created in, the page's `--bg-solid`, and
//! follow a theme change; the window can't be made smaller than 500 x 400 logical pixels.
//!
//! The window is hidden and never focused. The page is never loaded (the test build has no dev
//! server, so its dev URL is removed and the navigation handler refuses the app URL): the colors
//! read are WebView2's default background, which is what shows before the page paints. Every wait
//! polls or waits with a deadline and only fails the test; the controller always tells the app to
//! exit, so a failure never hangs.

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

/// The window message that asks a window for its size limits.
const WM_GETMINMAXINFO: u32 = 0x0024;

/// `POINT`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Point {
    x: i32,
    y: i32,
}

/// `MINMAXINFO`: five points, the minimum tracking size is the fourth.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct MinMaxInfo {
    reserved: Point,
    max_size: Point,
    max_position: Point,
    min_track_size: Point,
    max_track_size: Point,
}

#[link(name = "user32", kind = "raw-dylib")]
unsafe extern "system" {
    /// Send a message to a window and wait until its window procedure has handled it.
    fn SendMessageW(window: *mut c_void, message: u32, wparam: usize, lparam: isize) -> isize;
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

/// The two `#rrggbb` colors of a `light-dark(...)` line, opaque.
fn hex_colors(line: &str) -> Vec<tauri::window::Color> {
    line.split('#')
        .skip(1)
        .map(|part| {
            let byte = |at: usize| u8::from_str_radix(&part[at..at + 2], 16).unwrap();
            tauri::window::Color(byte(0), byte(2), byte(4), 0xff)
        })
        .collect()
}

#[test]
fn background_is_the_page_window_color() {
    use tauri::window::Color;
    use yaw_core::appearance::Theme;
    use yaw_shell::bridge::{MIN_HEIGHT, MIN_WIDTH, background};

    let tokens = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../ui/src/style/tokens.css"))
        .expect("the UI's tokens.css is readable");
    let line = tokens
        .lines()
        .map(str::trim)
        .find(|line| line.starts_with("--bg-solid:"))
        .expect("tokens.css defines --bg-solid");
    assert_eq!(line, "--bg-solid: light-dark(#f3f3f3, #202020);");
    let colors: Vec<Color> = hex_colors(line);
    assert_eq!(colors.len(), 2, "--bg-solid has a light and a dark color");

    assert_eq!(
        background(Theme::Light),
        colors[0],
        "Light: the page's light --bg-solid"
    );
    assert_eq!(
        background(Theme::Dark),
        colors[1],
        "Dark: the page's dark --bg-solid"
    );

    assert!(
        (MIN_WIDTH - 500.0).abs() < f64::EPSILON,
        "MIN_WIDTH is 500, got {MIN_WIDTH}"
    );
    assert!(
        (MIN_HEIGHT - 400.0).abs() < f64::EPSILON,
        "MIN_HEIGHT is 400, got {MIN_HEIGHT}"
    );
}

#[test]
fn settings_window_background_and_minimum_size() {
    use tauri::webview::PlatformWebview;
    use tauri::{AppHandle, Manager, Wry};
    use yaw_core::appearance::Theme;
    use yaw_shell::bridge::{SETTINGS, follow_theme, is_open, keep_running, window};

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

    /// What the settings window answers to WM_GETMINMAXINFO, with its scale factor and its frame
    /// (outer minus inner size) in physical pixels.
    struct Track {
        min: Point,
        scale: f64,
        frame: (i64, i64),
    }

    fn min_track(handle: &AppHandle<Wry>) -> Result<Track, String> {
        on_main(handle, "the minimum size", |main| {
            let window = main
                .get_webview_window(SETTINGS)
                .ok_or("the settings window doesn't exist")?;
            let hwnd = window
                .hwnd()
                .map_err(|error| format!("no window handle: {error}"))?;
            let mut info = MinMaxInfo::default();
            let pointer: *mut MinMaxInfo = &mut info;
            // SAFETY: `hwnd` is the live settings window and `info` outlives the call, which
            // returns after the window procedure has filled it.
            unsafe { SendMessageW(hwnd.0, WM_GETMINMAXINFO, 0, pointer as isize) };
            let scale = window.scale_factor().map_err(|error| error.to_string())?;
            let outer = window.outer_size().map_err(|error| error.to_string())?;
            let inner = window.inner_size().map_err(|error| error.to_string())?;
            Ok(Track {
                min: info.min_track_size,
                scale,
                frame: (
                    i64::from(outer.width) - i64::from(inner.width),
                    i64::from(outer.height) - i64::from(inner.height),
                ),
            })
        })
    }

    /// Build the settings window in `theme`, hidden and unfocused.
    fn build(handle: &AppHandle<Wry>, folder: &Path, theme: Theme, what: &str) -> Result<(), String> {
        let path = folder.to_path_buf();
        on_main(handle, what, move |main| {
            window(main, path, theme)
                .visible(false)
                .focused(false)
                .build()
                .map(|_| ())
                .map_err(|error| format!("building the window failed: {error}"))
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

    /// Change the open window's theme on the main thread.
    fn follow(handle: &AppHandle<Wry>, theme: Theme, what: &str) -> Result<(), String> {
        on_main(handle, what, move |main| {
            let window = main
                .get_webview_window(SETTINGS)
                .ok_or("the settings window doesn't exist")?;
            follow_theme(&window, theme);
            Ok(())
        })
    }

    fn expect_color(actual: [u8; 4], expected: [u8; 4], what: &str) -> Result<(), String> {
        if actual == expected {
            Ok(())
        } else {
            Err(format!(
                "{what}: WebView2's background is ARGB {actual:02x?}, expected {expected:02x?}"
            ))
        }
    }

    /// The controller's steps; the first failure ends them.
    fn steps(handle: &AppHandle<Wry>, folder: &Path) -> Result<(), String> {
        const DARK: [u8; 4] = [0xff, 0x20, 0x20, 0x20];
        const LIGHT: [u8; 4] = [0xff, 0xf3, 0xf3, 0xf3];

        // 1. A window built in Dark has the dark window color.
        build(handle, folder, Theme::Dark, "step 1")?;
        expect_color(background_of(handle, "step 1")?, DARK, "step 1, built in Dark")?;

        // 2. Its minimum tracking size is 500 x 400 logical pixels plus the frame.
        let track = min_track(handle).map_err(|error| format!("step 2: {error}"))?;
        let width = (500.0 * track.scale).round() as i64 + track.frame.0;
        let height = (400.0 * track.scale).round() as i64 + track.frame.1;
        if (i64::from(track.min.x) - width).abs() > 1 || (i64::from(track.min.y) - height).abs() > 1 {
            return Err(format!(
                "step 2: the minimum tracking size is {} x {}, expected {width} x {height} \
                 (500 x 400 at scale {} plus the frame {} x {})",
                track.min.x, track.min.y, track.scale, track.frame.0, track.frame.1
            ));
        }

        // 3. The open window follows a theme change, both ways.
        follow(handle, Theme::Light, "step 3")?;
        expect_color(background_of(handle, "step 3")?, LIGHT, "step 3, followed Light")?;
        follow(handle, Theme::Dark, "step 3")?;
        expect_color(background_of(handle, "step 3")?, DARK, "step 3, followed Dark")?;

        // 4. Close it.
        close(handle, "step 4")?;

        // 5. A window built in Light has the light window color.
        build(handle, folder, Theme::Light, "step 5")?;
        expect_color(background_of(handle, "step 5")?, LIGHT, "step 5, built in Light")?;
        close(handle, "step 5")?;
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
