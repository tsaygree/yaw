#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(windows)]

//! Identify displays through the bridge (DESIGN.md §4.3, §9.1): `identifyDisplays` hands the
//! connected listed displays' numbers, in list order, to the native side and replies with the
//! unchanged snapshot; a failed identify still replies; without a native implementation the request
//! replies unchanged. Nothing changes the settings and no dialog opens.
//!
//! Tauri's mock runtime with YAW's real handler, configuration and capability; the engine thread
//! runs on the core's fakes (the raw fake wallpaper, which reports a layout: display A only) with
//! the clock fixed at 12:00. B has own settings and isn't connected. The native side is a scripted
//! double (the harness of native_requests.rs); its identify calls are recorded and their results
//! scripted. All paths are synthetic and never touched.

#[macro_use]
mod support;

use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use jiff::Timestamp;
use support::*;
use tauri::Manager;
use tauri::ipc::{InvokeBody, InvokeResponseBody};
use yaw_core::appearance::Theme;
use yaw_core::config::{Config, DisplaySettings, DisplayTheme};
use yaw_core::contract::Command;
use yaw_core::interfaces::{Failure, FailureCause, Store, StoreFile};
use yaw_core::state::DisplayKey;

/// The test build's dev origin, which Tauri treats as local.
const LOCAL: &str = "http://localhost:1420/";
const YAW: &str = "C:/Synthetic/Yaw";

const IDENTIFY: &str = r#"{"command":{"type":"identifyDisplays"}}"#;

// ---------------------------------------------------------------------------------------------
// A store the engine thread uses and the test reads (as in native_requests.rs)
// ---------------------------------------------------------------------------------------------

#[derive(Default)]
struct Files {
    files: BTreeMap<StoreFile, (Vec<u8>, Timestamp)>,
    next: i64,
}

/// config.json and state.json in memory, shared across threads; every write gets a new
/// modification stamp.
#[derive(Clone, Default)]
struct SharedStore(Arc<Mutex<Files>>);

impl SharedStore {
    fn lock(&self) -> MutexGuard<'_, Files> {
        locked(&self.0)
    }

    fn put(&self, file: StoreFile, bytes: &[u8]) {
        let mut files = self.lock();
        files.next += 1;
        let stamp = Timestamp::from_second(1_800_000_000 + files.next).unwrap();
        files.files.insert(file, (bytes.to_vec(), stamp));
    }

    fn content(&self, file: StoreFile) -> Option<Vec<u8>> {
        self.lock().files.get(&file).map(|(bytes, _)| bytes.clone())
    }

    /// config.json, which must load cleanly.
    fn config(&self) -> Config {
        let bytes = self.content(StoreFile::Config).expect("config.json exists");
        let loaded = Config::load(Some(&bytes));
        assert!(loaded.problems.is_empty(), "config.json loads cleanly");
        loaded.config
    }
}

impl Store for SharedStore {
    fn read(&mut self, file: StoreFile) -> Result<Option<Vec<u8>>, Failure> {
        Ok(self.content(file))
    }

    fn write(&mut self, file: StoreFile, content: &[u8]) -> Result<(), Failure> {
        self.put(file, content);
        Ok(())
    }

    fn modified(&mut self, file: StoreFile) -> Result<Option<Timestamp>, Failure> {
        Ok(self.lock().files.get(&file).map(|(_, stamp)| *stamp))
    }

    fn set_aside_config(&mut self) -> Result<(), Failure> {
        self.lock()
            .files
            .remove(&StoreFile::Config)
            .map(|_| ())
            .ok_or(Failure::lasting(FailureCause::NotFound))
    }
}

// ---------------------------------------------------------------------------------------------
// The native double's script (std and the core only; the trait is implemented inside each test)
// ---------------------------------------------------------------------------------------------

/// What the double records and answers.
#[derive(Default)]
struct Script {
    identify_calls: Mutex<Vec<Vec<(DisplayKey, u32)>>>,
    identify_results: Mutex<VecDeque<Result<(), Failure>>>,
    dialogs: Mutex<u32>,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

impl Script {
    fn identify(&self, numbers: &[(DisplayKey, u32)]) -> Result<(), Failure> {
        locked(&self.identify_calls).push(numbers.to_vec());
        locked(&self.identify_results).pop_front().unwrap_or(Ok(()))
    }

    fn identify_calls(&self) -> Vec<Vec<(DisplayKey, u32)>> {
        locked(&self.identify_calls).clone()
    }

    fn dialog(&self) -> Result<Option<PathBuf>, Failure> {
        *locked(&self.dialogs) += 1;
        Ok(None)
    }

