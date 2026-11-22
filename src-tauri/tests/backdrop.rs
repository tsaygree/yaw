#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(windows)]

//! The settings window's backdrop (DESIGN.md §9.6) on Tauri's mock runtime with YAW's real
//! configuration: the shell asks the native layer for Mica only from Windows build 22621, and only
//! for a window it has a handle of; the window keeps Mica only when the native call succeeds, and
//! stays solid otherwise. `open` asks through the managed native layer, and still opens without one.
//!
//! The native layer is a recording double: it reports a scripted build and answers `apply_mica`
//! with a scripted result, without any Windows call. The mock runtime accepts the background
//! setters but shows no colors, so the colors themselves are tested on a real hidden window
//! (`window_mica.rs`). The shell's names are imported inside each test (and inside the macro).
//! Paths are synthetic.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use tauri::Manager;
use yaw_core::interfaces::{Failure, FailureCause};

const YAW: &str = "C:/Synthetic/Yaw";

/// What the native double reports and answers, and the window handles `apply_mica` was called with.
struct Script {
    build: Option<u32>,
    result: Result<(), Failure>,
    calls: Mutex<Vec<isize>>,
}

impl Script {
    fn new(build: Option<u32>, result: Result<(), Failure>) -> Arc<Self> {
        Arc::new(Self {
            build,
            result,
            calls: Mutex::new(Vec::new()),
        })
    }

    fn calls(&self) -> Vec<isize> {
        self.calls.lock().unwrap().clone()
    }
}

/// A synthetic refusal from the native layer.
fn refused() -> Failure {
    Failure::short_lived(FailureCause::Other)
}

/// The recording native double over `$script`, as the managed `Arc<dyn Native>`.
macro_rules! native {
    ($script:expr) => {{
        struct Recording(Arc<Script>);

        impl yaw_shell::native::Native for Recording {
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
                self.0.build
            }

            fn scan(&self, _folder: &Path, _include_subfolders: bool) -> Result<Vec<PathBuf>, Failure> {
                Err(Failure::lasting(FailureCause::NotFound))
            }

            fn thumbnail(&self, _path: &Path, _size: u32) -> Result<Vec<u8>, Failure> {
                Err(Failure::lasting(FailureCause::NotFound))
            }

            fn apply_mica(&self, window: isize) -> Result<(), Failure> {
                self.0.calls.lock().unwrap().push(window);
                self.0.result
            }
        }

        let native: Arc<dyn yaw_shell::native::Native> = Arc::new(Recording($script.clone()));
        native
    }};
}

/// A fresh mock app with YAW's real configuration.
fn mock_app() -> tauri::App<tauri::test::MockRuntime> {
    tauri::test::mock_builder()
        .build(tauri::generate_context!())
        .expect("the mock app builds")
}

#[test]
fn mica_build_is_22621() {
    use yaw_shell::bridge::MICA_BUILD;

    assert_eq!(MICA_BUILD, 22_621);
}

#[test]
fn apply_backdrop_needs_an_eligible_build_and_a_successful_call() {
    use yaw_core::appearance::Theme;
    use yaw_shell::bridge::{Backdrop, apply_backdrop, window};

    // A fresh app with a just-built settings window, and that window's handle.
    let settings = || {
        let app = mock_app();
        let built = window(&app, Path::new(YAW).join("WebView2"), Theme::Light)
            .build()
            .expect("the settings window builds");
        let hwnd = built.hwnd().expect("the mock window has a handle").0 as isize;
        (app, built, hwnd)
    };

    // No native layer: solid.
    let (_app, built, _) = settings();
    assert_eq!(apply_backdrop(&built, None), Backdrop::Solid, "no native layer");

    // An unknown build or one below 22621: solid, and Mica is never asked for, even though the
    // double would accept it.
    for build in [None, Some(22_000), Some(22_620)] {
        let (_app, built, _) = settings();
        let script = Script::new(build, Ok(()));
        let native = native!(script);
        assert_eq!(
            apply_backdrop(&built, Some(native.as_ref())),
            Backdrop::Solid,
            "build {build:?}"
        );
        assert_eq!(
            script.calls(),
            Vec::<isize>::new(),
            "build {build:?}: no Mica call"
        );
    }

    // From 22621: one call with the window's own handle; Mica only when it succeeds.
    for build in [22_621, 26_100] {
        for (result, expected) in [(Err(refused()), Backdrop::Solid), (Ok(()), Backdrop::Mica)] {
            let (_app, built, hwnd) = settings();
            let script = Script::new(Some(build), result);
            let native = native!(script);
            assert_eq!(
                apply_backdrop(&built, Some(native.as_ref())),
                expected,
                "build {build}, native result {result:?}"
            );
            assert_eq!(
                script.calls(),
                vec![hwnd],
                "build {build}, native result {result:?}: one call with the window's handle"
            );
        }
    }
}

#[test]
fn open_applies_the_backdrop_through_the_managed_native_layer() {
    use yaw_shell::bridge::{Bridge, SETTINGS, is_open, open};

    // Build 26100: open asks once, with the settings window's handle.
    let app = mock_app();
    app.manage(Bridge::new(Path::new(YAW)));
    let script = Script::new(Some(26_100), Ok(()));
    app.manage(native!(script));
    open(app.handle()).expect("the settings window opens");
    let settings = app.get_webview_window(SETTINGS).expect("the settings window");
    let hwnd = settings.hwnd().expect("the mock window has a handle").0 as isize;
    assert_eq!(script.calls(), vec![hwnd], "build 26100: one Mica call");

    // Build 22000: open never asks.
    let app = mock_app();
    app.manage(Bridge::new(Path::new(YAW)));
    let script = Script::new(Some(22_000), Ok(()));
    app.manage(native!(script));
    open(app.handle()).expect("the settings window opens");
    assert!(is_open(app.handle()));
    assert_eq!(script.calls(), Vec::<isize>::new(), "build 22000: no Mica call");

    // No native layer: the window opens all the same.
    let app = mock_app();
    app.manage(Bridge::new(Path::new(YAW)));
    open(app.handle()).expect("the settings window opens without a native layer");
    assert!(is_open(app.handle()));
}
