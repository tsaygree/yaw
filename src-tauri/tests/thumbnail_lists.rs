#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(windows)]

//! Preview lists with listed displays (DESIGN.md §4.2, §4.3 Thumbnails, §9.5): each theme's folder
//! slot and current-picture slot take a list (the column's entry, then each listed display's), and
//! each item gets its own `thumbnails` or `preview` event, in list order, on that slot's one
//! worker. A newer demand, a closed window or a panic ends the rest of a running list; there are
//! still exactly four workers. Without listed displays each list holds the column's entry only.
//!
//! Tauri's mock runtime with YAW's real configuration and an open settings window (the harness of
//! thumbnails.rs, previews.rs and worker_panics.rs); both events are collected by listeners that
//! only forward them to channels. The mock runtime never fires Destroyed, so the test calls
//! `closed` directly. The native side is a scripted double: it answers scans per folder, decodes
//! every picture to its path's bytes, and chosen calls wait at channel gates (released by the test
//! or by dropping them) or panic once. That nothing happened is shown with a later job on the same
//! slot, whose single worker runs jobs in order. Paths and bytes are synthetic.

#[macro_use]
mod support;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard};

use support::*;
use tauri::Listener;
use tauri::Manager;
use tauri::ipc::{InvokeBody, InvokeResponseBody};
use yaw_core::appearance::{Color, Fit, Theme};
use yaw_core::config::{Background, DisplaySettings, DisplayTheme, Mode, Source};
use yaw_core::contract::{Current, DisplaySize, DisplayThemeView, DisplayView, Snapshot};
use yaw_core::interfaces::{Failure, FailureCause};
use yaw_core::state::DisplayKey;
use yaw_core::thumbnails::{PREVIEW_SIZE, SIZE};

const YAW: &str = "C:/Synthetic/Yaw";
const DAY: &str = "C:/Synthetic/Day";
const HDR: &str = "C:/Synthetic/HDR";
const NIGHT: &str = "C:/Synthetic/Night";
const DARK_OWN: &str = "C:/Synthetic/DarkOwn";

// ---------------------------------------------------------------------------------------------
// The native double's script (std and the core only; the trait is implemented inside each test)
// ---------------------------------------------------------------------------------------------

/// One native call of the workers: a scan, or a decode at a size.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Call {
    Scan(PathBuf),
    Decode(PathBuf, u32),
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

/// A gated call: the release it waits for and where it reports that it was entered.
type CallGate = (Call, Receiver<()>, Sender<Call>);

/// Scan results per folder, call gates, one-shot panics, the record of every call and how many
/// calls run at once.
#[derive(Default)]
struct Script {
    folders: Mutex<BTreeMap<PathBuf, Vec<PathBuf>>>,
    gates: Mutex<Vec<CallGate>>,
    panics: Mutex<Vec<Call>>,
    calls: Mutex<Vec<Call>>,
    running: AtomicUsize,
    most_running: AtomicUsize,
}

/// The bytes the double returns for a picture: its path, so every image is distinct.
fn bytes(path: &Path) -> Vec<u8> {
    path.to_string_lossy().as_bytes().to_vec()
}

impl Script {
    fn folder(&self, folder: &str, files: Vec<PathBuf>) {
        locked(&self.folders).insert(PathBuf::from(folder), files);
    }

    /// The next `call` reports itself on the returned receiver and waits until the returned sender
    /// sends (or is dropped).
    fn gate(&self, call: Call) -> (Sender<()>, Receiver<Call>) {
        let (release_tx, release_rx) = mpsc::channel();
        let (entered_tx, entered_rx) = mpsc::channel();
        locked(&self.gates).push((call, release_rx, entered_tx));
        (release_tx, entered_rx)
    }

    /// The next `call` panics.
    fn panic_at(&self, call: Call) {
        locked(&self.panics).push(call);
    }

