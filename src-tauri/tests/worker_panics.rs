#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(windows)]

//! A panic in a thumbnail worker's job (DESIGN.md §4.3 Thumbnails, §4.5): the panic ends only that
//! job. It publishes nothing, makes no further native call and is not retried; its payload is
//! forgotten; and the worker goes on with its slot's next job, so every slot (folder preview and
//! current picture, Light and Dark) serves the next demand or refresh, and a job queued while the
//! panicking job ran is served without another request.
//!
//! Tauri's mock runtime with YAW's real configuration and an open settings window; the `thumbnails`
//! and `preview` events are collected by listeners that only forward them to channels. The native
//! side is a scripted double: it records every call, and an armed call reports that it was entered
//! (so the failing job has started before the next demand) and then panics once. A successful event
//! on the same slot is the fence after which the recorded calls and the queued events are checked.
//! Paths and bytes are synthetic.

#[macro_use]
mod support;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard};

use support::*;
use tauri::ipc::{InvokeBody, InvokeResponseBody};
use tauri::{Listener, Manager};
use yaw_core::appearance::{Color, Fit, Theme};
use yaw_core::config::{Mode, Source};
use yaw_core::contract::{Current, Snapshot};
use yaw_core::interfaces::{Failure, FailureCause};

const YAW: &str = "C:/Synthetic/Yaw";
const PREVIEW_SIZE: u32 = 416;
const FOLDER_SIZE: u32 = 128;

// ---------------------------------------------------------------------------------------------
// The native double's script
// ---------------------------------------------------------------------------------------------

/// One native call of the workers.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Call {
    Scan(PathBuf),
    Thumbnail(PathBuf, u32),
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

/// A panic payload that counts its drops; dropping it never panics.
struct Counted(Arc<AtomicU32>);

impl Drop for Counted {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

/// What an armed call panics with.
enum Throw {
    Message,
    Counted(Arc<AtomicU32>),
}

/// An armed call: what it throws, where it reports that it was entered, and the release it waits
/// for before it panics (if any).
type Armed = (Call, Throw, Sender<Call>, Option<Receiver<()>>);

/// Scan results per folder, one-shot armed panics and the record of every call.
#[derive(Default)]
struct Script {
    folders: Mutex<BTreeMap<PathBuf, Vec<PathBuf>>>,
    armed: Mutex<Vec<Armed>>,
    calls: Mutex<Vec<Call>>,
}

/// The double's decoded bytes for `path` at `size`.
fn bytes(path: &Path, size: u32) -> Vec<u8> {
    format!("{}@{size}", path.display()).into_bytes()
}

impl Script {
    fn folder(&self, folder: &str, files: Vec<PathBuf>) {
        locked(&self.folders).insert(PathBuf::from(folder), files);
    }

    /// The next `call` reports itself on the returned receiver, then panics with a message.
    fn panic_at(&self, call: Call) -> Receiver<Call> {
        self.arm(call, Throw::Message, None)
    }

    /// As `panic_at`, with a payload that counts its drops into `drops`.
    fn panic_counted_at(&self, call: Call, drops: Arc<AtomicU32>) -> Receiver<Call> {
        self.arm(call, Throw::Counted(drops), None)
    }

    /// As `panic_at`, but after reporting the call waits until the returned sender sends (or is
    /// dropped, or the deadline passes), then panics.
    fn panic_after_release(&self, call: Call) -> (Sender<()>, Receiver<Call>) {
        let (release_tx, release_rx) = mpsc::channel();
        let entered = self.arm(call, Throw::Message, Some(release_rx));
        (release_tx, entered)
    }

    fn arm(&self, call: Call, throw: Throw, release: Option<Receiver<()>>) -> Receiver<Call> {
        let (entered_tx, entered_rx) = mpsc::channel();
        locked(&self.armed).push((call, throw, entered_tx, release));
        entered_rx
    }

    /// Records `call`; if it is armed, disarms it, reports it, waits for its release and panics.
    fn pass(&self, call: Call) {
        locked(&self.calls).push(call.clone());
        let armed = {
            let mut armed = locked(&self.armed);
            armed
                .iter()
                .position(|(armed, _, _, _)| *armed == call)
                .map(|index| armed.remove(index))
        };
        if let Some((_, throw, entered, release)) = armed {
            let _ = entered.send(call);
            if let Some(release) = release {
                let _ = release.recv_timeout(DEADLINE);
            }
            match throw {
                Throw::Message => panic!("injected worker panic"),
                Throw::Counted(drops) => std::panic::panic_any(Counted(drops)),
            }
        }
    }

    fn scan(&self, folder: &Path) -> Result<Vec<PathBuf>, Failure> {
        self.pass(Call::Scan(folder.to_path_buf()));
        locked(&self.folders)
            .get(folder)
            .cloned()
            .ok_or(Failure::lasting(FailureCause::NotFound))
    }

