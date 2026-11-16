#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(windows)]

//! The folder-preview workers (DESIGN.md §4.2, §4.3 Thumbnails): engine reports set what each theme
//! wants to preview; nothing is scanned or decoded until the open settings window's current
//! lifetime asks (`refresh` with the window id captured at its getSnapshot), and only changed
//! previews are made again. One worker per theme, whose pending job the latest demand replaces;
//! every native call is reserved for a current job, so an invalidated job (new demand, a removed
//! preview, a closed window, Stopped) neither calls further nor publishes. Failures have defined
//! payloads.
//!
//! Tauri's mock runtime with YAW's real configuration and an open settings window; the `thumbnails`
//! events are collected by a listener that only forwards them to a channel. The mock runtime never
//! fires Destroyed and keeps a destroyed window, so the tests call `closed` directly and the next
//! window lifetime runs in the same open window. The native side is a scripted double defined
//! inside each test; it answers per folder and per call, and chosen calls wait at channel gates a
//! failing test releases by dropping them. That nothing happened is shown with a later job on the
//! same theme, whose single worker runs jobs in order. Paths and bytes are synthetic.

#[macro_use]
mod support;

use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard};

use support::*;
use tauri::ipc::{InvokeBody, InvokeResponseBody};
use tauri::{Listener, Manager};
use yaw_core::appearance::{Fit, Theme};
use yaw_core::config::{Interval, Mode, Source, TimeOfDay};
use yaw_core::contract::{PictureCount, Snapshot};
use yaw_core::interfaces::{Failure, FailureCause, WebpDecoder};

const YAW: &str = "C:/Synthetic/Yaw";

// ---------------------------------------------------------------------------------------------
// The native double's script (std and the core only; the trait is implemented inside each test)
// ---------------------------------------------------------------------------------------------

/// One native call of the workers.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Call {
    Scan(PathBuf),
    Thumbnail(PathBuf),
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

/// A folder's scan results, one per call.
type ScanResults = VecDeque<Result<Vec<PathBuf>, Failure>>;

/// A gated call: the release it waits for and where it reports that it was entered.
type CallGate = (Call, Receiver<()>, Sender<Call>);

/// Scan results per folder (one per call; the last one stays), failing thumbnails, call gates and
/// the record of every call.
#[derive(Default)]
struct Script {
    folders: Mutex<BTreeMap<PathBuf, ScanResults>>,
    failing: Mutex<Vec<PathBuf>>,
    gates: Mutex<Vec<CallGate>>,
    calls: Mutex<Vec<Call>>,
    sizes: Mutex<Vec<u32>>,
    scanning: AtomicUsize,
    most_scanning: AtomicUsize,
}

/// The bytes the double returns for a picture: its path, so every thumbnail is distinct.
fn bytes(path: &Path) -> Vec<u8> {
    path.to_string_lossy().as_bytes().to_vec()
}

impl Script {
    /// The next scans of `folder` return these results in turn; the last one stays.
    fn folder(&self, folder: &str, results: Vec<Result<Vec<PathBuf>, Failure>>) {
        locked(&self.folders).insert(PathBuf::from(folder), results.into());
    }

    fn fail_thumbnail(&self, path: &Path) {
        locked(&self.failing).push(path.to_path_buf());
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
        let now = self.scanning.fetch_add(1, Ordering::SeqCst) + 1;
        self.most_scanning.fetch_max(now, Ordering::SeqCst);
        self.pass(Call::Scan(folder.to_path_buf()));
        let result = {
            let mut folders = locked(&self.folders);
            match folders.get_mut(folder) {
                Some(results) if results.len() > 1 => results.pop_front().unwrap(),
                Some(results) => results
                    .front()
                    .cloned()
                    .unwrap_or(Err(Failure::lasting(FailureCause::NotFound))),
                None => Err(Failure::lasting(FailureCause::NotFound)),
            }
        };
        self.scanning.fetch_sub(1, Ordering::SeqCst);
        result
    }

