#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(windows)]

//! The native requests through the bridge (DESIGN.md §4.3, §4.5): `choosePicture`/`chooseFolder`
//! open the core's dialog owned by the settings window, and a chosen path is applied after
//! everything queued meanwhile, hand edits included; Cancel and a failed dialog change nothing and
//! reply with a fresh snapshot; one dialog at a time. `copyDetails` copies the core's details text
//! with the Windows build; `openBackgroundSettings` opens Settings once. A failed native action
//! changes nothing and the request still gets its own reply. Without a native implementation the
//! requests reply unchanged.
//!
//! Tauri's mock runtime with YAW's real handler, configuration and capability; the engine thread
//! runs on the core's fakes with the clock fixed at 12:00, its config.json in a shared store the
//! test can hand-edit. The native side is a scripted double defined inside each test (the shell's
//! native names are imported there); its dialogs wait at channel gates that a failing test releases
//! by dropping them. All paths are synthetic and never touched.

#[macro_use]
mod support;

use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard};

use jiff::Timestamp;
use support::*;
use tauri::Manager;
use tauri::ipc::{InvokeBody, InvokeResponse, InvokeResponseBody};
use yaw_core::appearance::{Color, Theme};
use yaw_core::config::{Config, Schedule, TimeOfDay};
use yaw_core::contract::Command;
use yaw_core::interfaces::{Failure, FailureCause, Store, StoreFile};

/// The test build's dev origin, which Tauri treats as local.
const LOCAL: &str = "http://localhost:1420/";
const YAW: &str = "C:/Synthetic/Yaw";

const WINDOWS_BUILD: u32 = 26300;

// ---------------------------------------------------------------------------------------------
// A store the test thread can hand-edit while the engine thread uses it
// ---------------------------------------------------------------------------------------------

#[derive(Default)]
struct Files {
    files: BTreeMap<StoreFile, (Vec<u8>, Timestamp)>,
    next: i64,
}

