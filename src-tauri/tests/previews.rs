#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(windows)]

//! The current-picture preview images (DESIGN.md §4.3 Thumbnails, §9.2): each theme whose snapshot
//! shows a picture, single or at any slideshow position, gets one `preview` event per new current
//! picture, decoded at 416 pixels, and only for the open settings window's authorized lifetime
//! (`refresh` with the window id captured at its getSnapshot). Invalidated jobs (a newer current
//! picture, a closed window, Stopped) publish nothing. A failed decode gives a null image. A
//! blocked folder scan never delays it: each theme has its own current-picture worker.
//!
//! Tauri's mock runtime with YAW's real configuration, as in thumbnails.rs; the `preview` and
//! `thumbnails` events are collected by listeners that only forward them to channels. The native
//! side is a scripted double whose chosen calls wait at channel gates a failing test releases by
//! dropping them; a decoded image is the picture's path and the size used. That nothing happened
//! is shown with a later job on the same theme, whose single worker runs jobs in order. Expected
//! payloads are written as JSON text, so this file builds before the core's preview API exists.
//! Paths and bytes are synthetic.

#[macro_use]
mod support;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard};

use support::*;
use tauri::ipc::{InvokeBody, InvokeResponseBody};
use tauri::{Listener, Manager};
use yaw_core::appearance::{Color, Fit, Theme};
use yaw_core::config::{Interval, Mode, Source, TimeOfDay};
use yaw_core::contract::{Current, Snapshot};
use yaw_core::interfaces::{Failure, FailureCause};

const YAW: &str = "C:/Synthetic/Yaw";

/// `yaw_core::thumbnails::PREVIEW_SIZE`, pinned by the core's test; a literal so this file builds
/// before it exists.
const PREVIEW_SIZE: u32 = 416;

/// `yaw_core::thumbnails::SIZE`: the folder thumbnails' edge.
const FOLDER_SIZE: u32 = 128;

// ---------------------------------------------------------------------------------------------
// The native double's script (std and the core only; the trait is implemented by `native!`)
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

/// A gated call: the release it waits for and where it reports that it was entered.
type CallGate = (Call, Receiver<()>, Sender<Call>);

/// Scan results per folder, failing pictures, call gates (the next matching call only) and the
/// record of every call.
#[derive(Default)]
struct Script {
    folders: Mutex<BTreeMap<PathBuf, Vec<PathBuf>>>,
    failing: Mutex<Vec<PathBuf>>,
    gates: Mutex<Vec<CallGate>>,
    calls: Mutex<Vec<Call>>,
}

/// The bytes the double returns for a picture decoded at `size`: its path and the size, so every
/// image is distinct and shows the size used.
fn bytes(path: &str, size: u32) -> Vec<u8> {
    format!("{path}@{size}").into_bytes()
}

impl Script {
    /// Every scan of `folder` finds these files.
    fn folder(&self, folder: &str, files: Vec<PathBuf>) {
        locked(&self.folders).insert(PathBuf::from(folder), files);
    }

    fn fail_thumbnail(&self, path: &str) {
        locked(&self.failing).push(PathBuf::from(path));
    }

    /// The next `call` reports itself on the returned receiver and waits until the returned sender
    /// sends (or is dropped).
    fn gate(&self, call: Call) -> (Sender<()>, Receiver<Call>) {
        let (release_tx, release_rx) = mpsc::channel();
        let (entered_tx, entered_rx) = mpsc::channel();
        locked(&self.gates).push((call, release_rx, entered_tx));
        (release_tx, entered_rx)
    }