    /// Records `call`, counts it as running, waits at its gate, and panics if it is armed.
    fn enter(&self, call: Call) {
        locked(&self.calls).push(call.clone());
        let now = self.running.fetch_add(1, Ordering::SeqCst) + 1;
        self.most_running.fetch_max(now, Ordering::SeqCst);
        let gate = {
            let mut gates = locked(&self.gates);
            gates
                .iter()
                .position(|(gated, _, _)| *gated == call)
                .map(|index| gates.remove(index))
        };
        if let Some((_, release, entered)) = gate {
            let _ = entered.send(call.clone());
            let _ = release.recv_timeout(DEADLINE);
        }
        let armed = {
            let mut panics = locked(&self.panics);
            panics
                .iter()
                .position(|armed| *armed == call)
                .map(|index| panics.remove(index))
        };
        if armed.is_some() {
            self.running.fetch_sub(1, Ordering::SeqCst);
            panic!("injected worker panic");
        }
    }

    fn leave(&self) {
        self.running.fetch_sub(1, Ordering::SeqCst);
    }

    fn scan(&self, folder: &Path) -> Result<Vec<PathBuf>, Failure> {
        self.enter(Call::Scan(folder.to_path_buf()));
        let result = locked(&self.folders)
            .get(folder)
            .cloned()
            .ok_or(Failure::lasting(FailureCause::NotFound));
        self.leave();
        result
    }

    fn thumbnail(&self, path: &Path, size: u32) -> Result<Vec<u8>, Failure> {
        self.enter(Call::Decode(path.to_path_buf(), size));
        self.leave();
        Ok(bytes(path))
    }

    fn calls(&self) -> Vec<Call> {
        locked(&self.calls).clone()
    }

    fn scans(&self) -> Vec<PathBuf> {
        self.calls()
            .into_iter()
            .filter_map(|call| match call {
                Call::Scan(folder) => Some(folder),
                Call::Decode(..) => None,
            })
            .collect()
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
                None
            }

            fn scan(&self, folder: &Path, _include_subfolders: bool) -> Result<Vec<PathBuf>, Failure> {
                self.0.scan(folder)
            }

            fn thumbnail(&self, path: &Path, size: u32) -> Result<Vec<u8>, Failure> {
                self.0.thumbnail(path, size)
            }
        }

        let native: std::sync::Arc<dyn yaw_shell::native::Native> =
            std::sync::Arc::new(Double($script.clone()));
        native
    }};
}

/// The mock app with the bridge, the native double, the thumbnail state and the open settings
/// window, and the channels of every `thumbnails` and `preview` event's payload.
macro_rules! mock_app {
    ($native:expr) => {{
        let app = tauri::test::mock_builder()
            .invoke_handler(yaw_shell::bridge::handler())
            .build(tauri::generate_context!())
            .expect("the mock app builds");
        app.manage(yaw_shell::bridge::Bridge::new(Path::new(YAW)));
        app.manage($native);
        app.manage(yaw_shell::native::Requests::default());
        app.manage(yaw_shell::thumbnails::Thumbnails::default());
        let (thumbnails_tx, thumbnails_rx) = mpsc::channel::<String>();
        let (previews_tx, previews_rx) = mpsc::channel::<String>();
        // Only record: a listener never takes the thumbnails lock.
        app.listen_any("thumbnails", move |event| {
            let _ = thumbnails_tx.send(event.payload().to_string());
        });
        app.listen_any("preview", move |event| {
            let _ = previews_tx.send(event.payload().to_string());
        });
        yaw_shell::bridge::open(app.handle()).expect("the settings window opens");
        (
            app,
            Events {
                thumbnails: thumbnails_rx,
                previews: previews_rx,
            },
        )
    }};
}

/// The `thumbnails` and `preview` events as normalized JSON.
struct Events {
    thumbnails: Receiver<String>,
    previews: Receiver<String>,
}

impl Events {
    /// The next `thumbnails` event (bounded wait).
    fn thumbnail(&self) -> Json {
        json(
            &self
                .thumbnails
                .recv_timeout(DEADLINE)
                .expect("a thumbnails event"),
        )
    }

    /// The next `preview` event (bounded wait).
    fn preview(&self) -> Json {
        json(&self.previews.recv_timeout(DEADLINE).expect("a preview event"))
    }

