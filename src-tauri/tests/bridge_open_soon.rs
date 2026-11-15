#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(windows)]

//! Opening the settings window from the single-instance hand-over (DESIGN.md §4.6), on Tauri's mock
//! runtime with YAW's real configuration: `open_soon` focuses an open window at once and otherwise
//! has the main thread open it later; either way there is one settings window.
//!
//! The shell's names and Tauri's test API are imported inside each test (and inside the macro).
//! The wait for the later open only fails the test at its deadline. Paths are synthetic.

use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use tauri::Manager;

/// How long a test waits for something that must happen.
const DEADLINE: Duration = Duration::from_secs(10);

/// The mock app with YAW's handler, real configuration and the bridge's state.
macro_rules! mock_app {
    () => {{
        let app = tauri::test::mock_builder()
            .invoke_handler(yaw_shell::bridge::handler())
            .build(tauri::generate_context!())
            .expect("the mock app builds");
        app.manage(yaw_shell::bridge::Bridge::new(Path::new("C:/Synthetic/Yaw")));
        app
    }};
}

#[test]
fn open_soon_opens_the_settings_window() {
    use yaw_shell::bridge::{is_open, open_soon};

    let app = mock_app!();
    assert!(!is_open(app.handle()));

    open_soon(app.handle());
    let end = Instant::now() + DEADLINE;
    while !is_open(app.handle()) {
        assert!(
            Instant::now() < end,
            "timed out waiting for the settings window to open"
        );
        thread::sleep(Duration::from_millis(10));
    }

    let labels: Vec<String> = app.webview_windows().into_keys().collect();
    assert_eq!(labels, vec!["settings".to_string()], "one settings window");
}

#[test]
fn open_soon_focuses_an_open_window_without_a_second_one() {
    use yaw_shell::bridge::{is_open, open, open_soon};

    let app = mock_app!();
    open(app.handle()).expect("the settings window opens");

    open_soon(app.handle());
    assert!(is_open(app.handle()), "the window is still open");
    let labels: Vec<String> = app.webview_windows().into_keys().collect();
    assert_eq!(labels, vec!["settings".to_string()], "one settings window");
}