    fn thumbnail(&self, path: &Path, size: u32) -> Result<Vec<u8>, Failure> {
        locked(&self.sizes).push(size);
        self.pass(Call::Thumbnail(path.to_path_buf()));
        if locked(&self.failing).iter().any(|failing| failing == path) {
            Err(Failure::lasting(FailureCause::Unsupported))
        } else {
            Ok(bytes(path))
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
                Call::Thumbnail(_) => None,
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

/// The mock app with the bridge, the native double and the thumbnail state, and the channel of
/// every `thumbnails` event's payload. `open: true` opens the settings window.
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
        let (tx, rx) = mpsc::channel::<String>();
        // Only records: a listener never takes the thumbnails lock.
        app.listen_any("thumbnails", move |event| {
            let _ = tx.send(event.payload().to_string());
        });
        if $open {
            yaw_shell::bridge::open(app.handle()).expect("the settings window opens");
        }
        (app, Events(rx))
    }};
}

/// The `thumbnails` events as JSON values.
struct Events(Receiver<String>);

impl Events {
    /// The next event (bounded wait).
    fn next(&self) -> Json {
        json(&self.0.recv_timeout(DEADLINE).expect("a thumbnails event"))
    }

    /// The events already sent, without waiting.
    fn queued(&self) -> Vec<Json> {
        self.0.try_iter().map(|text| json(&text)).collect()
    }
}

/// A thumbnails payload: its theme and its JSON text as parsed and written again, so equal
/// documents compare equal whatever their formatting.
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

// ---------------------------------------------------------------------------------------------
// Snapshots and expected payloads
// ---------------------------------------------------------------------------------------------

fn theme_index(theme: Theme) -> usize {
    match theme {
        Theme::Light => 0,
        Theme::Dark => 1,
    }
}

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

/// `snapshot` with `theme` on a picture slideshow of `folder`.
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

/// `snapshot` with `theme` back on a color.
fn colors(snapshot: &Snapshot, theme: Theme) -> Snapshot {
    let mut changed = snapshot.clone();
    match theme {
        Theme::Light => changed.config.light.background.source = Source::Color,
        Theme::Dark => changed.config.dark.background.source = Source::Color,
    }
    changed
}

fn files(folder: &str, names: &[&str]) -> Vec<PathBuf> {
    names
        .iter()
        .map(|name| PathBuf::from(format!("{folder}/{name}")))
        .collect()
}

/// The payload the core makes for `theme`'s preview in `snapshot` from these scanned files (None
/// for a failed scan), with the double's bytes and None for the failing pictures.
macro_rules! expected {
    ($snapshot:expr, $theme:expr, $scanned:expr, $failing:expr) => {{
        let snapshot: &Snapshot = $snapshot;
        let scanned: Option<Vec<PathBuf>> = $scanned;
        let failing: &[PathBuf] = $failing;
        let preview = yaw_core::thumbnails::wanted(snapshot)[theme_index($theme)]
            .clone()
            .expect("the theme wants a preview");
        let chosen = yaw_core::thumbnails::pictures(scanned.unwrap_or_default(), preview.capabilities);
        let made = chosen
            .into_iter()
            .map(|path| {
                let image = (!failing.contains(&path)).then(|| bytes(&path));
                (path, image)
            })
            .collect();
        match tauri::ipc::IpcResponse::body(yaw_core::thumbnails::payload(&preview, made)) {
            Ok(InvokeResponseBody::Json(text)) => json(&text),
            _ => panic!("a payload serializes to JSON"),
        }
    }};
}

// ---------------------------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------------------------