    /// The `thumbnails` events already sent, without waiting.
    fn queued_thumbnails(&self) -> Vec<Json> {
        self.thumbnails.try_iter().map(|text| json(&text)).collect()
    }
}

/// A payload's JSON text as parsed and written again, so equal documents compare equal whatever
/// their formatting.
#[derive(Debug, PartialEq, Eq)]
struct Json(String);

fn json(text: &str) -> Json {
    let body = InvokeResponseBody::from(text.to_string())
        .deserialize()
        .map(InvokeBody::Json)
        .expect("JSON");
    let InvokeBody::Json(value) = body else {
        panic!("a JSON payload");
    };
    Json(value.to_string())
}

fn sent(payload: impl tauri::ipc::IpcResponse) -> Json {
    match payload.body() {
        Ok(InvokeResponseBody::Json(text)) => json(&text),
        _ => panic!("a payload serializes to JSON"),
    }
}

// ---------------------------------------------------------------------------------------------
// Snapshots and expected payloads
// ---------------------------------------------------------------------------------------------

fn key(name: &str) -> DisplayKey {
    DisplayKey(name.to_string())
}

fn theme_index(theme: Theme) -> usize {
    match theme {
        Theme::Light => 0,
        Theme::Dark => 1,
    }
}

fn files(folder: &str, names: &[&str]) -> Vec<PathBuf> {
    names
        .iter()
        .map(|name| PathBuf::from(format!("{folder}/{name}")))
        .collect()
}

fn file(folder: &str, name: &str) -> String {
    format!("{folder}/{name}")
}

/// The double's folders: Day a.jpg, b.jpg; HDR aurora.jxr, bloom.jxr, city.jpg; Night c.jpg,
/// d.jpg; DarkOwn d1.jpg, d2.jpg.
fn add_folders(script: &Script) {
    script.folder(DAY, files(DAY, &["a.jpg", "b.jpg"]));
    script.folder(HDR, files(HDR, &["aurora.jxr", "bloom.jxr", "city.jpg"]));
    script.folder(NIGHT, files(NIGHT, &["c.jpg", "d.jpg"]));
    script.folder(DARK_OWN, files(DARK_OWN, &["d1.jpg", "d2.jpg"]));
}

/// A snapshot of the engine with both themes on colors, without listed displays and with HDR.
fn base() -> Snapshot {
    use yaw_shell::runner::{Runner, Update};

    let fakes = Fakes::with(&colors_config());
    let reports: Recorder<Update> = Recorder::new();
    let _runner = Runner::start(
        fakes.factory(),
        yaw_core::engine::Capabilities::default(),
        reports.sink(),
        &at("12:00"),
    );
    let mut snapshot = last_snapshot!(reports);
    snapshot.capabilities.hdr = true;
    snapshot.displays = Vec::new();
    snapshot
}

fn picture(path: &str) -> Current {
    Current::Picture {
        path: PathBuf::from(path),
        fit: Fit::Fill,
        fill: Color::BLACK,
    }
}

fn slides_bg(theme: Theme, folder: &str) -> Background {
    let mut background = Background::defaults(theme);
    background.source = Source::Picture;
    background.mode = Mode::Slideshow;
    background.picture_slideshow.folder = Some(PathBuf::from(folder));
    background
}

/// `snapshot` with `theme`'s column on a picture slideshow of `folder` showing `current`.
fn slides(snapshot: &Snapshot, theme: Theme, folder: &str, current: Current) -> Snapshot {
    let mut changed = snapshot.clone();
    match theme {
        Theme::Light => {
            changed.config.light.background = slides_bg(theme, folder);
            changed.light.current = current;
        }
        Theme::Dark => {
            changed.config.dark.background = slides_bg(theme, folder);
            changed.dark.current = current;
        }
    }
    changed
}

fn listed(name: &str, number: u32, light: Current, dark: Current) -> DisplayView {
    DisplayView {
        key: key(name),
        number,
        name: None,
        connected: true,
        size: Some(DisplaySize {
            width: 1920,
            height: 1080,
        }),
        light: DisplayThemeView {
            current: light,
            pictures: None,
        },
        dark: DisplayThemeView {
            current: dark,
            pictures: None,
        },
    }
}

