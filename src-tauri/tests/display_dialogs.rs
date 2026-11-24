#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(windows)]

//! Browse for a display's own settings through the bridge (DESIGN.md §4.3, §6.7):
//! `choosePicture`/`chooseFolder` with a display target open the core's display dialog, owned by
//! the settings window, and a chosen path lands in that display's own setting of the theme only;
//! without own settings for the theme no dialog opens and the reply is the unchanged snapshot;
//! Cancel changes nothing.
//!
//! Tauri's mock runtime with YAW's real handler, configuration and capability; the engine thread
//! runs on the core's fakes (the raw fake wallpaper, which reports a layout: display A only) with
//! the clock fixed at 12:00, so B, with own Light settings, is listed as display 2 and isn't
//! connected. The native side is a scripted double (the harness of native_requests.rs); its dialogs
//! wait at channel gates that a failing test releases by dropping them. All paths are synthetic and
//! never touched.

#[macro_use]
mod support;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard};

use jiff::Timestamp;
use support::*;
use tauri::Manager;
use tauri::ipc::{InvokeBody, InvokeResponse, InvokeResponseBody};
use yaw_core::appearance::Theme;
use yaw_core::config::{Background, Config, DisplaySettings, DisplayTheme};
use yaw_core::contract::Command;
use yaw_core::interfaces::{Failure, FailureCause, Store, StoreFile};
use yaw_core::state::DisplayKey;

/// The test build's dev origin, which Tauri treats as local.
const LOCAL: &str = "http://localhost:1420/";
const YAW: &str = "C:/Synthetic/Yaw";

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
        match self.0.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }

    /// The fixture or a write: new bytes with a new stamp.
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

/// Which dialog the double was asked to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Picture,
    Folder,
}

/// One dialog call: its kind, owner window, title, filter and start folder.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Shown {
    kind: Kind,
    owner: Option<isize>,
    title: String,
    filter: Option<(String, String)>,
    start: Option<PathBuf>,
}

type DialogResult = Result<Option<PathBuf>, Failure>;

/// What the double records and answers. A dialog reports that it is shown, then waits (bounded)
/// for the test's answer; a dropped answer channel ends it as Cancel.
struct Script {
    shown: Mutex<Sender<Shown>>,
    answers: Mutex<Receiver<DialogResult>>,
    dialogs: Mutex<Vec<Shown>>,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

/// The test's side of the dialog gate: dialogs as they are shown, and their answers.
struct Gate {
    shown: Receiver<Shown>,
    answers: Sender<DialogResult>,
}

impl Gate {
    /// The next dialog the double shows (bounded wait).
    fn shown(&self) -> Shown {
        self.shown.recv_timeout(DEADLINE).expect("a dialog is shown")
    }

    fn answer(&self, result: DialogResult) {
        self.answers
            .send(result)
            .expect("the dialog waits for its answer");
    }
}

fn script() -> (Arc<Script>, Gate) {
    let (shown_tx, shown_rx) = mpsc::channel();
    let (answers_tx, answers_rx) = mpsc::channel();
    let script = Arc::new(Script {
        shown: Mutex::new(shown_tx),
        answers: Mutex::new(answers_rx),
        dialogs: Mutex::new(Vec::new()),
    });
    (
        script,
        Gate {
            shown: shown_rx,
            answers: answers_tx,
        },
    )
}

impl Script {
    fn dialog(&self, shown: Shown) -> DialogResult {
        locked(&self.dialogs).push(shown.clone());
        let _ = locked(&self.shown).send(shown);
        match locked(&self.answers).recv_timeout(DEADLINE) {
            Ok(result) => result,
            Err(_) => Ok(None),
        }
    }