#[test]
fn authorized_refresh_emits_only_the_wanted_themes() {
    use yaw_shell::bridge::open;
    use yaw_shell::thumbnails::{follow, refresh, window_id};

    let script = Arc::new(Script::default());
    let light = "C:/Synthetic/LightSlides";
    let dark = "C:/Synthetic/DarkSlides";
    let light_files = files(light, &["b.jpg", "a.jpg", "c.jxr", "notes.txt"]);
    let dark_files = files(dark, &["x.png", "y.webp"]);
    script.folder(light, vec![Ok(light_files.clone())]);
    script.folder(dark, vec![Ok(dark_files.clone())]);
    let (app, events) = mock_app!(native!(script), open: false);
    let both = slides(&slides(&base(), Theme::Light, light), Theme::Dark, dark);

    // Closed, then open but not asked: reports start nothing.
    follow(app.handle(), &both);
    open(app.handle()).expect("the settings window opens");
    follow(app.handle(), &both);

    refresh(app.handle(), window_id(app.handle()));
    let mut found = [events.next(), events.next()];
    found.sort_by_key(|event| event.theme.clone());
    assert_eq!(
        found[0],
        expected!(&both, Theme::Dark, Some(dark_files.clone()), &[]),
        "Dark"
    );
    assert_eq!(
        found[1],
        expected!(&both, Theme::Light, Some(light_files.clone()), &[]),
        "Light"
    );
    let mut scans = script.scans();
    scans.sort();
    assert_eq!(
        scans,
        vec![PathBuf::from(dark), PathBuf::from(light)],
        "one scan per wanted theme, none before the refresh"
    );
    assert_eq!(locked(&script.sizes).first(), Some(&yaw_core::thumbnails::SIZE));

    // Dark no longer wants a preview, Light moves to another folder: only Light's event.
    let other = "C:/Synthetic/OtherSlides";
    let other_files = files(other, &["o.jpg"]);
    script.folder(other, vec![Ok(other_files.clone())]);
    let light_only = slides(&colors(&both, Theme::Dark), Theme::Light, other);
    follow(app.handle(), &light_only);
    assert_eq!(
        events.next(),
        expected!(&light_only, Theme::Light, Some(other_files), &[])
    );
    // Fence: Light's next job; Dark made nothing meanwhile.
    let last = "C:/Synthetic/LastSlides";
    let last_files = files(last, &["l.jpg"]);
    script.folder(last, vec![Ok(last_files.clone())]);
    let fence = slides(&light_only, Theme::Light, last);
    follow(app.handle(), &fence);
    assert_eq!(
        events.next(),
        expected!(&fence, Theme::Light, Some(last_files), &[])
    );
    assert!(events.queued().is_empty(), "no Dark event");
    assert_eq!(
        script
            .scans()
            .iter()
            .filter(|folder| folder.as_path() == Path::new(dark))
            .count(),
        1,
        "Dark was not scanned again"
    );
}