/// config.json and state.json in memory, shared across threads; every write or hand edit gets a new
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

    /// A hand edit (or the fixture): new bytes with a new stamp.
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
    copies: Mutex<Vec<(Option<isize>, String)>>,
    copy_results: Mutex<VecDeque<Result<(), Failure>>>,
    settings: Mutex<u32>,
    settings_results: Mutex<VecDeque<Result<(), Failure>>>,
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
        copies: Mutex::new(Vec::new()),
        copy_results: Mutex::new(VecDeque::new()),
        settings: Mutex::new(0),
        settings_results: Mutex::new(VecDeque::new()),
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

    fn copy(&self, owner: Option<isize>, text: &str) -> Result<(), Failure> {
        locked(&self.copies).push((owner, text.to_string()));
        locked(&self.copy_results).pop_front().unwrap_or(Ok(()))
    }

    fn copies(&self) -> Vec<(Option<isize>, String)> {
        locked(&self.copies).clone()
    }

    fn open_settings(&self) -> Result<(), Failure> {
        *locked(&self.settings) += 1;
        locked(&self.settings_results).pop_front().unwrap_or(Ok(()))
    }

    fn settings_opened(&self) -> u32 {
        *locked(&self.settings)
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

            fn copy_text(&self, owner: Option<isize>, text: &str) -> Result<(), Failure> {
                self.0.copy(owner, text)
            }

            fn open_background_settings(&self) -> Result<(), Failure> {
                self.0.open_settings()
            }

            fn windows_build(&self) -> Option<u32> {
                Some(WINDOWS_BUILD)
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
// The engine thread, the mock app and IPC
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

fn theme_name(theme: Theme) -> &'static str {
    match theme {
        Theme::Light => "light",
        Theme::Dark => "dark",
    }
}

fn choose(kind: Kind, theme: Theme) -> String {
    let command = match kind {
        Kind::Picture => "choosePicture",
        Kind::Folder => "chooseFolder",
    };
    format!(
        r#"{{"command":{{"type":"{command}","target":{{"kind":"shared"}},"theme":"{}"}}}}"#,
        theme_name(theme)
    )
}

fn set_schedule(schedule: &Schedule) -> String {
    format!(
        r#"{{"command":{{"type":"setSchedule","lightStart":"{}","darkStart":"{}"}}}}"#,
        schedule.light_start, schedule.dark_start
    )
}

const COPY_DETAILS: &str = r#"{"command":{"type":"copyDetails"}}"#;
const OPEN_SETTINGS: &str = r#"{"command":{"type":"openBackgroundSettings"}}"#;

fn schedule_at(light: (u8, u8), dark: (u8, u8)) -> Schedule {
    Schedule {
        light_start: TimeOfDay::new(light.0, light.1).unwrap(),
        dark_start: TimeOfDay::new(dark.0, dark.1).unwrap(),
    }
}

/// Both themes show colors and remember a picture and a folder each.
fn remembering() -> Config {
    let mut config = colors_config();
    config.light.background.picture.path = Some(PathBuf::from("C:/Synthetic/Old/light.jpg"));
    config.light.background.picture_slideshow.folder = Some(PathBuf::from("C:/Synthetic/Old/LightSlides"));
    config.dark.background.picture.path = Some(PathBuf::from("C:/Synthetic/Old/dark.jpg"));
    config.dark.background.picture_slideshow.folder = Some(PathBuf::from("C:/Synthetic/Old/DarkSlides"));
    config.recent_colors = vec![C_NEW];
    config
}

/// A store holding `config` and the default state.
fn store_with(config: &Config) -> SharedStore {
    let store = SharedStore::default();
    store.put(StoreFile::Config, &config_bytes(config));
    store.put(StoreFile::State, &state_bytes(&yaw_core::state::State::default()));
    store
}

/// `config` with `theme`'s picture or folder set to `path`.
fn with_path(config: &Config, kind: Kind, theme: Theme, path: &Path) -> Config {
    let mut changed = config.clone();
    let background = match theme {
        Theme::Light => &mut changed.light.background,
        Theme::Dark => &mut changed.dark.background,
    };
    match kind {
        Kind::Picture => background.picture.path = Some(path.to_path_buf()),
        Kind::Folder => background.picture_slideshow.folder = Some(path.to_path_buf()),
    }
    changed
}

/// The owner the bridge must pass: the settings window's HWND as an isize, None without one.
fn owner(window: &tauri::WebviewWindow<tauri::test::MockRuntime>) -> Option<isize> {
    window.hwnd().ok().map(|hwnd| hwnd.0 as isize)
}

// ---------------------------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------------------------

#[test]
fn chosen_picture_and_folder_are_saved_through_the_bridge() {
    test_clock!();
    test_source!();
    use yaw_core::native::{Dialog, dialog};
    use yaw_shell::bridge::SETTINGS;

    let mut expected = remembering();
    let store = store_with(&expected);
    let worker = spawn_worker!(store);
    let inbox = worker.get().inbox();
    let (script, gate) = script();
    let app = mock_app!(inbox: worker.get().inbox(), native: native!(script));
    let settings = app.get_webview_window(SETTINGS).expect("the settings window");

    let cases = [
        (Kind::Picture, Theme::Light, "C:/Synthetic/Chosen/light.png"),
        (Kind::Picture, Theme::Dark, "C:/Synthetic/Chosen/dark.jxr"),
        (Kind::Folder, Theme::Light, "C:/Synthetic/Chosen/LightFolder"),
        (Kind::Folder, Theme::Dark, "C:/Synthetic/Chosen/DarkFolder"),
    ];
    for (index, (kind, theme, chosen)) in cases.into_iter().enumerate() {
        let what = format!("{kind:?} {theme:?}");
        let pending = post!(settings, &choose(kind, theme));
        let shown = gate.shown();
        let spec = dialog(
            &expected,
            theme,
            match kind {
                Kind::Picture => Dialog::Picture,
                Kind::Folder => Dialog::Folder,
            },
        );
        assert_eq!(
            shown,
            Shown {
                kind,
                owner: owner(&settings),
                title: spec.title.clone(),
                filter: spec.filter.clone(),
                start: spec.start.clone(),
            },
            "{what}: the core's dialog, owned by the settings window"
        );
        assert_eq!(script.dialogs().len(), index + 1, "{what}: one dialog");

        gate.answer(Ok(Some(PathBuf::from(chosen))));
        let text = reply(&pending);

        expected = with_path(&expected, kind, theme, Path::new(chosen));
        let current = inbox.command(Command::GetSnapshot).expect("a snapshot");
        assert_eq!(current.config, expected, "{what}: only that path changed");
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
fn chosen_path_preserves_hand_edit_while_dialog_is_open() {
    test_clock!();
    test_source!();
    use yaw_shell::bridge::SETTINGS;

    let config = remembering();
    let store = store_with(&config);
    let worker = spawn_worker!(store);
    let inbox = worker.get().inbox();
    let (script, gate) = script();
    let app = mock_app!(inbox: worker.get().inbox(), native: native!(script));
    let settings = app.get_webview_window(SETTINGS).expect("the settings window");

    let pending = post!(settings, &choose(Kind::Picture, Theme::Light));
    gate.shown();
    // A hand edit of config.json while the dialog is open; nothing else reaches the engine.
    let mut edited = config.clone();
    edited.schedule = schedule_at((9, 30), (18, 45));
    edited.dark.background.color.value = Color::rgb(0x40, 0x41, 0x42);
    store.put(StoreFile::Config, &config_bytes(&edited));
    let chosen = PathBuf::from("C:/Synthetic/Chosen/after-edit.jpg");
    gate.answer(Ok(Some(chosen.clone())));
    let text = reply(&pending);

    let expected = with_path(&edited, Kind::Picture, Theme::Light, &chosen);
    let current = inbox.command(Command::GetSnapshot).expect("a snapshot");
    assert_eq!(current.config, expected, "the hand edit and the chosen path");
    assert_eq!(revisioned(&text).0, split(&current).0, "the reply shows both");
    assert_eq!(store.config(), expected, "config.json keeps both");
}

#[test]
fn chosen_path_preserves_queued_settings_while_dialog_is_open() {
    test_clock!();
    test_source!();
    use yaw_shell::bridge::SETTINGS;

    let config = remembering();
    let store = store_with(&config);
    let worker = spawn_worker!(store);
    let inbox = worker.get().inbox();
    let (script, gate) = script();
    let app = mock_app!(inbox: worker.get().inbox(), native: native!(script));
    let settings = app.get_webview_window(SETTINGS).expect("the settings window");

    let pending = post!(settings, &choose(Kind::Folder, Theme::Dark));
    gate.shown();
    // The engine goes on while the dialog is open: another command is handled and answered.
    let schedule = schedule_at((9, 15), (18, 30));
    let other = ipc!(&settings, &set_schedule(&schedule));
    assert!(other.contains("09:15"), "the other command's reply");
    let chosen = PathBuf::from("C:/Synthetic/Chosen/Queued");
    gate.answer(Ok(Some(chosen.clone())));
    let text = reply(&pending);

    let mut expected = with_path(&config, Kind::Folder, Theme::Dark, &chosen);
    expected.schedule = schedule;
    let current = inbox.command(Command::GetSnapshot).expect("a snapshot");
    assert_eq!(current.config, expected, "both changes");
    assert_eq!(revisioned(&text).0, split(&current).0, "the reply shows both");
    assert_eq!(store.config(), expected, "config.json keeps both");
}

#[test]
fn cancel_and_dialog_failure_return_fresh_state() {
    test_clock!();
    test_source!();
    use yaw_shell::bridge::SETTINGS;

    let mut expected = remembering();
    let store = store_with(&expected);
    let worker = spawn_worker!(store);
    let inbox = worker.get().inbox();
    let (script, gate) = script();
    let app = mock_app!(inbox: worker.get().inbox(), native: native!(script));
    let settings = app.get_webview_window(SETTINGS).expect("the settings window");

    let outcomes: [(&str, DialogResult, Schedule); 2] = [
        ("Cancel", Ok(None), schedule_at((6, 5), (20, 5))),
        (
            "a failed dialog",
            Err(Failure::short_lived(FailureCause::Other)),
            schedule_at((6, 10), (20, 10)),
        ),
    ];
    for (what, outcome, schedule) in outcomes {
        let pending = post!(settings, &choose(Kind::Folder, Theme::Light));
        gate.shown();
        // The state changes while the dialog is open.
        let changed = inbox
            .command(Command::SetSchedule {
                light_start: schedule.light_start,
                dark_start: schedule.dark_start,
            })
            .expect("a reply");
        assert_eq!(changed.config.schedule, schedule);
        gate.answer(outcome);
        let text = reply(&pending);

        expected.schedule = schedule;
        let current = inbox.command(Command::GetSnapshot).expect("a snapshot");
        assert_eq!(current.config, expected, "{what}: no path changed");
        assert_eq!(
            revisioned(&text).0,
            split(&current).0,
            "{what}: a fresh reply that includes the change"
        );
        assert_eq!(store.config(), expected, "{what}: config.json");
    }
    assert_eq!(script.dialogs().len(), 2);
}

#[test]
fn only_one_dialog_is_open_and_the_guard_is_released() {
    test_clock!();
    test_source!();
    use yaw_shell::bridge::SETTINGS;

    let config = remembering();
    let store = store_with(&config);
    let worker = spawn_worker!(store);
    let inbox = worker.get().inbox();
    let (script, gate) = script();
    let app = mock_app!(inbox: worker.get().inbox(), native: native!(script));
    let settings = app.get_webview_window(SETTINGS).expect("the settings window");

    let first = post!(settings, &choose(Kind::Picture, Theme::Light));
    gate.shown();

    // A second Browse while the first dialog is open gets its own reply at once, without a dialog.
    let second = ipc!(&settings, &choose(Kind::Folder, Theme::Dark));
    assert_eq!(script.dialogs().len(), 1, "one dialog at a time");
    let current = inbox.command(Command::GetSnapshot).expect("a snapshot");
    assert_eq!(revisioned(&second).0, split(&current).0, "the second reply");
    assert!(
        first.try_recv().is_err(),
        "the first request still waits for its dialog"
    );

    gate.answer(Ok(None));
    let text = reply(&first);
    assert_eq!(revisioned(&text).0, split(&current).0, "Cancel changes nothing");

    // The guard was released: a later Browse opens a dialog again.
    let later = post!(settings, &choose(Kind::Folder, Theme::Dark));
    let shown = gate.shown();
    assert_eq!(shown.kind, Kind::Folder);
    assert_eq!(script.dialogs().len(), 2);
    gate.answer(Err(Failure::lasting(FailureCause::Other)));
    reply(&later);

    // And again after a failed dialog.
    let last = post!(settings, &choose(Kind::Picture, Theme::Dark));
    gate.shown();
    assert_eq!(script.dialogs().len(), 3);
    gate.answer(Ok(None));
    reply(&last);
    assert_eq!(store.config(), config, "nothing was chosen");
}

#[test]
fn copy_details_uses_core_text_owner_and_failure_policy() {
    test_clock!();
    test_source!();
    use yaw_core::native::details;
    use yaw_shell::bridge::SETTINGS;

    let config = remembering();
    let store = store_with(&config);
    let worker = spawn_worker!(store);
    let inbox = worker.get().inbox();
    let (script, _gate) = script();
    locked(&script.copy_results).extend([Ok(()), Err(Failure::short_lived(FailureCause::NotReady))]);
    let app = mock_app!(inbox: worker.get().inbox(), native: native!(script));
    let settings = app.get_webview_window(SETTINGS).expect("the settings window");

    for (index, what) in ["a copy", "a failed copy"].into_iter().enumerate() {
        let before = inbox.command(Command::GetSnapshot).expect("a snapshot");
        let text = ipc!(&settings, COPY_DETAILS);
        let copies = script.copies();
        assert_eq!(copies.len(), index + 1, "{what}: copied once");
        assert_eq!(
            copies[index],
            (owner(&settings), details(&before, Some(WINDOWS_BUILD))),
            "{what}: the core's text with the Windows build, owned by the settings window"
        );
        let (payload, revision) = revisioned(&text);
        let (before_payload, before_revision) = split(&before);
        assert_eq!(payload, before_payload, "{what}: its own unchanged snapshot");
        assert!(revision > before_revision, "{what}: a new hand-out");
        assert_eq!(store.config(), config, "{what}: no config change");
    }
    assert_eq!(script.dialogs().len(), 0);
    assert_eq!(script.settings_opened(), 0);
}

#[test]
fn background_settings_is_called_once_and_failure_still_replies() {
    test_clock!();
    test_source!();
    use yaw_shell::bridge::SETTINGS;

    let config = remembering();
    let store = store_with(&config);
    let worker = spawn_worker!(store);
    let inbox = worker.get().inbox();
    let (script, _gate) = script();
    locked(&script.settings_results).extend([Ok(()), Err(Failure::lasting(FailureCause::NotFound))]);
    let app = mock_app!(inbox: worker.get().inbox(), native: native!(script));
    let settings = app.get_webview_window(SETTINGS).expect("the settings window");

    for (index, what) in ["opened", "failed to open"].into_iter().enumerate() {
        let before = inbox.command(Command::GetSnapshot).expect("a snapshot");
        let text = ipc!(&settings, OPEN_SETTINGS);
        assert_eq!(
            script.settings_opened(),
            u32::try_from(index).unwrap() + 1,
            "{what}: Settings is opened once"
        );
        assert_eq!(
            revisioned(&text).0,
            split(&before).0,
            "{what}: the unchanged snapshot"
        );
        assert_eq!(store.config(), config, "{what}: no config change");
    }
    assert!(script.copies().is_empty());
    assert!(script.dialogs().is_empty());
}

#[test]
fn native_requests_without_managed_native_preserve_existing_replies() {
    test_clock!();
    test_source!();
    use yaw_shell::bridge::SETTINGS;

    let config = remembering();
    let store = store_with(&config);
    let worker = spawn_worker!(store);
    let inbox = worker.get().inbox();

    // With a native implementation the request acts.
    let (script, _gate) = script();
    let app = mock_app!(inbox: worker.get().inbox(), native: native!(script));
    let settings = app.get_webview_window(SETTINGS).expect("the settings window");
    ipc!(&settings, COPY_DETAILS);
    assert_eq!(script.copies().len(), 1, "the native implementation copies");

    // Without one, every native request replies with the unchanged snapshot and does nothing.
    let bare = mock_app!(inbox: worker.get().inbox());
    let window = bare.get_webview_window(SETTINGS).expect("the settings window");
    let requests = [
        choose(Kind::Picture, Theme::Light),
        choose(Kind::Folder, Theme::Dark),
        COPY_DETAILS.to_string(),
        OPEN_SETTINGS.to_string(),
    ];
    let mut previous = split(&inbox.command(Command::GetSnapshot).expect("a snapshot"));
    for json in requests {
        let text = ipc!(&window, &json);
        let (payload, revision) = revisioned(&text);
        assert_eq!(payload, previous.0, "{json}: the unchanged snapshot");
        assert!(revision > previous.1, "{json}: its own reply");
        previous = (payload, revision);
    }
    assert_eq!(
        script.copies().len(),
        1,
        "the other app's native implementation is not used"
    );
    assert_eq!(store.config(), config, "nothing changed");
}