/// Light: the column on Day showing a.jpg; A follows (a.jpg); B has its own slideshow of HDR showing
/// aurora.jxr.
fn light_lists() -> Snapshot {
    let mut snapshot = slides(&base(), Theme::Light, DAY, picture(&file(DAY, "a.jpg")));
    snapshot.config.displays.insert(
        key("B"),
        DisplaySettings {
            name: None,
            light: Some(DisplayTheme {
                background: slides_bg(Theme::Light, HDR),
            }),
            dark: None,
        },
    );
    let dark = snapshot.dark.current.clone();
    snapshot.displays = vec![
        listed("A", 1, picture(&file(DAY, "a.jpg")), dark.clone()),
        listed("B", 2, picture(&file(HDR, "aurora.jxr")), dark),
    ];
    snapshot
}

/// `light_lists` with Dark the same way: the column on Night showing c.jpg, B's own slideshow of
/// DarkOwn showing d1.jpg.
fn both_lists() -> Snapshot {
    let mut snapshot = slides(&light_lists(), Theme::Dark, NIGHT, picture(&file(NIGHT, "c.jpg")));
    if let Some(entry) = snapshot.config.displays.get_mut(&key("B")) {
        entry.dark = Some(DisplayTheme {
            background: slides_bg(Theme::Dark, DARK_OWN),
        });
    }
    snapshot.displays = vec![
        listed(
            "A",
            1,
            picture(&file(DAY, "a.jpg")),
            picture(&file(NIGHT, "c.jpg")),
        ),
        listed(
            "B",
            2,
            picture(&file(HDR, "aurora.jxr")),
            picture(&file(DARK_OWN, "d1.jpg")),
        ),
    ];
    snapshot
}

/// Light's column on Night only, no listed displays, no current picture.
fn night_only() -> Snapshot {
    slides(&base(), Theme::Light, NIGHT, Current::Nothing)
}

/// The `thumbnails` payload of `theme`'s list item for `folder` in `snapshot`, from the double's
/// files and bytes.
fn folder_event(snapshot: &Snapshot, theme: Theme, folder: &str, scanned: Vec<PathBuf>) -> Json {
    let preview = yaw_core::thumbnails::wanted_lists(snapshot)[theme_index(theme)]
        .iter()
        .find(|preview| preview.folder == Path::new(folder))
        .cloned()
        .unwrap_or_else(|| panic!("{folder} is in the list"));
    let made = yaw_core::thumbnails::pictures(scanned, preview.capabilities)
        .into_iter()
        .map(|path| {
            let image = Some(bytes(&path));
            (path, image)
        })
        .collect();
    sent(yaw_core::thumbnails::payload(&preview, made))
}

/// The `preview` payload of `theme`'s current picture `path`, decoded by the double.
fn preview_event(theme: Theme, path: &str) -> Json {
    let current = yaw_core::thumbnails::CurrentPicture {
        theme,
        path: PathBuf::from(path),
    };
    sent(yaw_core::thumbnails::preview_image(
        &current,
        Some(bytes(Path::new(path))),
    ))
}

// ---------------------------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------------------------

#[test]
fn each_listed_folder_and_current_picture_gets_its_own_event() {
    use yaw_shell::thumbnails::{follow, refresh, window_id};

    let script = Arc::new(Script::default());
    add_folders(&script);
    let (app, events) = mock_app!(native!(script));
    let snapshot = light_lists();

    follow(app.handle(), &snapshot);
    refresh(app.handle(), window_id(app.handle()));
    assert_eq!(
        events.thumbnail(),
        folder_event(&snapshot, Theme::Light, DAY, files(DAY, &["a.jpg", "b.jpg"])),
        "the column's folder first"
    );
    assert_eq!(
        events.thumbnail(),
        folder_event(
            &snapshot,
            Theme::Light,
            HDR,
            files(HDR, &["aurora.jxr", "bloom.jxr", "city.jpg"])
        ),
        "then B's own folder"
    );
    assert_eq!(events.preview(), preview_event(Theme::Light, &file(DAY, "a.jpg")));
    assert_eq!(
        events.preview(),
        preview_event(Theme::Light, &file(HDR, "aurora.jxr"))
    );
    assert_eq!(
        script.scans(),
        vec![PathBuf::from(DAY), PathBuf::from(HDR)],
        "scanned in list order"
    );
}