#[test]
fn unchanged_reports_do_not_rescan_and_preview_changes_do() {
    use yaw_shell::thumbnails::{follow, refresh, window_id};

    let script = Arc::new(Script::default());
    let a = "C:/Synthetic/A";
    let b = "C:/Synthetic/B";
    let c = "C:/Synthetic/C";
    let d = "C:/Synthetic/D";
    for folder in [a, b, c, d] {
        script.folder(folder, vec![Ok(files(folder, &["1.jpg", "2.jxr", "3.webp"]))]);
    }
    let (app, events) = mock_app!(native!(script), open: true);
    let scanned = |folder: &str| Some(files(folder, &["1.jpg", "2.jxr", "3.webp"]));

    let first = slides(&base(), Theme::Light, a);
    follow(app.handle(), &first);
    refresh(app.handle(), window_id(app.handle()));
    assert_eq!(events.next(), expected!(&first, Theme::Light, scanned(a), &[]));
    assert_eq!(script.scans().len(), 1);

    // The same report again, and reports that change only the revision, time, status, current
    // picture or how the slideshow plays: nothing to make.
    follow(app.handle(), &first);
    let mut presentation = first.clone();
    presentation.revision += 7;
    presentation.time = TimeOfDay::new(12, 34).unwrap();
    presentation.status.text = "Another status.".to_string();
    presentation.light.current = yaw_core::contract::Current::Nothing;
    let slideshow = &mut presentation.config.light.background.picture_slideshow;
    slideshow.fit = Fit::Tile;
    slideshow.shuffle = !slideshow.shuffle;
    slideshow.interval_minutes = Interval::new(17).unwrap();
    follow(app.handle(), &presentation);

    // Every change of the preview's identity makes it again, once.
    let mut changes: Vec<(&str, Snapshot, &str)> = Vec::new();
    changes.push(("folder", slides(&presentation, Theme::Light, b), b));
    let mut next = changes[0].1.clone();
    next.config.light.background.picture_slideshow.include_subfolders = true;
    changes.push(("subfolders", next.clone(), b));
    next.light.pictures = Some(PictureCount { pictures: 3, hdr: 1 });
    changes.push(("count", next.clone(), b));
    next.capabilities.hdr = true;
    changes.push(("HDR", next.clone(), b));
    next.capabilities.webp = WebpDecoder::Missing;
    changes.push(("WebP", next.clone(), b));
    for (index, (what, snapshot, folder)) in changes.iter().enumerate() {
        follow(app.handle(), snapshot);
        assert_eq!(
            events.next(),
            expected!(snapshot, Theme::Light, scanned(folder), &[]),
            "{what}"
        );
        assert_eq!(
            script.scans().len(),
            index + 2,
            "{what}: one scan, and none for the unchanged reports"
        );
    }

    // Turning the slideshow off invalidates the job in progress.
    let last = changes[changes.len() - 1].1.clone();
    let (release, entered) = script.gate(Call::Scan(PathBuf::from(c)));
    let gated = slides(&last, Theme::Light, c);
    follow(app.handle(), &gated);
    entered.recv_timeout(DEADLINE).expect("C is being scanned");
    follow(app.handle(), &colors(&gated, Theme::Light));
    release.send(()).expect("the scan waits");
    // Fence: the next job on Light.
    let fence = slides(&gated, Theme::Light, d);
    follow(app.handle(), &fence);
    assert_eq!(
        events.next(),
        expected!(&fence, Theme::Light, scanned(d), &[]),
        "C's job published nothing"
    );
    assert!(events.queued().is_empty());
    assert!(
        !script
            .calls()
            .contains(&Call::Thumbnail(PathBuf::from(format!("{c}/1.jpg")))),
        "C's job decoded nothing after it was invalidated"
    );
}

#[test]
fn latest_demand_and_refreshes_coalesce_behind_a_blocked_scan() {
    use yaw_shell::thumbnails::{follow, refresh, window_id};

    let script = Arc::new(Script::default());
    let a = "C:/Synthetic/A";
    let b = "C:/Synthetic/B";
    let c = "C:/Synthetic/C";
    for folder in [a, b, c] {
        script.folder(folder, vec![Ok(files(folder, &["1.jpg", "2.jpg"]))]);
    }
    let (app, events) = mock_app!(native!(script), open: true);
    let id = window_id(app.handle());

    let (release, entered) = script.gate(Call::Scan(PathBuf::from(a)));
    let first = slides(&base(), Theme::Light, a);
    follow(app.handle(), &first);
    refresh(app.handle(), id);
    entered.recv_timeout(DEADLINE).expect("A is being scanned");

    let second = slides(&first, Theme::Light, b);
    follow(app.handle(), &second);
    for _ in 0..3 {
        refresh(app.handle(), id);
    }
    release.send(()).expect("the scan waits");

    assert_eq!(
        events.next(),
        expected!(&second, Theme::Light, Some(files(b, &["1.jpg", "2.jpg"])), &[]),
        "only B is published"
    );
    // Fence: the next job on Light.
    let third = slides(&second, Theme::Light, c);
    follow(app.handle(), &third);
    assert_eq!(
        events.next(),
        expected!(&third, Theme::Light, Some(files(c, &["1.jpg", "2.jpg"])), &[])
    );
    assert!(events.queued().is_empty());
    assert_eq!(
        script.scans(),
        vec![PathBuf::from(a), PathBuf::from(b), PathBuf::from(c)],
        "one further scan of B, after A"
    );
    assert!(
        !script
            .calls()
            .iter()
            .any(|call| matches!(call, Call::Thumbnail(path) if path.starts_with(a))),
        "A's job decoded nothing"
    );
    assert_eq!(
        script.most_scanning.load(Ordering::SeqCst),
        1,
        "never two scans at once"
    );
}

