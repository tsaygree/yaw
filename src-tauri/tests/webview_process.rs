#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(windows)]

//! The settings window's WebView2 processes on Tauri's real runtime (DESIGN.md §4.6): they start
//! with the window, in the WebView2 folder YAW gives it, and end when it closes; YAW keeps running
//! after its last window closes, and the window opens again. One test: a process has one event loop.
//!
//! The window is hidden and never focused. Every wait polls with a deadline and only fails the test;
//! the controller always tells the app to exit, so a failure never hangs. The processes are the
//! test program's own descendants, so other programs' WebView2 processes don't count.

mod support;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use support::TempDir;

/// How long one step may take.
const STEP_DEADLINE: Duration = Duration::from_secs(30);
/// How often a wait looks again.
const POLL: Duration = Duration::from_millis(100);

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

fn has_profile(folder: &Path) -> bool {
    folder.join("EBWebView").exists()
}

#[test]
fn settings_window_webview_processes_end_when_it_closes() {
    use tauri::{AppHandle, Manager, RunEvent, Wry};
    use yaw_core::appearance::Theme;
    use yaw_shell::bridge::{SETTINGS, is_open, keep_running, window};

    /// The number of `msedgewebview2.exe` processes below `root`, or None when Windows can't list
    /// the processes.
    fn webview_processes(root: u32) -> Option<usize> {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
        };

        // SAFETY: a plain call; the returned handle is closed below.
        let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }.ok()?;
        let mut processes: Vec<(u32, u32, String)> = Vec::new();
        let mut entry = PROCESSENTRY32W {
            dwSize: u32::try_from(std::mem::size_of::<PROCESSENTRY32W>()).ok()?,
            ..Default::default()
        };
        // SAFETY: the snapshot handle is open and `entry` is a live, sized PROCESSENTRY32W.
        let mut next = unsafe { Process32FirstW(snapshot, &mut entry) };
        while next.is_ok() {
            let length = entry
                .szExeFile
                .iter()
                .position(|&unit| unit == 0)
                .unwrap_or(entry.szExeFile.len());
            processes.push((
                entry.th32ProcessID,
                entry.th32ParentProcessID,
                String::from_utf16_lossy(&entry.szExeFile[..length]),
            ));
            // SAFETY: as above.
            next = unsafe { Process32NextW(snapshot, &mut entry) };
        }
        // SAFETY: the handle came from CreateToolhelp32Snapshot and is closed once.
        let _ = unsafe { CloseHandle(snapshot) };

        let mut below = vec![root];
        let mut count = 0;
        let mut grown = true;
        while grown {
            grown = false;
            for (process, parent, name) in &processes {
                if below.contains(parent) && !below.contains(process) {
                    below.push(*process);
                    if name.eq_ignore_ascii_case("msedgewebview2.exe") {
                        count += 1;
                    }
                    grown = true;
                }
            }
        }
        Some(count)
    }

    /// The controller's four steps; the first failure ends them.
    fn steps(handle: &AppHandle<Wry>, folder: &Path) -> Result<(), String> {
        let root = std::process::id();
        let running = || matches!(webview_processes(root), Some(count) if count >= 1);
        let ended = || webview_processes(root) == Some(0);
        let close = || -> Result<(), String> {
            handle
                .get_webview_window(SETTINGS)
                .ok_or("the settings window exists")?
                .close()
                .map_err(|error| format!("closing the window failed: {error}"))
        };

        // 1. The window's WebView2 processes run and use the given folder.
        wait_until("WebView2 runs in the given folder", || {
            running() && has_profile(folder)
        })
        .map_err(|error| format!("step 1: {error}"))?;
        if !is_open(handle) {
            return Err("step 1: is_open is false while the window is open".to_string());
        }

        // 2. Closing the window ends them.
        close().map_err(|error| format!("step 2: {error}"))?;
        wait_until("no WebView2 process remains and the window is gone", || {
            ended() && !is_open(handle)
        })
        .map_err(|error| format!("step 2: {error}"))?;

        // 3. The app kept running after its last window closed: the window opens again.
        let (built_tx, built_rx) = mpsc::channel::<Result<(), String>>();
        let (main, again) = (handle.clone(), folder.to_path_buf());
        handle
            .run_on_main_thread(move || {
                let built = window(&main, again, Theme::Dark)
                    .visible(false)
                    .focused(false)
                    .build()
                    .map(|_| ())
                    .map_err(|error| error.to_string());
                let _ = built_tx.send(built);
            })
            .map_err(|error| format!("step 3: the main thread is gone: {error}"))?;
        match built_rx.recv_timeout(STEP_DEADLINE) {
            Ok(Ok(())) => {}
            Ok(Err(error)) => return Err(format!("step 3: reopening failed: {error}")),
            Err(_) => return Err("step 3: the main thread didn't reopen the window".to_string()),
        }
        wait_until("WebView2 runs again", running).map_err(|error| format!("step 3: {error}"))?;

        // 4. Closing it again ends them again.
        close().map_err(|error| format!("step 4: {error}"))?;
        wait_until("no WebView2 process remains", ended).map_err(|error| format!("step 4: {error}"))?;
        Ok(())
    }

    let dir = TempDir::new();
    let folder: PathBuf = dir.join("WebView2");
    let (outcome_tx, outcome_rx) = mpsc::channel::<Result<(), String>>();
    let exit_requests = Arc::new(AtomicU32::new(0));

    let app = tauri::Builder::default()
        .any_thread()
        .setup({
            let folder = folder.clone();
            move |app| {
                window(app.handle(), folder.clone(), Theme::Dark)
                    .visible(false)
                    .focused(false)
                    .build()?;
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
        .build(tauri::generate_context!())
        .expect("the app builds");
    let code = app.run_return({
        let exit_requests = exit_requests.clone();
        move |_, event| {
            if matches!(event, RunEvent::ExitRequested { code: None, .. }) {
                exit_requests.fetch_add(1, Ordering::SeqCst);
            }
            keep_running(&event);
        }
    });

    let outcome = outcome_rx
        .recv_timeout(STEP_DEADLINE)
        .expect("the controller reports its outcome");
    assert_eq!(outcome, Ok(()), "every step passes");
    assert_eq!(code, 0, "the app exits with the controller's code");
    assert!(
        exit_requests.load(Ordering::SeqCst) >= 1,
        "closing the last window asked to exit, and keep_running prevented it"
    );
    std::fs::remove_dir_all(&folder).expect("WebView2 released its folder");
}