    fn thumbnail(&self, path: &Path, size: u32) -> Result<Vec<u8>, Failure> {
        self.pass(Call::Thumbnail(path.to_path_buf(), size));
        Ok(bytes(path, size))
    }

    fn calls(&self) -> Vec<Call> {
        locked(&self.calls).clone()
    }
}

// ---------------------------------------------------------------------------------------------
// The double and the mock app (they name the shell crate, so they are macros used inside tests)
// ---------------------------------------------------------------------------------------------

/// The `Native` double over a script; only `scan` and `thumbnail` do anything.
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

/// The mock app with the bridge, the native double, the requests and the workers managed, its
/// settings window open, and the `preview` and `thumbnails` events forwarded to channels.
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
        let (preview_tx, preview_rx) = mpsc::channel::<String>();
        let (thumbnails_tx, thumbnails_rx) = mpsc::channel::<String>();
        app.listen_any("preview", move |event| {
            let _ = preview_tx.send(event.payload().to_string());
        });
        app.listen_any("thumbnails", move |event| {
            let _ = thumbnails_tx.send(event.payload().to_string());
        });
        yaw_shell::bridge::open(app.handle()).expect("the settings window opens");
        (
            app,
            Events(preview_rx, "a preview event"),
            Events(thumbnails_rx, "a thumbnails event"),
        )
    }};
}

// ---------------------------------------------------------------------------------------------
// Events, payloads and snapshots
// ---------------------------------------------------------------------------------------------

/// One event channel and what a missed receive says.
struct Events(Receiver<String>, &'static str);

impl Events {
    fn next(&self) -> Json {
        json(&self.0.recv_timeout(DEADLINE).expect(self.1))
    }

    fn queued(&self) -> Vec<Json> {
        self.0.try_iter().map(|text| json(&text)).collect()
    }
}

/// A parsed payload: its theme (for sorting) and its normalized JSON text.
#[derive(Debug, PartialEq, Eq)]
struct Json {
    theme: String,
    text: String,
}

fn json(text: &str) -> Json {
    let body = InvokeResponseBody::from(text.to_string())
        .deserialize()
        .map(InvokeBody::Json)
        .expect("JSON");
    let InvokeBody::Json(value) = body else {
        panic!("a JSON payload");
    };
    Json {
        theme: value
            .get("theme")
            .and_then(|theme| theme.as_str())
            .unwrap_or("")
            .to_string(),
        text: value.to_string(),
    }
}

/// Events of different slots, whose order is unspecified, sorted by theme.
fn sorted(mut events: Vec<Json>) -> Vec<Json> {
    events.sort_by(|a, b| a.theme.cmp(&b.theme));
    events
}

fn theme_index(theme: Theme) -> usize {
    match theme {
        Theme::Light => 0,
        Theme::Dark => 1,
    }
}

/// The `thumbnails` payload the core makes for `theme`'s folder preview in `snapshot` from these
/// scanned files, every picture decoded by the double.
fn folder_payload(snapshot: &Snapshot, theme: Theme, scanned: Vec<PathBuf>) -> Json {
    let preview = yaw_core::thumbnails::wanted(snapshot)[theme_index(theme)]
        .clone()
        .expect("the theme wants a preview");
    let made = yaw_core::thumbnails::pictures(scanned, preview.capabilities)
        .into_iter()
        .map(|path| {
            let image = Some(bytes(&path, FOLDER_SIZE));
            (path, image)
        })
        .collect();
    match tauri::ipc::IpcResponse::body(yaw_core::thumbnails::payload(&preview, made)) {
        Ok(InvokeResponseBody::Json(text)) => json(&text),
        _ => panic!("a payload serializes to JSON"),
    }
}

/// The `preview` payload of `theme`'s current picture `path`, decoded at the preview size.
fn decoded(theme: &str, path: &str) -> Json {
    let url = yaw_core::thumbnails::data_url(&bytes(Path::new(path), PREVIEW_SIZE));
    json(&format!(
        "{{\"theme\":\"{theme}\",\"path\":\"{path}\",\"image\":\"{url}\"}}"
    ))
}

fn files(folder: &str, names: &[&str]) -> Vec<PathBuf> {
    names
        .iter()
        .map(|name| PathBuf::from(format!("{folder}/{name}")))
        .collect()
}

fn folder_call(folder: &str, name: &str) -> Call {
    Call::Thumbnail(PathBuf::from(format!("{folder}/{name}")), FOLDER_SIZE)
}

fn preview_call(path: &str) -> Call {
    Call::Thumbnail(PathBuf::from(path), PREVIEW_SIZE)
}

/// The snapshot of a fresh engine on colors.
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
    last_snapshot!(reports)
}