#[test]
fn close_reopen_never_revives_old_job() {
    use yaw_shell::thumbnails::{closed, follow, refresh, window_id};

    let script = Arc::new(Script::default());
    let a = "C:/Synthetic/A";
    // The first scan of A finds the old pictures, every later one the new.
    script.folder(a, vec![Ok(files(a, &["old.jpg"])), Ok(files(a, &["new.jpg"]))]);
    let (app, events) = mock_app!(native!(script), open: true);
    let old_id = window_id(app.handle());

    let (release, entered) = script.gate(Call::Scan(PathBuf::from(a)));
    let snapshot = slides(&base(), Theme::Light, a);
    follow(app.handle(), &snapshot);
    refresh(app.handle(), old_id);
    entered.recv_timeout(DEADLINE).expect("A is being scanned");

    // The window closes; a new lifetime asks again with its own id, with no report in between.
    closed(app.handle());
    let new_id = window_id(app.handle());
    assert_ne!(new_id, old_id, "a new lifetime");
    refresh(app.handle(), new_id);
    release.send(()).expect("the scan waits");

    assert_eq!(
        events.next(),
        expected!(&snapshot, Theme::Light, Some(files(a, &["new.jpg"])), &[]),
        "only the new lifetime's job publishes"
    );
    let fence_folder = "C:/Synthetic/Fence";
    script.folder(fence_folder, vec![Ok(files(fence_folder, &["f.jpg"]))]);
    let fence = slides(&snapshot, Theme::Light, fence_folder);
    follow(app.handle(), &fence);
    assert_eq!(
        events.next(),
        expected!(&fence, Theme::Light, Some(files(fence_folder, &["f.jpg"])), &[])
    );
    assert!(events.queued().is_empty());
    assert!(
        !script
            .calls()
            .contains(&Call::Thumbnail(PathBuf::from(format!("{a}/old.jpg")))),
        "the old job decoded nothing"
    );
}

#[test]
fn remove_readd_of_same_preview_uses_a_new_ticket() {
    use yaw_shell::thumbnails::{follow, refresh, window_id};

    let script = Arc::new(Script::default());
    let a = "C:/Synthetic/A";
    script.folder(a, vec![Ok(files(a, &["old.jpg"])), Ok(files(a, &["new.jpg"]))]);
    let (app, events) = mock_app!(native!(script), open: true);

    let (release, entered) = script.gate(Call::Scan(PathBuf::from(a)));
    let snapshot = slides(&base(), Theme::Light, a);
    follow(app.handle(), &snapshot);
    refresh(app.handle(), window_id(app.handle()));
    entered.recv_timeout(DEADLINE).expect("A is being scanned");

    // The preview goes away and comes back the same, while its old job is still scanning.
    follow(app.handle(), &colors(&snapshot, Theme::Light));
    follow(app.handle(), &snapshot);
    release.send(()).expect("the scan waits");

    assert_eq!(
        events.next(),
        expected!(&snapshot, Theme::Light, Some(files(a, &["new.jpg"])), &[]),
        "the new job's pictures"
    );
    let fence_folder = "C:/Synthetic/Fence";
    script.folder(fence_folder, vec![Ok(files(fence_folder, &["f.jpg"]))]);
    let fence = slides(&snapshot, Theme::Light, fence_folder);
    follow(app.handle(), &fence);
    assert_eq!(
        events.next(),
        expected!(&fence, Theme::Light, Some(files(fence_folder, &["f.jpg"])), &[])
    );
    assert!(events.queued().is_empty(), "one publication from the new job");
    assert_eq!(script.scans().len(), 3, "old A, new A, fence");
    assert!(
        !script
            .calls()
            .contains(&Call::Thumbnail(PathBuf::from(format!("{a}/old.jpg")))),
        "the old ticket never became valid again"
    );
}