    fn dialogs(&self) -> u32 {
        *locked(&self.dialogs)
    }
}

/// The scripted native implementation over `$script`, as the managed `Arc<dyn Native>`.
macro_rules! native {
    ($script:expr) => {{
        struct Double(std::sync::Arc<Script>);

        impl yaw_shell::native::Native for Double {
            fn choose_picture(
                &self,
                _owner: Option<isize>,
                _spec: &yaw_core::native::DialogSpec,
            ) -> Result<Option<PathBuf>, Failure> {
                self.0.dialog()
            }

            fn choose_folder(
                &self,
                _owner: Option<isize>,
                _spec: &yaw_core::native::DialogSpec,
            ) -> Result<Option<PathBuf>, Failure> {
                self.0.dialog()
            }

            fn copy_text(&self, _owner: Option<isize>, _text: &str) -> Result<(), Failure> {
                Ok(())
            }

            fn open_background_settings(&self) -> Result<(), Failure> {
                Ok(())
            }

            fn windows_build(&self) -> Option<u32> {
                None
            }

            fn scan(&self, _folder: &Path, _include_subfolders: bool) -> Result<Vec<PathBuf>, Failure> {
                Ok(Vec::new())
            }

            fn thumbnail(&self, _path: &Path, _size: u32) -> Result<Vec<u8>, Failure> {
                Err(Failure::lasting(FailureCause::Unsupported))
            }

            fn identify_displays(&self, numbers: &[(DisplayKey, u32)]) -> Result<(), Failure> {
                self.0.identify(numbers)
            }
        }

        let native: std::sync::Arc<dyn yaw_shell::native::Native> =
            std::sync::Arc::new(Double($script.clone()));
        native
    }};
}

// ---------------------------------------------------------------------------------------------
// The engine thread, the mock app and IPC (as in native_requests.rs)
// ---------------------------------------------------------------------------------------------

/// Start the engine thread over `$store` with the clock fixed at 12:00 (needs `test_clock!()` and
/// `test_source!()`); waits for the first report. The returned guard stops it if the test fails.
macro_rules! spawn_worker {
    ($store:expr) => {{
        let control = Control::fixed(at("12:00"));
        let (events, _log) = event_channel();
        let (reports_tx, reports) = report_channel::<yaw_shell::runner::Update>();
        let store: SharedStore = $store.clone();
        let worker = yaw_shell::engine_thread::spawn(yaw_shell::engine_thread::Setup {
            make: move || {
                let log = yaw_core::fakes::CallLog::new();
                (
                    yaw_core::engine::Platform {
                        theme: yaw_core::fakes::FakeSystemTheme::new(&log),
                        wallpaper: yaw_core::fakes::FakeWallpaper::new(&log, original_desktop()),
                        folder: fake_folder(&log),
                        store: store.clone(),
                        autostart: Box::new(yaw_core::fakes::FakeAutostart::new()),
                    },
                    TestRandom,
                )
            },
            capabilities: yaw_core::engine::Capabilities::default(),
            report: reporter(reports_tx, &control),
            clock: TestClock(control.clone()),
            events: starter!(SourceScript::default(), control, events),
            apartment: test_apartment(&events),
        })
        .expect("the engine thread starts");
        let worker = crate::support::OnDrop::new(worker, |worker: yaw_shell::engine_thread::EngineThread| {
            let _ = worker.stop();
        });
        reports.next_report();
        worker
    }};
}

/// The mock app with YAW's handler, the engine's inbox, the bridge and the open settings window;
/// with `native: $native` also the native implementation and its request state.
macro_rules! mock_app {
    (inbox: $inbox:expr $(, native: $native:expr)? $(,)?) => {{
        let app = tauri::test::mock_builder()
            .invoke_handler(yaw_shell::bridge::handler())
            .build(tauri::generate_context!())
            .expect("the mock app builds");
        app.manage($inbox);
        app.manage(yaw_shell::bridge::Bridge::new(Path::new(YAW)));
        $(
            app.manage($native);
            app.manage(yaw_shell::native::Requests::default());
        )?
        yaw_shell::bridge::open(app.handle()).expect("the settings window opens");
        app
    }};
}

/// One blocking IPC request from `$window`: `send` with the JSON body `$json`.
macro_rules! ipc {
    ($window:expr, $json:expr) => {{
        let request = tauri::webview::InvokeRequest {
            cmd: "send".to_string(),
            callback: tauri::ipc::CallbackFn(0),
            error: tauri::ipc::CallbackFn(1),
            url: LOCAL.parse().expect("a URL"),
            body: body($json),
            headers: Default::default(),
            invoke_key: tauri::test::INVOKE_KEY.to_string(),
        };
        ok_json(tauri::test::get_ipc_response($window, request))
    }};
}

/// A JSON request body.
fn body(json: &str) -> InvokeBody {
    InvokeResponseBody::from(json.to_string())
        .deserialize()
        .map(InvokeBody::Json)
        .expect("a JSON body")
}

/// The JSON text of an accepted IPC reply.
fn ok_json(response: Result<InvokeResponseBody, impl std::fmt::Debug>) -> String {
    match response {
        Ok(InvokeResponseBody::Json(text)) => text,
        Ok(InvokeResponseBody::Raw(_)) => panic!("expected a JSON reply, got raw bytes"),
        Err(error) => panic!("expected a reply, got the error {error:?}"),
    }
}

// ---------------------------------------------------------------------------------------------
// The configuration
// ---------------------------------------------------------------------------------------------

fn b() -> DisplayKey {
    DisplayKey("B".to_string())
}

/// Light and Dark colors; B (not connected) has its own Light color.
fn own_b() -> Config {
    let mut config = colors_config();
    config.displays.insert(
        b(),
        DisplaySettings {
            name: None,
            light: Some(DisplayTheme {
                background: color_bg(Theme::Light, C_NEW),
            }),
            dark: None,
        },
    );
    config
}

/// A store holding `config` and the default state.
fn store_with(config: &Config) -> SharedStore {
    let store = SharedStore::default();
    store.put(StoreFile::Config, &config_bytes(config));
    store.put(StoreFile::State, &state_bytes(&yaw_core::state::State::default()));
    store
}

// ---------------------------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------------------------

#[test]
fn identify_reaches_the_native_side_with_the_connected_numbers() {
    test_clock!();
    test_source!();
    use yaw_shell::bridge::SETTINGS;

    let config = own_b();
    let store = store_with(&config);
    let worker = spawn_worker!(store);
    let inbox = worker.get().inbox();
    let script = Arc::new(Script::default());
    let app = mock_app!(inbox: worker.get().inbox(), native: native!(script));
    let settings = app.get_webview_window(SETTINGS).expect("the settings window");

    let text = ipc!(&settings, IDENTIFY);
    let current = inbox.command(Command::GetSnapshot).expect("a snapshot");
    assert_eq!(
        revisioned(&text).0,
        split(&current).0,
        "the reply is the current snapshot"
    );
    assert_eq!(
        script.identify_calls(),
        vec![vec![(a(), 1)]],
        "A only: B isn't connected"
    );
    assert_eq!(store.config(), config, "config.json unchanged");
    assert_eq!(script.dialogs(), 0, "no dialog");
}

#[test]
fn a_failed_identify_still_replies() {
    test_clock!();
    test_source!();
    use yaw_shell::bridge::SETTINGS;

    let config = own_b();
    let store = store_with(&config);
    let worker = spawn_worker!(store);
    let inbox = worker.get().inbox();
    let script = Arc::new(Script::default());
    locked(&script.identify_results).push_back(Err(Failure::lasting(FailureCause::Unsupported)));
    let app = mock_app!(inbox: worker.get().inbox(), native: native!(script));
    let settings = app.get_webview_window(SETTINGS).expect("the settings window");

    let text = ipc!(&settings, IDENTIFY);
    let current = inbox.command(Command::GetSnapshot).expect("a snapshot");
    assert_eq!(revisioned(&text).0, split(&current).0, "a reply arrives");
    assert_eq!(script.identify_calls().len(), 1, "one call");
    assert_eq!(store.config(), config);
}

#[test]
fn identify_without_a_native_side_replies_unchanged() {
    test_clock!();
    test_source!();
    use yaw_shell::bridge::SETTINGS;

    let config = own_b();
    let store = store_with(&config);
    let worker = spawn_worker!(store);
    let inbox = worker.get().inbox();
    let app = mock_app!(inbox: worker.get().inbox());
    let settings = app.get_webview_window(SETTINGS).expect("the settings window");

    let before = inbox.command(Command::GetSnapshot).expect("a snapshot");
    let text = ipc!(&settings, IDENTIFY);
    let (payload, revision) = revisioned(&text);
    let (before_payload, before_revision) = split(&before);
    assert_eq!(payload, before_payload, "the unchanged snapshot");
    assert!(revision > before_revision, "its own reply");
    assert_eq!(store.config(), config);
}