    fn pass(&self, call: Call) {
        locked(&self.calls).push(call.clone());
        let gate = {
            let mut gates = locked(&self.gates);
            gates
                .iter()
                .position(|(gated, _, _)| *gated == call)
                .map(|index| gates.remove(index))
        };
        if let Some((_, release, entered)) = gate {
            let _ = entered.send(call);
            let _ = release.recv_timeout(DEADLINE);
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
        if locked(&self.failing).iter().any(|failing| failing == path) {
            Err(Failure::lasting(FailureCause::Unsupported))
        } else {
            Ok(format!("{}@{size}", path.display()).into_bytes())
        }
    }

    fn calls(&self) -> Vec<Call> {
        locked(&self.calls).clone()
    }

    fn scans(&self) -> Vec<PathBuf> {
        self.calls()
            .into_iter()
            .filter_map(|call| match call {
                Call::Scan(folder) => Some(folder),
                Call::Thumbnail(..) => None,
            })
            .collect()
    }

    /// The paths decoded at `size`, in call order.
    fn decodes(&self, size: u32) -> Vec<PathBuf> {
        self.calls()
            .into_iter()
            .filter_map(|call| match call {
                Call::Thumbnail(path, used) if used == size => Some(path),
                _ => None,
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

/// The mock app with the bridge, the native double and the thumbnail state, and the channels of
/// every `preview` and `thumbnails` event's payload. `open: true` opens the settings window.
macro_rules! mock_app {
    ($native:expr, open: $open:expr) => {{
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
        // Only record: a listener never takes the thumbnails lock.
        app.listen_any("preview", move |event| {
            let _ = preview_tx.send(event.payload().to_string());
        });
        app.listen_any("thumbnails", move |event| {
            let _ = thumbnails_tx.send(event.payload().to_string());
        });
        if $open {
            yaw_shell::bridge::open(app.handle()).expect("the settings window opens");
        }
        (
            app,
            Events(preview_rx, "a preview event"),
            Events(thumbnails_rx, "a thumbnails event"),
        )
    }};
}

/// The events of one name as JSON values, with the message a missing one fails with.
struct Events(Receiver<String>, &'static str);

impl Events {
    /// The next event (bounded wait).
    fn next(&self) -> Json {
        json(&self.0.recv_timeout(DEADLINE).expect(self.1))
    }

    /// The events already sent, without waiting.
    fn queued(&self) -> Vec<Json> {
        self.0.try_iter().map(|text| json(&text)).collect()
    }
}

/// A payload: its theme and its JSON text as parsed and written again, so equal documents compare
/// equal whatever their formatting.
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

/// The `preview` payload of `theme`'s current picture `path` with these image bytes (None: no
/// image). The synthetic paths and the base64 alphabet need no JSON escaping.
fn expected(theme: &str, path: &str, image: Option<Vec<u8>>) -> Json {
    let image = image.map_or_else(
        || String::from("null"),
        |bytes| format!("\"{}\"", yaw_core::thumbnails::data_url(&bytes)),
    );
    json(&format!(
        "{{\"theme\":\"{theme}\",\"path\":\"{path}\",\"image\":{image}}}"
    ))
}

/// A preview event of `theme`'s current picture `path`, decoded at the preview size.
fn decoded(theme: &str, path: &str) -> Json {
    expected(theme, path, Some(bytes(path, PREVIEW_SIZE)))
}

fn sorted(mut events: Vec<Json>) -> Vec<Json> {
    events.sort_by(|a, b| a.theme.cmp(&b.theme));
    events
}

fn paths(names: &[&str]) -> Vec<PathBuf> {
    names.iter().map(PathBuf::from).collect()
}

fn files(folder: &str, names: &[&str]) -> Vec<PathBuf> {
    names
        .iter()
        .map(|name| PathBuf::from(format!("{folder}/{name}")))
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Snapshots
// ---------------------------------------------------------------------------------------------

/// A snapshot of the engine with both themes on colors.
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

/// `snapshot` with `theme` on a single picture at `path`, which it shows.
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

/// `snapshot` with `theme` on a picture slideshow of `folder`, showing `current`.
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

/// `snapshot` with `theme` on a single color, which it shows.
fn color(snapshot: &Snapshot, theme: Theme) -> Snapshot {
    let mut changed = snapshot.clone();
    let (background, view) = match theme {
        Theme::Light => (&mut changed.config.light.background, &mut changed.light),
        Theme::Dark => (&mut changed.config.dark.background, &mut changed.dark),
    };
    background.source = Source::Color;
    background.mode = Mode::Single;
    view.current = Current::Color { value: Color::WHITE };
    changed
}

/// `snapshot` with `theme` on a single picture with no path, showing nothing.
fn nothing(snapshot: &Snapshot, theme: Theme) -> Snapshot {
    let mut changed = snapshot.clone();
    let (background, view) = match theme {
        Theme::Light => (&mut changed.config.light.background, &mut changed.light),
        Theme::Dark => (&mut changed.config.dark.background, &mut changed.dark),
    };
    background.source = Source::Picture;
    background.mode = Mode::Single;
    background.picture.path = None;
    view.current = Current::Nothing;
    changed
}

// ---------------------------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------------------------

#[test]
fn refresh_emits_each_themes_current_picture_image() {
    use yaw_shell::bridge::open;
    use yaw_shell::thumbnails::{follow, refresh, window_id};

    let script = Arc::new(Script::default());
    let one = "C:/Synthetic/Single/one.jpg";
    let night = "C:/Synthetic/Night";
    let ninth = "C:/Synthetic/Night/p9.jpg";
    let names = [
        "p1.jpg", "p2.jpg", "p3.jpg", "p4.jpg", "p5.jpg", "p6.jpg", "p7.jpg", "p8.jpg", "p9.jpg",
    ];
    script.folder(night, files(night, &names));
    let (app, previews, thumbnails) = mock_app!(native!(script), open: false);
    let both = slideshow(&single(&base(), Theme::Light, one), Theme::Dark, night, ninth);

    // Closed, then open but not asked: reports decode nothing.
    follow(app.handle(), &both);
    open(app.handle()).expect("the settings window opens");
    follow(app.handle(), &both);
    assert!(
        script.decodes(PREVIEW_SIZE).is_empty(),
        "nothing before an authorized refresh"
    );

    refresh(app.handle(), window_id(app.handle()));
    let found = sorted(vec![previews.next(), previews.next()]);
    assert_eq!(
        found,
        vec![decoded("dark", ninth), decoded("light", one)],
        "one preview image per theme, a slideshow picture past the first six included"
    );
    let mut decodes = script.decodes(PREVIEW_SIZE);
    decodes.sort();
    assert_eq!(decodes, paths(&[ninth, one]), "decoded once each, at 416");

    // The folder preview still comes, decoded at the folder size.
    assert_eq!(thumbnails.next().theme, "dark", "Dark's folder preview");
    assert_eq!(
        script.decodes(FOLDER_SIZE),
        files(night, &names[..6]),
        "the folder's first six, at 128"
    );
}

#[test]
fn only_a_new_current_picture_is_decoded_again() {
    use yaw_shell::thumbnails::{follow, refresh, window_id};

    let script = Arc::new(Script::default());
    let a = "C:/Synthetic/A";
    let p1 = "C:/Synthetic/A/p1.jpg";
    let p2 = "C:/Synthetic/A/p2.jpg";
    script.folder(a, files(a, &["p1.jpg", "p2.jpg", "p3.jpg"]));
    let (app, previews, thumbnails) = mock_app!(native!(script), open: true);

    let first = slideshow(&base(), Theme::Light, a, p1);
    follow(app.handle(), &first);
    refresh(app.handle(), window_id(app.handle()));
    assert_eq!(previews.next(), decoded("light", p1), "the first picture");
    assert_eq!(thumbnails.next().theme, "light", "Light's folder preview");

    // Reports that change neither the theme nor the current picture's path make no work.
    follow(app.handle(), &first);
    let mut later = first.clone();
    later.revision += 7;
    later.time = TimeOfDay::new(12, 34).unwrap();
    later.status.text = String::from("Another status text");
    follow(app.handle(), &later);
    let mut placed = later.clone();
    placed.light.current = Current::Picture {
        path: PathBuf::from(p1),
        fit: Fit::Tile,
        fill: Color::rgb(0x12, 0x34, 0x56),
    };
    follow(app.handle(), &placed);
    let mut timed = placed.clone();
    let settings = &mut timed.config.light.background.picture_slideshow;
    settings.interval_minutes = Interval::new(7).unwrap();
    settings.shuffle = !settings.shuffle;
    follow(app.handle(), &timed);

    // A slideshow step decodes the new picture and never rescans the folder.
    let stepped = slideshow(&timed, Theme::Light, a, p2);
    follow(app.handle(), &stepped);
    assert_eq!(previews.next(), decoded("light", p2), "the slideshow step");
    assert_eq!(script.scans(), paths(&[a]), "A was scanned exactly once");

    // No picture, or no listed format: no work.
    follow(app.handle(), &color(&stepped, Theme::Light));
    follow(app.handle(), &nothing(&stepped, Theme::Light));
    follow(
        app.handle(),
        &single(&stepped, Theme::Light, "C:/Synthetic/Single/drawing.svg"),
    );
    follow(
        app.handle(),
        &single(&stepped, Theme::Light, "C:/Synthetic/Single/noextension"),
    );

    // The completion fence: a new current picture on the same theme.
    let last = "C:/Synthetic/Single/last.png";
    follow(app.handle(), &single(&stepped, Theme::Light, last));
    assert_eq!(previews.next(), decoded("light", last), "the fence");
    assert!(previews.queued().is_empty(), "nothing else was published");
    assert_eq!(script.decodes(PREVIEW_SIZE), paths(&[p1, p2, last]));
}

#[test]
fn a_failed_decode_gives_a_null_image() {
    use yaw_shell::thumbnails::{follow, refresh, window_id};

    let script = Arc::new(Script::default());
    let broken = "C:/Synthetic/Single/broken.jpg";
    let fine = "C:/Synthetic/Single/fine.png";
    script.fail_thumbnail(broken);
    let (app, previews, _thumbnails) = mock_app!(native!(script), open: true);

    let both = single(&single(&base(), Theme::Light, broken), Theme::Dark, fine);
    follow(app.handle(), &both);
    refresh(app.handle(), window_id(app.handle()));
    let found = sorted(vec![previews.next(), previews.next()]);
    assert_eq!(
        found,
        vec![decoded("dark", fine), expected("light", broken, None)],
        "a failed decode has a null image"
    );
}

#[test]
fn a_new_current_picture_supersedes_a_decode_in_progress() {
    use yaw_shell::thumbnails::{follow, refresh, window_id};

    let script = Arc::new(Script::default());
    let p1 = "C:/Synthetic/Single/p1.jpg";
    let p2 = "C:/Synthetic/Single/p2.jpg";
    let p3 = "C:/Synthetic/Single/p3.jpg";
    let (app, previews, _thumbnails) = mock_app!(native!(script), open: true);

    let (release, entered) = script.gate(Call::Thumbnail(PathBuf::from(p1), PREVIEW_SIZE));
    let first = single(&base(), Theme::Light, p1);
    follow(app.handle(), &first);
    refresh(app.handle(), window_id(app.handle()));
    entered
        .recv_timeout(DEADLINE)
        .expect("p1 is being decoded at 416");

    // A newer current picture while p1 is decoding.
    let second = single(&first, Theme::Light, p2);
    follow(app.handle(), &second);
    release.send(()).expect("the decode waits");

    assert_eq!(
        previews.next(),
        decoded("light", p2),
        "only the newer picture publishes"
    );
    follow(app.handle(), &single(&second, Theme::Light, p3));
    assert_eq!(previews.next(), decoded("light", p3), "the fence");
    assert!(previews.queued().is_empty(), "p1 published nothing");
    assert_eq!(script.decodes(PREVIEW_SIZE), paths(&[p1, p2, p3]));
}

#[test]
fn closing_the_window_invalidates_a_decode_in_progress() {
    use yaw_shell::thumbnails::{closed, follow, refresh, window_id};

    let script = Arc::new(Script::default());
    let q1 = "C:/Synthetic/Single/q1.jpg";
    let fence = "C:/Synthetic/Single/q_fence.jpg";
    let (app, previews, _thumbnails) = mock_app!(native!(script), open: true);
    let old_id = window_id(app.handle());

    let (release, entered) = script.gate(Call::Thumbnail(PathBuf::from(q1), PREVIEW_SIZE));
    let first = single(&base(), Theme::Light, q1);
    follow(app.handle(), &first);
    refresh(app.handle(), old_id);
    entered
        .recv_timeout(DEADLINE)
        .expect("q1 is being decoded at 416");

    // The window closes; a new lifetime asks again with its own id, with no report in between.
    closed(app.handle());
    let new_id = window_id(app.handle());
    assert_ne!(new_id, old_id, "a new lifetime");
    refresh(app.handle(), new_id);
    release.send(()).expect("the decode waits");

    assert_eq!(previews.next(), decoded("light", q1), "the new lifetime's job");
    follow(app.handle(), &single(&first, Theme::Light, fence));
    assert_eq!(previews.next(), decoded("light", fence), "the fence");
    assert!(previews.queued().is_empty(), "q1 was published exactly once");
    assert_eq!(script.decodes(PREVIEW_SIZE), paths(&[q1, q1, fence]));
}

#[test]
fn stop_invalidates_a_decode_in_progress() {
    use yaw_shell::thumbnails::{follow, refresh, stop, window_id};

    let script = Arc::new(Script::default());
    let r1 = "C:/Synthetic/Single/r1.jpg";
    let r2 = "C:/Synthetic/Single/r2.jpg";
    let (app, previews, _thumbnails) = mock_app!(native!(script), open: true);

    let (release, entered) = script.gate(Call::Thumbnail(PathBuf::from(r1), PREVIEW_SIZE));
    let first = single(&base(), Theme::Light, r1);
    follow(app.handle(), &first);
    refresh(app.handle(), window_id(app.handle()));
    entered
        .recv_timeout(DEADLINE)
        .expect("r1 is being decoded at 416");

    stop(app.handle());
    release.send(()).expect("the decode waits");

    // A new report and a refresh with the current id: the completion fence.
    follow(app.handle(), &single(&first, Theme::Light, r2));
    refresh(app.handle(), window_id(app.handle()));
    assert_eq!(
        previews.next(),
        decoded("light", r2),
        "no stopped job publishes before the new one"
    );
    assert!(previews.queued().is_empty());
    assert_eq!(script.decodes(PREVIEW_SIZE), paths(&[r1, r2]));
}

#[test]
fn a_blocked_folder_scan_does_not_delay_the_current_picture() {
    use yaw_shell::thumbnails::{follow, refresh, window_id};

    let script = Arc::new(Script::default());
    let a = "C:/Synthetic/A";
    let p2 = "C:/Synthetic/A/p2.jpg";
    script.folder(a, files(a, &["p1.jpg", "p2.jpg"]));
    let (app, previews, thumbnails) = mock_app!(native!(script), open: true);

    let (release, entered) = script.gate(Call::Scan(PathBuf::from(a)));
    follow(app.handle(), &slideshow(&base(), Theme::Light, a, p2));
    refresh(app.handle(), window_id(app.handle()));
    entered.recv_timeout(DEADLINE).expect("A is being scanned");

    // The scan is still blocked.
    assert_eq!(
        previews.next(),
        decoded("light", p2),
        "the current picture doesn't wait for the scan"
    );
    release.send(()).expect("the scan waits");
    assert_eq!(thumbnails.next().theme, "light", "Light's folder preview");
    assert_eq!(script.decodes(PREVIEW_SIZE), paths(&[p2]));
}