#[test]
fn stop_invalidates_pending_and_inflight_work() {
    use yaw_shell::thumbnails::{follow, refresh, stop, window_id};

    let script = Arc::new(Script::default());
    let a = "C:/Synthetic/A";
    let b = "C:/Synthetic/B";
    script.folder(a, vec![Ok(files(a, &["a.jpg"]))]);
    script.folder(b, vec![Ok(files(b, &["b.jpg"]))]);
    let (app, events) = mock_app!(native!(script), open: true);

    let (release, entered) = script.gate(Call::Scan(PathBuf::from(a)));
    let first = slides(&base(), Theme::Light, a);
    follow(app.handle(), &first);
    refresh(app.handle(), window_id(app.handle()));
    entered.recv_timeout(DEADLINE).expect("A is being scanned");

    stop(app.handle());
    release.send(()).expect("the scan waits");

    // A new report and a refresh with the current id: the completion fence.
    let second = slides(&first, Theme::Light, b);
    follow(app.handle(), &second);
    refresh(app.handle(), window_id(app.handle()));
    assert_eq!(
        events.next(),
        expected!(&second, Theme::Light, Some(files(b, &["b.jpg"])), &[]),
        "no stopped job publishes before the new one"
    );
    assert!(events.queued().is_empty());
    assert!(
        !script
            .calls()
            .contains(&Call::Thumbnail(PathBuf::from(format!("{a}/a.jpg")))),
        "the stopped job decoded nothing"
    );
}

#[test]
fn stale_window_refresh_is_a_noop_and_reopen_refresh_works() {
    use yaw_shell::thumbnails::{closed, follow, refresh, window_id};

    let script = Arc::new(Script::default());
    let a = "C:/Synthetic/A";
    let b = "C:/Synthetic/B";
    let c = "C:/Synthetic/C";
    for folder in [a, b, c] {
        script.folder(folder, vec![Ok(files(folder, &["1.jpg"]))]);
    }
    let (app, events) = mock_app!(native!(script), open: true);

    let first = slides(&base(), Theme::Light, a);
    follow(app.handle(), &first);
    let old_id = window_id(app.handle());

    // The window closes. A refresh captured before that does nothing, and reports start nothing.
    closed(app.handle());
    refresh(app.handle(), old_id);
    let second = slides(&first, Theme::Light, b);
    follow(app.handle(), &second);

    // The next lifetime: the old id still authorizes nothing, so a report starts nothing.
    let new_id = window_id(app.handle());
    assert_ne!(new_id, old_id);
    refresh(app.handle(), old_id);
    let third = slides(&second, Theme::Light, c);
    follow(app.handle(), &third);

    // The current id works.
    refresh(app.handle(), new_id);
    assert_eq!(
        events.next(),
        expected!(&third, Theme::Light, Some(files(c, &["1.jpg"])), &[])
    );
    // Fence: Light's next job.
    let fence = slides(&third, Theme::Light, a);
    follow(app.handle(), &fence);
    assert_eq!(
        events.next(),
        expected!(&fence, Theme::Light, Some(files(a, &["1.jpg"])), &[])
    );
    assert!(events.queued().is_empty());
    assert_eq!(
        script.scans(),
        vec![PathBuf::from(c), PathBuf::from(a)],
        "nothing was scanned before the current lifetime asked"
    );
}