fn picture(path: &str) -> Current {
    Current::Picture {
        path: PathBuf::from(path),
        fit: Fit::Fill,
        fill: Color::BLACK,
    }
}

/// `snapshot` with `theme` configured as a slideshow of `folder`; its displayed current value is
/// left as it is (a color), so only the folder slot has work.
fn slides(snapshot: &Snapshot, theme: Theme, folder: &str) -> Snapshot {
    let mut changed = snapshot.clone();
    let background = match theme {
        Theme::Light => &mut changed.config.light.background,
        Theme::Dark => &mut changed.config.dark.background,
    };
    background.source = Source::Picture;
    background.mode = Mode::Slideshow;
    background.picture_slideshow.folder = Some(PathBuf::from(folder));
    changed
}

/// `snapshot` with `theme` showing the single picture `path`.
fn single(snapshot: &Snapshot, theme: Theme, path: &str) -> Snapshot {
    let mut changed = snapshot.clone();
    let (background, view) = match theme {
        Theme::Light => (&mut changed.config.light.background, &mut changed.light),
        Theme::Dark => (&mut changed.config.dark.background, &mut changed.dark),
    };
    background.source = Source::Picture;
    background.mode = Mode::Single;
    background.picture.path = Some(PathBuf::from(path));
    view.current = picture(path);
    view.pictures = None;
    changed
}

/// `snapshot` with `theme` running a slideshow of `folder` whose current picture is `current`.
fn slideshow(snapshot: &Snapshot, theme: Theme, folder: &str, current: &str) -> Snapshot {
    let mut changed = snapshot.clone();
    let (background, view) = match theme {
        Theme::Light => (&mut changed.config.light.background, &mut changed.light),
        Theme::Dark => (&mut changed.config.dark.background, &mut changed.dark),
    };
    background.source = Source::Picture;
    background.mode = Mode::Slideshow;
    background.picture_slideshow.folder = Some(PathBuf::from(folder));
    view.current = picture(current);
    changed
}

// ---------------------------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------------------------

/// A folder job panics mid-decode: it publishes nothing and decodes no further picture, and the
/// folder slot takes the next demand without another refresh.
#[test]
fn a_panicking_folder_job_frees_its_slot() {
    use yaw_shell::thumbnails::{follow, refresh, window_id};

    let script = Arc::new(Script::default());
    let a = "C:/Synthetic/A";
    let b = "C:/Synthetic/B";
    script.folder(a, files(a, &["1.jpg", "2.jpg", "3.jpg"]));
    script.folder(b, files(b, &["1.jpg", "2.jpg"]));
    let (app, _previews, thumbnails) = mock_app!(native!(script));

    // A's second picture panics while it is being decoded.
    let entered = script.panic_at(folder_call(a, "2.jpg"));
    let first = slides(&base(), Theme::Light, a);
    follow(app.handle(), &first);
    refresh(app.handle(), window_id(app.handle()));
    entered
        .recv_timeout(DEADLINE)
        .expect("A's second picture is being decoded");

    let second = slides(&first, Theme::Light, b);
    follow(app.handle(), &second);
    assert_eq!(
        thumbnails.next(),
        folder_payload(&second, Theme::Light, files(b, &["1.jpg", "2.jpg"])),
        "the slot takes the next job"
    );
    assert!(thumbnails.queued().is_empty(), "A's job published nothing");
    assert_eq!(
        script.calls(),
        vec![
            Call::Scan(PathBuf::from(a)),
            folder_call(a, "1.jpg"),
            folder_call(a, "2.jpg"),
            Call::Scan(PathBuf::from(b)),
            folder_call(b, "1.jpg"),
            folder_call(b, "2.jpg"),
        ],
        "A's job made no call after its panic and was not retried"
    );
}

/// A current-picture job panics: it publishes nothing, and the slot takes the next demand.
#[test]
fn a_panicking_preview_job_frees_its_slot() {
    use yaw_shell::thumbnails::{follow, refresh, window_id};

    let script = Arc::new(Script::default());
    let p1 = "C:/Synthetic/Single/p1.jpg";
    let p2 = "C:/Synthetic/Single/p2.jpg";
    let (app, previews, _thumbnails) = mock_app!(native!(script));

    let entered = script.panic_at(preview_call(p1));
    let first = single(&base(), Theme::Dark, p1);
    follow(app.handle(), &first);
    refresh(app.handle(), window_id(app.handle()));
    entered
        .recv_timeout(DEADLINE)
        .expect("p1 is being decoded at 416");

    follow(app.handle(), &single(&first, Theme::Dark, p2));
    assert_eq!(
        previews.next(),
        decoded("dark", p2),
        "the slot takes the next job"
    );
    assert!(previews.queued().is_empty(), "p1's job published nothing");
    assert_eq!(
        script.calls(),
        vec![preview_call(p1), preview_call(p2)],
        "p1's job was not retried"
    );
}