    fn dialogs(&self) -> Vec<Shown> {
        locked(&self.dialogs).clone()
    }
}

/// The scripted native implementation over `$script`, as the managed `Arc<dyn Native>`.
macro_rules! native {
    ($script:expr) => {{
        struct Double(std::sync::Arc<Script>);

        fn shown(kind: Kind, owner: Option<isize>, spec: &yaw_core::native::DialogSpec) -> Shown {
            Shown {
                kind,
                owner,
                title: spec.title.clone(),
                filter: spec.filter.clone(),
                start: spec.start.clone(),
            }
        }

        impl yaw_shell::native::Native for Double {
            fn choose_picture(
                &self,
                owner: Option<isize>,
                spec: &yaw_core::native::DialogSpec,
            ) -> Result<Option<PathBuf>, Failure> {
                self.0.dialog(shown(Kind::Picture, owner, spec))
            }

            fn choose_folder(
                &self,
                owner: Option<isize>,
                spec: &yaw_core::native::DialogSpec,
            ) -> Result<Option<PathBuf>, Failure> {
                self.0.dialog(shown(Kind::Folder, owner, spec))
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

/// One IPC request handed to `$window`'s webview without waiting; the reply arrives on the channel.
macro_rules! post {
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
        let webview: tauri::Webview<tauri::test::MockRuntime> = $window.as_ref().clone();
        let (tx, rx) = mpsc::channel::<Result<String, String>>();
        webview.on_message(
            request,
            Box::new(move |_webview, _cmd, response, _callback, _error| {
                let reply = match response {
                    InvokeResponse::Ok(InvokeResponseBody::Json(text)) => Ok(text),
                    other => Err(format!("{other:?}")),
                };
                let _ = tx.send(reply);
            }),
        );
        rx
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

/// The reply that arrives on `rx` (bounded wait), as JSON text.
fn reply(rx: &Receiver<Result<String, String>>) -> String {
    rx.recv_timeout(DEADLINE)
        .expect("the request is answered")
        .expect("the request succeeds")
}

// ---------------------------------------------------------------------------------------------
// Commands and configurations
// ---------------------------------------------------------------------------------------------

fn b() -> DisplayKey {
    DisplayKey("B".to_string())
}

/// A Browse command for `display`'s own `theme` settings.
fn choose(kind: Kind, display: &str, theme: &str) -> String {
    let command = match kind {
        Kind::Picture => "choosePicture",
        Kind::Folder => "chooseFolder",
    };
    format!(
        r#"{{"command":{{"type":"{command}","target":{{"kind":"display","key":"{display}"}},"theme":"{theme}"}}}}"#
    )
}

/// Light and Dark colors; B (not connected) has its own Light color with a remembered picture and
/// folder.
fn own_b() -> Config {
    let mut own = color_bg(Theme::Light, C_NEW);
    own.picture.path = Some(PathBuf::from("C:/Synthetic/Old/b.jpg"));
    own.picture_slideshow.folder = Some(PathBuf::from("C:/Synthetic/Old/BSlides"));
    let mut config = colors_config();
    config.displays.insert(
        b(),
        DisplaySettings {
            name: None,
            light: Some(DisplayTheme { background: own }),
            dark: None,
        },
    );
    config
}

/// B's own Light background in `config`.
fn own_light(config: &mut Config) -> &mut Background {
    &mut config
        .displays
        .get_mut(&b())
        .unwrap()
        .light
        .as_mut()
        .unwrap()
        .background
}

/// A store holding `config` and the default state.
fn store_with(config: &Config) -> SharedStore {
    let store = SharedStore::default();
    store.put(StoreFile::Config, &config_bytes(config));
    store.put(StoreFile::State, &state_bytes(&yaw_core::state::State::default()));
    store
}

/// The owner the bridge must pass: the settings window's HWND as an isize, None without one.
fn owner(window: &tauri::WebviewWindow<tauri::test::MockRuntime>) -> Option<isize> {
    window.hwnd().ok().map(|hwnd| hwnd.0 as isize)
}

// ---------------------------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------------------------

#[test]
fn display_dialogs_open_the_core_spec_and_save_the_choice() {
    test_clock!();
    test_source!();
    use yaw_core::native::{Dialog, display_dialog};
    use yaw_shell::bridge::SETTINGS;

    let config = own_b();
    let store = store_with(&config);
    let worker = spawn_worker!(store);
    let inbox = worker.get().inbox();
    let (script, gate) = script();
    let app = mock_app!(inbox: worker.get().inbox(), native: native!(script));
    let settings = app.get_webview_window(SETTINGS).expect("the settings window");

    let cases = [
        (
            Kind::Picture,
            Dialog::Picture,
            "Choose a picture for Light on display 2",
            "C:/Synthetic/Old",
            "C:/Synthetic/Chosen/b.png",
        ),
        (
            Kind::Folder,
            Dialog::Folder,
            "Choose a folder for the Light slideshow on display 2",
            "C:/Synthetic/Old/BSlides",
            "C:/Synthetic/Chosen/BFolder",
        ),
    ];
    let mut expected = config.clone();
    for (index, (kind, dialog, title, start, chosen)) in cases.into_iter().enumerate() {
        let what = format!("{kind:?}");
        let before = inbox.command(Command::GetSnapshot).expect("a snapshot");
        let spec = display_dialog(&before, &b(), Theme::Light, dialog);
        assert_eq!(spec.title, title, "{what}");
        assert_eq!(spec.start, Some(PathBuf::from(start)), "{what}");

        let pending = post!(settings, &choose(kind, "B", "light"));
        let shown = gate.shown();
        assert_eq!(
            shown,
            Shown {
                kind,
                owner: owner(&settings),
                title: spec.title.clone(),
                filter: spec.filter.clone(),
                start: spec.start.clone(),
            },
            "{what}: the core's display dialog, owned by the settings window"
        );
        assert_eq!(script.dialogs().len(), index + 1, "{what}: one dialog");

        gate.answer(Ok(Some(PathBuf::from(chosen))));
        let text = reply(&pending);

        match kind {
            Kind::Picture => own_light(&mut expected).picture.path = Some(PathBuf::from(chosen)),
            Kind::Folder => own_light(&mut expected).picture_slideshow.folder = Some(PathBuf::from(chosen)),
        }
        let current = inbox.command(Command::GetSnapshot).expect("a snapshot");
        assert_eq!(current.config, expected, "{what}: only B's own path changed");
        assert_eq!(
            current.config.light, config.light,
            "{what}: shared Light unchanged"
        );
        assert_eq!(
            revisioned(&text).0,
            split(&current).0,
            "{what}: the reply is the snapshot after the choice"
        );
        assert!(text.contains(chosen), "{what}: the reply shows the path");
        assert_eq!(store.config(), expected, "{what}: config.json");
    }
}

#[test]
fn a_display_without_own_settings_opens_no_dialog() {
    test_clock!();
    test_source!();
    use yaw_shell::bridge::SETTINGS;

    let config = own_b();
    let store = store_with(&config);
    let worker = spawn_worker!(store);
    let inbox = worker.get().inbox();
    let (script, _gate) = script();
    let app = mock_app!(inbox: worker.get().inbox(), native: native!(script));
    let settings = app.get_webview_window(SETTINGS).expect("the settings window");

    for json in [
        choose(Kind::Picture, "B", "dark"),
        choose(Kind::Picture, "A", "light"),
    ] {
        let text = ipc!(&settings, &json);
        let current = inbox.command(Command::GetSnapshot).expect("a snapshot");
        assert_eq!(
            revisioned(&text).0,
            split(&current).0,
            "{json}: the unchanged snapshot"
        );
        assert_eq!(current.config, config, "{json}: nothing changed");
    }
    assert!(script.dialogs().is_empty(), "no dialog");
    assert_eq!(store.config(), config);
}

#[test]
fn cancel_keeps_the_display_settings() {
    test_clock!();
    test_source!();
    use yaw_shell::bridge::SETTINGS;

    let config = own_b();
    let store = store_with(&config);
    let worker = spawn_worker!(store);
    let inbox = worker.get().inbox();
    let (script, gate) = script();
    let app = mock_app!(inbox: worker.get().inbox(), native: native!(script));
    let settings = app.get_webview_window(SETTINGS).expect("the settings window");

    let pending = post!(settings, &choose(Kind::Folder, "B", "light"));
    gate.shown();
    gate.answer(Ok(None));
    let text = reply(&pending);
    let current = inbox.command(Command::GetSnapshot).expect("a snapshot");
    assert_eq!(revisioned(&text).0, split(&current).0, "a fresh reply");
    assert_eq!(current.config, config, "Cancel changes nothing");
    assert_eq!(script.dialogs().len(), 1);
    assert_eq!(store.config(), config);
}