#[test]
fn scan_and_thumbnail_failures_have_defined_payloads() {
    use yaw_shell::thumbnails::{follow, refresh, window_id};

    let script = Arc::new(Script::default());
    let broken = "C:/Synthetic/Broken";
    let mixed = "C:/Synthetic/Mixed";
    script.folder(broken, vec![Err(Failure::lasting(FailureCause::AccessDenied))]);
    // More than six pictures, unsupported files, an HDR picture; one picture fails to decode.
    let mixed_files = files(
        mixed,
        &[
            "p9.jpg",
            "p1.jpg",
            "notes.txt",
            "p3.jxr",
            "p2.png",
            "p8.gif",
            "p7.bmp",
            "p5.jpg",
            "p4.jpg",
        ],
    );
    script.folder(mixed, vec![Ok(mixed_files.clone())]);
    let failing = PathBuf::from(format!("{mixed}/p2.png"));
    script.fail_thumbnail(&failing);
    let (app, events) = mock_app!(native!(script), open: true);

    let first = slides(&base(), Theme::Light, broken);
    follow(app.handle(), &first);
    refresh(app.handle(), window_id(app.handle()));
    let event = events.next();
    assert_eq!(
        event,
        expected!(&first, Theme::Light, None, &[]),
        "a failed scan: no pictures"
    );

    let mut second = slides(&first, Theme::Light, mixed);
    second.capabilities.hdr = true;
    follow(app.handle(), &second);
    let event = events.next();
    assert_eq!(
        event,
        expected!(
            &second,
            Theme::Light,
            Some(mixed_files.clone()),
            std::slice::from_ref(&failing)
        ),
        "the failed picture's image is null, the others are intact"
    );

    // The double decoded exactly the core's selection, in order.
    let chosen = yaw_core::thumbnails::pictures(mixed_files, second.capabilities);
    assert_eq!(chosen.len(), yaw_core::thumbnails::COUNT);
    assert!(chosen.contains(&failing));
    let decoded: Vec<PathBuf> = script
        .calls()
        .into_iter()
        .filter_map(|call| match call {
            Call::Thumbnail(path) => Some(path),
            Call::Scan(_) => None,
        })
        .collect();
    assert_eq!(decoded, chosen);
}

#[test]
fn invalidated_decode_starts_no_following_decode() {
    use yaw_shell::thumbnails::{follow, refresh, window_id};

    let script = Arc::new(Script::default());
    let a = "C:/Synthetic/A";
    let b = "C:/Synthetic/B";
    script.folder(a, vec![Ok(files(a, &["1.jpg", "2.jpg", "3.jpg"]))]);
    script.folder(b, vec![Ok(files(b, &["1.jpg", "2.jpg"]))]);
    let (app, events) = mock_app!(native!(script), open: true);

    let first_picture = PathBuf::from(format!("{a}/1.jpg"));
    let (release, entered) = script.gate(Call::Thumbnail(first_picture.clone()));
    let first = slides(&base(), Theme::Light, a);
    follow(app.handle(), &first);
    refresh(app.handle(), window_id(app.handle()));
    entered
        .recv_timeout(DEADLINE)
        .expect("A's first picture is being decoded");

    // A new demand queues the next job while the old one is decoding.
    let second = slides(&first, Theme::Light, b);
    follow(app.handle(), &second);
    release.send(()).expect("the decode waits");

    assert_eq!(
        events.next(),
        expected!(&second, Theme::Light, Some(files(b, &["1.jpg", "2.jpg"])), &[]),
        "the next job is the completion fence"
    );
    assert!(events.queued().is_empty(), "the old job published nothing");
    assert_eq!(
        script.calls(),
        vec![
            Call::Scan(PathBuf::from(a)),
            Call::Thumbnail(first_picture),
            Call::Scan(PathBuf::from(b)),
            Call::Thumbnail(PathBuf::from(format!("{b}/1.jpg"))),
            Call::Thumbnail(PathBuf::from(format!("{b}/2.jpg"))),
        ],
        "no further decode for the old job"
    );
}