/// All four slots panic at once; a refresh of the same demand is served by each.
#[test]
fn every_slot_recovers_from_a_panic() {
    use yaw_shell::thumbnails::{follow, refresh, window_id};

    let script = Arc::new(Script::default());
    let light = "C:/Synthetic/Day";
    let dark = "C:/Synthetic/Night";
    let light_now = "C:/Synthetic/Day/d1.jpg";
    let dark_now = "C:/Synthetic/Night/n1.jpg";
    script.folder(light, files(light, &["d1.jpg", "d2.jpg"]));
    script.folder(dark, files(dark, &["n1.jpg", "n2.jpg"]));
    let (app, previews, thumbnails) = mock_app!(native!(script));

    let entered = [
        script.panic_at(Call::Scan(PathBuf::from(light))),
        script.panic_at(Call::Scan(PathBuf::from(dark))),
        script.panic_at(preview_call(light_now)),
        script.panic_at(preview_call(dark_now)),
    ];
    let both = slideshow(
        &slideshow(&base(), Theme::Light, light, light_now),
        Theme::Dark,
        dark,
        dark_now,
    );
    follow(app.handle(), &both);
    let id = window_id(app.handle());
    refresh(app.handle(), id);
    for each in &entered {
        each.recv_timeout(DEADLINE).expect("each slot's job is running");
    }

    refresh(app.handle(), id);
    assert_eq!(
        sorted(vec![thumbnails.next(), thumbnails.next()]),
        vec![
            folder_payload(&both, Theme::Dark, files(dark, &["n1.jpg", "n2.jpg"])),
            folder_payload(&both, Theme::Light, files(light, &["d1.jpg", "d2.jpg"])),
        ],
        "both folder slots take the next job"
    );
    assert_eq!(
        sorted(vec![previews.next(), previews.next()]),
        vec![decoded("dark", dark_now), decoded("light", light_now)],
        "both current-picture slots take the next job"
    );
    assert!(
        thumbnails.queued().is_empty(),
        "the failed folder jobs published nothing"
    );
    assert!(
        previews.queued().is_empty(),
        "the failed current-picture jobs published nothing"
    );
}

/// A job queued while the panicking job runs is served by the same worker, with no further request.
#[test]
fn a_job_queued_behind_a_panicking_job_is_served() {
    use yaw_shell::thumbnails::{follow, refresh, window_id};

    let script = Arc::new(Script::default());
    let q1 = "C:/Synthetic/Single/q1.jpg";
    let q2 = "C:/Synthetic/Single/q2.jpg";
    let (app, previews, _thumbnails) = mock_app!(native!(script));

    let (release, entered) = script.panic_after_release(preview_call(q1));
    let first = single(&base(), Theme::Light, q1);
    follow(app.handle(), &first);
    refresh(app.handle(), window_id(app.handle()));
    entered
        .recv_timeout(DEADLINE)
        .expect("q1 is being decoded at 416");

    // The next current picture is queued while q1's decode still runs; then that decode panics.
    follow(app.handle(), &single(&first, Theme::Light, q2));
    release.send(()).expect("the decode waits");
    assert_eq!(previews.next(), decoded("light", q2), "the queued job is served");
    assert!(previews.queued().is_empty(), "q1's job published nothing");
    assert_eq!(
        script.calls(),
        vec![preview_call(q1), preview_call(q2)],
        "q1's job was not retried"
    );
}

/// The caught payload is forgotten, never dropped (DESIGN.md §4.5).
#[test]
fn a_caught_panic_payload_is_forgotten() {
    use yaw_shell::thumbnails::{follow, refresh, window_id};

    let script = Arc::new(Script::default());
    let c1 = "C:/Synthetic/Single/c1.jpg";
    let c2 = "C:/Synthetic/Single/c2.jpg";
    let drops = Arc::new(AtomicU32::new(0));
    let (app, previews, _thumbnails) = mock_app!(native!(script));

    let entered = script.panic_counted_at(preview_call(c1), drops.clone());
    let first = single(&base(), Theme::Light, c1);
    follow(app.handle(), &first);
    refresh(app.handle(), window_id(app.handle()));
    entered
        .recv_timeout(DEADLINE)
        .expect("c1 is being decoded at 416");

    follow(app.handle(), &single(&first, Theme::Light, c2));
    assert_eq!(
        previews.next(),
        decoded("light", c2),
        "the slot takes the next job"
    );
    assert!(previews.queued().is_empty(), "c1's job published nothing");
    assert_eq!(
        script.calls(),
        vec![preview_call(c1), preview_call(c2)],
        "c1's job was not retried"
    );
    assert_eq!(drops.load(Ordering::SeqCst), 0, "the payload was forgotten");
}
