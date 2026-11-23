#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(windows)]

//! The settings window's title-bar and taskbar icons follow the logo (DESIGN.md §9.4), on a real
//! hidden window built through the same helpers `bridge::open` uses: opened under Light, its small
//! and big icons show the sun at the sizes picked for the system's icon metrics; a logo change to
//! Dark switches both to the moon; closing the window releases its icons and keeps the theme; a
//! reopened window shows the moon at once.
//!
//! This checks the icons the window holds, not what Explorer shows: the real title bar, taskbar
//! button and Alt+Tab stay a manual check. The window is hidden and never focused, and its page never
//! loads (the test build has no dev server, so its dev URL is removed and the navigation handler
//! refuses the app URL). No engine, tray or notification is involved. Every wait polls with a
//! deadline and only fails the test; the controller always tells the app to exit, so a failure never
//! hangs. Icons are read through local Windows declarations, so this file needs no new binding
//! feature.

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

/// Every size of the embedded logos.
const RUNTIME_SIZES: [u32; 8] = [16, 20, 24, 32, 40, 48, 64, 128];

// Opaque logo colours, as RGB: only the colour channels are compared, since a 32-bit icon's alpha
// as read back is Windows' business.
const WHITE: [u8; 3] = [255, 255, 255];
const YELLOW: [u8; 3] = [255, 200, 61];
const GLYPH: [u8; 3] = [228, 231, 238];
const BLUE: [u8; 3] = [30, 58, 138];

const WM_GETICON: u32 = 0x007f;
const ICON_SMALL: usize = 0;
const ICON_BIG: usize = 1;
const DIB_RGB_COLORS: u32 = 0;

#[repr(C)]
struct IconInfo {
    _is_icon: i32,
    _x_hotspot: u32,
    _y_hotspot: u32,
    mask: *mut c_void,
    colour: *mut c_void,
}

#[repr(C)]
struct Bitmap {
    _kind: i32,
    width: i32,
    height: i32,
    _width_bytes: i32,
    _planes: u16,
    _bits_per_pixel: u16,
    _bits: *mut c_void,
}

#[repr(C)]
struct BitmapInfo {
    _size: u32,
    _width: i32,
    _height: i32,
    _planes: u16,
    _bit_count: u16,
    _compression: u32,
    _size_image: u32,
    _x_pels_per_meter: i32,
    _y_pels_per_meter: i32,
    _colours_used: u32,
    _colours_important: u32,
    _colours: [u32; 1],
}

#[link(name = "user32", kind = "raw-dylib")]
unsafe extern "system" {
    fn SendMessageW(window: *mut c_void, message: u32, wparam: usize, lparam: isize) -> isize;
    fn GetIconInfo(icon: *mut c_void, info: *mut IconInfo) -> i32;
    fn GetDC(window: *mut c_void) -> *mut c_void;
    fn ReleaseDC(window: *mut c_void, dc: *mut c_void) -> i32;
}

#[link(name = "gdi32", kind = "raw-dylib")]
unsafe extern "system" {
    fn GetObjectW(object: *mut c_void, size: i32, out: *mut c_void) -> i32;
    fn GetDIBits(
        dc: *mut c_void,
        bitmap: *mut c_void,
        start: u32,
        lines: u32,
        bits: *mut c_void,
        info: *mut BitmapInfo,
        usage: u32,
    ) -> i32;
    fn DeleteObject(object: *mut c_void) -> i32;
}

/// A bitmap `GetIconInfo` created for the caller, deleted when dropped.
struct OwnedBitmap(*mut c_void);

impl Drop for OwnedBitmap {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: GetIconInfo created this bitmap for the caller, who deletes it once.
            unsafe { DeleteObject(self.0) };
        }
    }
}

/// An icon's size and top-down RGB pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Picture {
    size: u32,
    rgb: Vec<[u8; 3]>,
}

impl Picture {
    fn at(&self, x: u32, y: u32) -> [u8; 3] {
        self.rgb[(y * self.size + x) as usize]
    }
}