#[test]
fn a_newer_demand_cancels_the_rest_of_a_running_list() {
    use yaw_shell::thumbnails::{follow, refresh, window_id};

    // (a) The first scan is in progress.
    let script = Arc::new(Script::default());
    add_folders(&script);
    let (release, entered) = script.gate(Call::Scan(PathBuf::from(DAY)));
    let (app, events) = mock_app!(native!(script));
    follow(app.handle(), &light_lists());
    refresh(app.handle(), window_id(app.handle()));
    entered.recv_timeout(DEADLINE).expect("Day is being scanned");
    let newer = night_only();
    follow(app.handle(), &newer);
    release.send(()).expect("the scan waits");
    assert_eq!(
        events.thumbnail(),
        folder_event(&newer, Theme::Light, NIGHT, files(NIGHT, &["c.jpg", "d.jpg"])),
        "(a) only the newer demand publishes"
    );
    assert!(events.queued_thumbnails().is_empty(), "(a) no Day event");
    assert!(
        !script.scans().contains(&PathBuf::from(HDR)),
        "(a) HDR is never scanned"
    );

    // (b) The first decode of Day's item is in progress.
    let script = Arc::new(Script::default());
    add_folders(&script);
    let (release, entered) = script.gate(Call::Decode(PathBuf::from(file(DAY, "a.jpg")), SIZE));
    let (app, events) = mock_app!(native!(script));
    follow(app.handle(), &light_lists());
    refresh(app.handle(), window_id(app.handle()));
    entered
        .recv_timeout(DEADLINE)
        .expect("Day's a.jpg is being decoded");
    follow(app.handle(), &newer);
    release.send(()).expect("the decode waits");
    assert_eq!(
        events.thumbnail(),
        folder_event(&newer, Theme::Light, NIGHT, files(NIGHT, &["c.jpg", "d.jpg"])),
        "(b) only the newer demand publishes"
    );
    assert!(events.queued_thumbnails().is_empty(), "(b) no Day event");
    assert!(
        !script
            .calls()
            .contains(&Call::Decode(PathBuf::from(file(DAY, "b.jpg")), SIZE)),
        "(b) no further decode"
    );
    assert!(
        !script.scans().contains(&PathBuf::from(HDR)),
        "(b) HDR is never scanned"
    );
}

#[test]
fn closing_the_window_invalidates_a_running_list() {
    use yaw_shell::thumbnails::{closed, follow, refresh, window_id};

    let script = Arc::new(Script::default());
    add_folders(&script);
    let (release, entered) = script.gate(Call::Scan(PathBuf::from(DAY)));
    let (app, events) = mock_app!(native!(script));
    follow(app.handle(), &light_lists());
    let old_id = window_id(app.handle());
    refresh(app.handle(), old_id);
    entered.recv_timeout(DEADLINE).expect("Day is being scanned");

    closed(app.handle());
    release.send(()).expect("the scan waits");

    // Fence: the next lifetime's job on the same slot.
    let fence = night_only();
    follow(app.handle(), &fence);
    let new_id = window_id(app.handle());
    assert_ne!(new_id, old_id, "a new lifetime");
    refresh(app.handle(), new_id);
    assert_eq!(
        events.thumbnail(),
        folder_event(&fence, Theme::Light, NIGHT, files(NIGHT, &["c.jpg", "d.jpg"])),
        "the closed lifetime's list published nothing"
    );
    assert!(events.queued_thumbnails().is_empty());
    assert!(
        !script.scans().contains(&PathBuf::from(HDR)),
        "HDR is never scanned"
    );
}

#[test]
fn a_panic_in_a_list_job_publishes_nothing_more_and_frees_the_slot() {
    use yaw_shell::thumbnails::{follow, refresh, window_id};

    let script = Arc::new(Script::default());
    add_folders(&script);
    script.panic_at(Call::Scan(PathBuf::from(HDR)));
    let (app, events) = mock_app!(native!(script));
    let snapshot = light_lists();
    follow(app.handle(), &snapshot);
    refresh(app.handle(), window_id(app.handle()));
    assert_eq!(
        events.thumbnail(),
        folder_event(&snapshot, Theme::Light, DAY, files(DAY, &["a.jpg", "b.jpg"])),
        "Day's event, before the panic"
    );

    // A later demand on the same slot is served.
    let later = night_only();
    follow(app.handle(), &later);
    assert_eq!(
        events.thumbnail(),
        folder_event(&later, Theme::Light, NIGHT, files(NIGHT, &["c.jpg", "d.jpg"])),
        "the slot is free again"
    );
    assert!(events.queued_thumbnails().is_empty(), "nothing of HDR");
    assert_eq!(
        script
            .scans()
            .iter()
            .filter(|folder| folder.as_path() == Path::new(HDR))
            .count(),
        1,
        "HDR's scan panicked once"
    );
}

#[test]
fn at_most_four_workers_run_with_lists() {
    use yaw_shell::thumbnails::{follow, refresh, window_id};

    let script = Arc::new(Script::default());
    add_folders(&script);
    let first = [
        Call::Scan(PathBuf::from(DAY)),
        Call::Scan(PathBuf::from(NIGHT)),
        Call::Decode(PathBuf::from(file(DAY, "a.jpg")), PREVIEW_SIZE),
        Call::Decode(PathBuf::from(file(NIGHT, "c.jpg")), PREVIEW_SIZE),
    ];
    let gates: Vec<(Sender<()>, Receiver<Call>)> =
        first.iter().map(|call| script.gate(call.clone())).collect();
    let (app, events) = mock_app!(native!(script));
    follow(app.handle(), &both_lists());
    refresh(app.handle(), window_id(app.handle()));

    for (_, entered) in &gates {
        entered.recv_timeout(DEADLINE).expect("a first item is running");
    }
    assert_eq!(script.running.load(Ordering::SeqCst), 4, "four calls at once");
    assert_eq!(script.calls().len(), 4, "no fifth call while the four wait");

    for (release, _) in &gates {
        release.send(()).expect("the call waits");
    }
    for _ in 0..4 {
        events.thumbnail();
        events.preview();
    }
    assert_eq!(
        script.most_running.load(Ordering::SeqCst),
        4,
        "never more than four calls at once"
    );
}

#[test]
fn without_displays_each_list_holds_the_column_only() {
    use yaw_shell::thumbnails::{follow, refresh, window_id};

    let script = Arc::new(Script::default());
    add_folders(&script);
    let (app, events) = mock_app!(native!(script));
    let snapshot = slides(&base(), Theme::Light, DAY, Current::Nothing);
    assert!(snapshot.displays.is_empty());

    follow(app.handle(), &snapshot);
    refresh(app.handle(), window_id(app.handle()));
    let preview = yaw_core::thumbnails::wanted(&snapshot)[0]
        .clone()
        .expect("Light wants a preview");
    let made = yaw_core::thumbnails::pictures(files(DAY, &["a.jpg", "b.jpg"]), preview.capabilities)
        .into_iter()
        .map(|path| {
            let image = Some(bytes(&path));
            (path, image)
        })
        .collect();
    assert_eq!(
        events.thumbnail(),
        sent(yaw_core::thumbnails::payload(&preview, made)),
        "the single Light event"
    );

    // Fence: the slot's next job.
    let fence = night_only();
    follow(app.handle(), &fence);
    assert_eq!(
        events.thumbnail(),
        folder_event(&fence, Theme::Light, NIGHT, files(NIGHT, &["c.jpg", "d.jpg"]))
    );
    assert!(events.queued_thumbnails().is_empty(), "one event per demand");
    assert_eq!(script.scans(), vec![PathBuf::from(DAY), PathBuf::from(NIGHT)]);
}