/// The picture of the icon `handle`; an error when `GetIconInfo` refuses it (a released icon).
fn picture(handle: isize) -> Result<Picture, String> {
    let mut info = IconInfo {
        _is_icon: 0,
        _x_hotspot: 0,
        _y_hotspot: 0,
        mask: std::ptr::null_mut(),
        colour: std::ptr::null_mut(),
    };
    // SAFETY: `info` is a live ICONINFO that outlives the call; an invalid handle only fails.
    if unsafe { GetIconInfo(handle as *mut c_void, &mut info) } == 0 {
        return Err(format!("GetIconInfo refuses the icon {handle:#x}"));
    }
    let _mask = OwnedBitmap(info.mask);
    let colour = OwnedBitmap(info.colour);
    if colour.0.is_null() {
        return Err("the icon has no colour bitmap".into());
    }
    let mut bitmap = Bitmap {
        _kind: 0,
        width: 0,
        height: 0,
        _width_bytes: 0,
        _planes: 0,
        _bits_per_pixel: 0,
        _bits: std::ptr::null_mut(),
    };
    let size = i32::try_from(std::mem::size_of::<Bitmap>()).map_err(|error| error.to_string())?;
    // SAFETY: `bitmap` is a live BITMAP of `size` bytes that outlives the call.
    if unsafe { GetObjectW(colour.0, size, (&raw mut bitmap).cast::<c_void>()) } != size {
        return Err("the colour bitmap's size can't be read".into());
    }
    if bitmap.width != bitmap.height || bitmap.width <= 0 {
        return Err(format!("the icon is {} × {}", bitmap.width, bitmap.height));
    }
    let side = u32::try_from(bitmap.width).map_err(|error| error.to_string())?;
    let mut header = BitmapInfo {
        _size: 40,
        _width: bitmap.width,
        _height: -bitmap.height, // top-down rows
        _planes: 1,
        _bit_count: 32,
        _compression: 0,
        _size_image: 0,
        _x_pels_per_meter: 0,
        _y_pels_per_meter: 0,
        _colours_used: 0,
        _colours_important: 0,
        _colours: [0],
    };
    let mut bgra = vec![0u8; (side * side * 4) as usize];
    // SAFETY: GetDC(null) gives the screen DC, released below; `bgra` holds `side` rows of `side`
    // 32-bit pixels, as `header` describes, and both outlive the call.
    let rows = unsafe {
        let screen = GetDC(std::ptr::null_mut());
        let rows = GetDIBits(
            screen,
            colour.0,
            0,
            side,
            bgra.as_mut_ptr().cast::<c_void>(),
            &mut header,
            DIB_RGB_COLORS,
        );
        ReleaseDC(std::ptr::null_mut(), screen);
        rows
    };
    if u32::try_from(rows).ok() != Some(side) {
        return Err(format!("GetDIBits read {rows} of {side} rows"));
    }
    let rgb = bgra
        .as_chunks::<4>()
        .0
        .iter()
        .map(|[b, g, r, _]| [*r, *g, *b])
        .collect();
    Ok(Picture { size: side, rgb })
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
fn settings_window_icons_follow_the_logo_and_survive_close_and_reopen() {
    use tauri::{AppHandle, Manager, Wry};
    use yaw_core::appearance::Theme;
    use yaw_shell::bridge::{SETTINGS, is_open, keep_running, window};
    use yaw_shell::logo::{Logos, attach, current, pick, prepare, show};
    use yaw_windows::window_icon::sizes;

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

    /// The logo theme the app holds, read on the main thread.
    fn current_theme(handle: &AppHandle<Wry>, what: &str) -> Result<Option<Theme>, String> {
        on_main(handle, what, |main| Ok(current(main)))
    }

    fn expect_theme(handle: &AppHandle<Wry>, expected: Theme, what: &str) -> Result<(), String> {
        match current_theme(handle, what)? {
            Some(theme) if theme == expected => Ok(()),
            other => Err(format!(
                "{what}: the logo theme is {other:?}, expected {expected:?}"
            )),
        }
    }

    /// Build the settings window through the production builder and attach steps, hidden and
    /// unfocused.
    fn open_hidden(handle: &AppHandle<Wry>, folder: &Path, what: &str) -> Result<(), String> {
        let path = folder.to_path_buf();
        on_main(handle, what, move |main| {
            let built = prepare(main, window(main, path, Theme::Light))
                .map_err(|error| format!("the builder step failed: {error}"))?
                .visible(false)
                .focused(false)
                .build()
                .map_err(|error| format!("building the window failed: {error}"))?;
            attach(&built);
            Ok(())
        })
    }

    /// The settings window's small and big icon handles and pictures, read on the main thread.
    fn icons(handle: &AppHandle<Wry>, what: &str) -> Result<[(isize, Picture); 2], String> {
        on_main(handle, what, |main| {
            let window = main
                .get_webview_window(SETTINGS)
                .ok_or("the settings window doesn't exist")?;
            let hwnd = window
                .hwnd()
                .map_err(|error| format!("no window handle: {error}"))?
                .0;
            let read = |kind: usize, name: &str| -> Result<(isize, Picture), String> {
                // SAFETY: `hwnd` is the live settings window, on its own thread; WM_GETICON only
                // reads.
                let icon = unsafe { SendMessageW(hwnd, WM_GETICON, kind, 0) };
                if icon == 0 {
                    return Err(format!("the window has no {name} icon"));
                }
                Ok((
                    icon,
                    picture(icon).map_err(|error| format!("{name} icon: {error}"))?,
                ))
            };
            Ok([read(ICON_SMALL, "small")?, read(ICON_BIG, "big")?])
        })
    }

    /// Whether every icon handle in `handles` is released, read on the main thread.
    fn released(handle: &AppHandle<Wry>, handles: Vec<isize>, what: &str) -> Result<bool, String> {
        on_main(handle, what, move |_| {
            Ok(handles.iter().all(|&icon| picture(icon).is_err()))
        })
    }

    /// The window's icons are the logo of `theme` at the picked small and big sizes; returns their
    /// handles.
    fn expect_logo(handle: &AppHandle<Wry>, theme: Theme, what: &str) -> Result<Vec<isize>, String> {
        let (small, big) = sizes();
        let wanted = [
            ("small", pick(&RUNTIME_SIZES, small)),
            ("big", pick(&RUNTIME_SIZES, big)),
        ];
        let read = icons(handle, what)?;
        for ((name, size), (_, picture)) in wanted.iter().zip(&read) {
            let size = size.ok_or_else(|| format!("{what}: no {name} size is picked"))?;
            if picture.size != size {
                return Err(format!(
                    "{what}: the {name} icon is {} px, expected {size} px",
                    picture.size
                ));
            }
            let n = size;
            let checks = match theme {
                Theme::Light => [
                    ("centre", (n / 2, n / 2), WHITE),
                    ("circle", (n / 4, n * 35 / 100), YELLOW),
                ],
                Theme::Dark => [
                    ("crescent", (n * 36 / 100, n * 58 / 100), GLYPH),
                    ("circle", (n / 4, n / 4), BLUE),
                ],
            };
            for (part, (x, y), colour) in checks {
                let actual = picture.at(x, y);
                if actual != colour {
                    return Err(format!(
                        "{what}: the {name} icon's {theme:?} {part} at ({x}, {y}) is {actual:?}, expected {colour:?}"
                    ));
                }
            }
        }
        Ok(read.iter().map(|(icon, _)| *icon).collect())
    }

    /// Close the settings window and wait until it is gone, then let the main thread finish the
    /// destruction.
    fn close(handle: &AppHandle<Wry>, what: &str) -> Result<(), String> {
        handle
            .get_webview_window(SETTINGS)
            .ok_or_else(|| format!("{what}: the settings window doesn't exist"))?
            .close()
            .map_err(|error| format!("{what}: closing the window failed: {error}"))?;
        wait_until("the window is gone", || !is_open(handle)).map_err(|error| format!("{what}: {error}"))?;
        on_main(handle, what, |_| Ok(()))
    }

    /// The controller's steps; the first failure ends them.
    fn steps(handle: &AppHandle<Wry>, folder: &Path) -> Result<(), String> {
        // 1. The logo state, under Light.
        on_main(handle, "step 1", |main| {
            main.manage(Logos::new(Theme::Light));
            Ok(())
        })?;
        expect_theme(handle, Theme::Light, "step 1")?;

        // 2. Opened under Light: the sun, small and big.
        open_hidden(handle, folder, "step 2")?;
        let sun = expect_logo(handle, Theme::Light, "step 2, sun")?;

        // 3. A logo change to Dark switches both icons to the moon and releases the sun's.
        on_main(handle, "step 3", |main| {
            show(main, Theme::Dark);
            Ok(())
        })?;
        expect_theme(handle, Theme::Dark, "step 3")?;
        let moon = expect_logo(handle, Theme::Dark, "step 3, moon")?;
        if !released(handle, sun, "step 3")? {
            return Err("step 3: the sun icons are still alive after the switch".into());
        }

        // 4. Closing releases the window's icons and keeps the theme.
        close(handle, "step 4")?;
        wait_until("the moon icons are released", || {
            released(handle, moon.clone(), "step 4").unwrap_or(false)
        })
        .map_err(|error| format!("step 4: {error}"))?;
        expect_theme(handle, Theme::Dark, "step 4")?;

        // 5. Reopened: the moon at once.
        open_hidden(handle, folder, "step 5")?;
        expect_logo(handle, Theme::Dark, "step 5, moon")?;

        // 6. Closed again: the theme stays.
        close(handle, "step 6")?;
        expect_theme(handle, Theme::Dark, "step 6")?;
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
