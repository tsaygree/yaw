//! Shared fixtures of the shell tests (DESIGN.md §4.2, §4.4, §4.5): the core's fakes behind small
//! forwarding wrappers, a one-shot panic trigger, synthetic configurations and times, temporary
//! folders, and the controls of the engine-thread tests (clock, event-source script, reports).
//!
//! Only std, the core's and Tauri's existing APIs are used at module level. The shell's own names
//! (`yaw_shell::...`) appear only inside the macros below, which expand inside each test, so a test
//! file still stands alone while the shell library does not exist. All data is synthetic: display
//! keys are made up, picture paths are placeholders never touched on disk, times are UTC or fixed
//! offsets. Every target that includes this module uses only part of it. The `process_tree`
//! submodule also uses the `windows` crate, inside its Windows-only functions.

#![allow(dead_code, unused_macros)]

pub mod process_tree;

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, ThreadId};
use std::time::{Duration, Instant};

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp, ZonedDateTime};
use yaw_core::appearance::{Color, Fit, Theme};
use yaw_core::config::{Background, Config, Interval, Mode, Schedule, Source, TimeOfDay};
use yaw_core::contract::{ProblemKind, Snapshot};
use yaw_core::engine::{Message, Platform};
use yaw_core::fakes::{Call, CallLog, FakePictureFolder, FakeStore, FakeSystemTheme, FakeWallpaper, Op};
use yaw_core::interfaces::{DisplayNames, Failure, Store, StoreFile, Wallpaper};
use yaw_core::slideshow::Random;
use yaw_core::state::{DisplayKey, OwnBackground, State, WindowsRotation};

/// How long a thread test waits for something that must happen. Only a failure deadline: no test
/// sleeps to show that something does not happen.
pub const DEADLINE: Duration = Duration::from_secs(10);

// ---------------------------------------------------------------------------------------------
// Macros (the shell's names are imported where they expand)
// ---------------------------------------------------------------------------------------------

/// A copy of the snapshot inside a borrowed runner update; a Stopped update fails the test.
macro_rules! snapshot {
    ($update:expr) => {{
        let update: &yaw_shell::runner::Update = $update;
        match update {
            yaw_shell::runner::Update::Snapshot(snapshot) => snapshot.clone(),
            _ => panic!("expected a snapshot update, got Stopped"),
        }
    }};
}

/// A copy of the snapshot in a Recorder's last update.
macro_rules! last_snapshot {
    ($recorder:expr) => {
        $recorder.with_last(|update| snapshot!(update))
    };
}

/// Whether a runner update is Stopped.
macro_rules! is_stopped_update {
    ($update:expr) => {
        matches!($update, yaw_shell::runner::Update::Stopped)
    };
}

/// Defines `TestClock`, the engine thread's clock over a `support::Control`.
macro_rules! test_clock {
    () => {
        struct TestClock(crate::support::Control);

        impl yaw_shell::engine_thread::Clock for TestClock {
            fn now(&mut self) -> jiff::ZonedDateTime {
                self.0.read_clock()
            }

            fn zone_changed(&mut self) {
                self.0.zone_changed();
            }
        }
    };
}

/// Defines `TestSource`, a fake system-event source: running while its flag is set, and reporting
/// the thread that drops it.
macro_rules! test_source {
    () => {
        struct TestSource {
            running: std::sync::Arc<std::sync::atomic::AtomicBool>,
            events: std::sync::mpsc::Sender<crate::support::Event>,
        }

        impl yaw_shell::engine_thread::EventSource for TestSource {
            fn is_running(&self) -> bool {
                self.running.load(std::sync::atomic::Ordering::SeqCst)
            }
        }

        impl Drop for TestSource {
            fn drop(&mut self) {
                let _ = self.events.send(crate::support::Event::SourceDropped(
                    std::thread::current().id(),
                ));
            }
        }
    };
}

/// The event-source starter of a thread test (needs `test_source!()` in scope): follows the
/// script, records each attempt with the clock's last sample and the reports so far, and enqueues
/// the planned initial message through the inbox it is given before it returns.
macro_rules! starter {
    ($script:expr, $control:expr, $events:expr) => {{
        let script: crate::support::SourceScript = $script.clone();
        let control: crate::support::Control = $control.clone();
        let events: std::sync::mpsc::Sender<crate::support::Event> = $events.clone();
        move |inbox: yaw_shell::engine_thread::Inbox| {
            let plan = script.take_next();
            let _ = events.send(crate::support::Event::Attempt {
                at: control.last_now().timestamp(),
                reports: control.reports(),
            });
            if let Some(message) = plan.enqueue {
                let sent = inbox.send(message);
                let _ = events.send(crate::support::Event::Enqueued(sent));
            }
            let _ = events.send(crate::support::Event::StartEnd {
                reports: control.reports(),
            });
            match plan.start {
                crate::support::Start::Fail => Err(yaw_core::interfaces::Failure::short_lived(
                    yaw_core::interfaces::FailureCause::NotReady,
                )),
                crate::support::Start::Run(running) => Ok(TestSource {
                    running,
                    events: events.clone(),
                }),
            }
        }
    }};
}

// ---------------------------------------------------------------------------------------------
// Names, colors, time
// ---------------------------------------------------------------------------------------------

pub fn a() -> DisplayKey {
    DisplayKey("A".to_string())
}

/// The user's own picture on display A, and the folder that holds it (registered, so it exists).
pub const OWN: &str = "C:/Synthetic/Own";
pub const MINE: &str = "C:/Synthetic/Own/mine.jpg";

pub const ORIG_COLOR: Color = Color::rgb(0x12, 0x34, 0x56);
pub const C_LIGHT: Color = Color::rgb(0xAA, 0xBB, 0xCC);
pub const C_DARK: Color = Color::rgb(0x11, 0x22, 0x33);
pub const C_NEW: Color = Color::rgb(0x44, 0x55, 0x66);
pub const C_OTHER: Color = Color::rgb(0x77, 0x88, 0x99);

pub fn ts(instant: &str) -> Timestamp {
    instant.parse().unwrap()
}

/// `time` ("HH:MM" or "HH:MM:SS") on 2026-11-14, in UTC.
pub fn at(time: &str) -> ZonedDateTime {
    let time = if time.len() == 5 {
        format!("{time}:00")
    } else {
        time.to_string()
    };
    ts(&format!("2026-11-14T{time}Z")).to_zoned_datetime(TimeZone::UTC)
}

pub fn plus_secs(now: &ZonedDateTime, seconds: i64) -> ZonedDateTime {
    now.checked_add(SignedDuration::from_secs(seconds)).unwrap()
}

// ---------------------------------------------------------------------------------------------
// Configurations and models
// ---------------------------------------------------------------------------------------------

/// Light 08:00, Dark 17:00.
pub fn schedule() -> Schedule {
    Schedule {
        light_start: TimeOfDay::new(8, 0).unwrap(),
        dark_start: TimeOfDay::new(17, 0).unwrap(),
    }
}

pub fn color_bg(theme: Theme, value: Color) -> Background {
    let mut background = Background::defaults(theme);
    background.source = Source::Color;
    background.mode = Mode::Single;
    background.color.value = value;
    background
}

/// Light and Dark with distinct solid colors, Light being `light`.
pub fn colors_config_with(light: Color) -> Config {
    let mut config = Config {
        schedule: schedule(),
        ..Config::default()
    };
    config.light.background = color_bg(Theme::Light, light);
    config.dark.background = color_bg(Theme::Dark, C_DARK);
    config
}

/// Light C_LIGHT, Dark C_DARK.
pub fn colors_config() -> Config {
    colors_config_with(C_LIGHT)
}

/// A five-minute, in-order Light color slideshow of `colors`; Dark is "Don't change".
pub fn color_slides_config(colors: &[Color]) -> Config {
    let mut config = Config {
        schedule: schedule(),
        ..Config::default()
    };
    let mut background = Background::defaults(Theme::Light);
    background.source = Source::Color;
    background.mode = Mode::Slideshow;
    background.color_slideshow.colors = colors.to_vec();
    background.color_slideshow.interval_minutes = Interval::new(5).unwrap();
    config.light.background = background;
    config
}

pub fn config_bytes(config: &Config) -> Vec<u8> {
    config.to_json().unwrap().into_bytes()
}

pub fn state_bytes(state: &State) -> Vec<u8> {
    state.to_json().unwrap().into_bytes()
}

/// Display A showing the user's own picture with the user's own fit and color.
pub fn original_desktop() -> OwnBackground {
    OwnBackground {
        pictures: BTreeMap::from([(a(), Some(PathBuf::from(MINE)))]),
        fit: Fit::Center,
        color: ORIG_COLOR,
        rotation: None,
    }
}

/// A picture folder that knows the user's own picture.
pub fn fake_folder(log: &CallLog) -> FakePictureFolder {
    let folder = FakePictureFolder::new(log);
    folder.put(Path::new(OWN), vec![PathBuf::from(MINE)]);
    folder
}

/// A store holding `config` and the default state.
pub fn fake_store(log: &CallLog, config: &Config) -> FakeStore {
    let store = FakeStore::new(log);
    store.put(StoreFile::Config, &config_bytes(config)).unwrap();
    store
        .put(StoreFile::State, &state_bytes(&State::default()))
        .unwrap();
    store
}

/// The number of InternalErrorRecovered notices in a snapshot.
pub fn recovered(snapshot: &Snapshot) -> usize {
    snapshot
        .problems
        .iter()
        .filter(|problem| problem.kind == ProblemKind::InternalErrorRecovered)
        .count()
}

pub fn problem_kinds(snapshot: &Snapshot) -> Vec<ProblemKind> {
    snapshot.problems.iter().map(|problem| problem.kind).collect()
}

/// Wallpaper calls that change the desktop.
pub fn mutations(calls: &[Call]) -> Vec<Call> {
    calls
        .iter()
        .filter(|call| {
            matches!(
                call,
                Call::SetPicture { .. }
                    | Call::ClearPicture { .. }
                    | Call::SetFit(_)
                    | Call::SetColor(_)
                    | Call::StartRotation(_)
            )
        })
        .cloned()
        .collect()
}

pub fn set_colors(calls: &[Call]) -> Vec<Call> {
    calls
        .iter()
        .filter(|call| matches!(call, Call::SetColor(_)))
        .cloned()
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Revisions: every snapshot the shell hands out (each report, each reply) has its own revision
// ---------------------------------------------------------------------------------------------

/// A snapshot's JSON payload without its revision, for comparing two hand-outs of the same state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Payload(pub String);

/// The JSON text Tauri sends for a snapshot (replies and event payloads alike).
pub fn snapshot_json(snapshot: &Snapshot) -> String {
    match tauri::ipc::IpcResponse::body(snapshot.clone()) {
        Ok(tauri::ipc::InvokeResponseBody::Json(text)) => text,
        _ => panic!("a snapshot serializes to JSON"),
    }
}

/// A snapshot's JSON text split into the payload without `revision` and the revision.
pub fn revisioned(text: &str) -> (Payload, u64) {
    let body = tauri::ipc::InvokeResponseBody::from(text.to_string())
        .deserialize()
        .map(tauri::ipc::InvokeBody::Json)
        .expect("a JSON snapshot");
    let tauri::ipc::InvokeBody::Json(mut value) = body else {
        panic!("a JSON snapshot");
    };
    let revision = value
        .as_object_mut()
        .expect("a JSON object")
        .remove("revision")
        .and_then(|revision| revision.as_u64())
        .expect("a revision");
    (Payload(value.to_string()), revision)
}

/// A snapshot split into its payload without the revision and the revision.
pub fn split(snapshot: &Snapshot) -> (Payload, u64) {
    revisioned(&snapshot_json(snapshot))
}

// ---------------------------------------------------------------------------------------------
// Deterministic randomness
// ---------------------------------------------------------------------------------------------

/// Always zero: every test slideshow plays in order.
#[derive(Debug, Clone, Copy, Default)]
pub struct TestRandom;

impl Random for TestRandom {
    fn next_u64(&mut self) -> u64 {
        0
    }
}

// ---------------------------------------------------------------------------------------------
// One-shot panics
// ---------------------------------------------------------------------------------------------

/// A payload whose Drop counts and then panics: a runner that drops a caught payload instead of
/// forgetting it would start a second unwind.
pub struct Bomb(pub Arc<AtomicU32>);

impl Drop for Bomb {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
        panic!("a caught panic payload was dropped");
    }
}

#[derive(Default)]
struct TriggerState {
    op: Cell<Option<Op>>,
    bomb: Cell<Option<Arc<AtomicU32>>>,
}

/// Panics once, before the armed Store operation forwards. No RefCell is borrowed at that point,
/// so the rebuilt engine can use the same shared fake models.
#[derive(Clone, Default)]
pub struct Trigger(Rc<TriggerState>);

impl Trigger {
    /// Panic at the next `op`.
    pub fn arm(&self, op: Op) {
        self.0.op.set(Some(op));
    }

    /// Panic at the next `op` with a `Bomb` payload counting into `drops`.
    pub fn arm_bomb(&self, op: Op, drops: Arc<AtomicU32>) {
        self.0.bomb.set(Some(drops));
        self.0.op.set(Some(op));
    }

    fn fire(&self, op: Op) {
        if self.0.op.get() == Some(op) {
            self.0.op.set(None);
            match self.0.bomb.take() {
                Some(drops) => std::panic::panic_any(Bomb(drops)),
                None => panic!("injected test panic"),
            }
        }
    }
}

/// Forwards to a Store, panicking once before the operation the trigger is armed for.
pub struct PanicStore<S> {
    pub inner: S,
    pub trigger: Trigger,
}

impl<S: Store> Store for PanicStore<S> {
    fn read(&mut self, file: StoreFile) -> Result<Option<Vec<u8>>, Failure> {
        self.trigger.fire(Op::Read);
        self.inner.read(file)
    }

    fn write(&mut self, file: StoreFile, content: &[u8]) -> Result<(), Failure> {
        self.trigger.fire(Op::Write);
        self.inner.write(file, content)
    }

    fn modified(&mut self, file: StoreFile) -> Result<Option<Timestamp>, Failure> {
        self.trigger.fire(Op::Modified);
        self.inner.modified(file)
    }

    fn set_aside_config(&mut self) -> Result<(), Failure> {
        self.trigger.fire(Op::SetAsideConfig);
        self.inner.set_aside_config()
    }
}

/// A shared counter for one thread.
#[derive(Clone, Default)]
pub struct Counter(Rc<Cell<u32>>);

impl Counter {
    pub fn get(&self) -> u32 {
        self.0.get()
    }

    pub fn add(&self) {
        self.0.set(self.0.get() + 1);
    }
}

/// Builds left to panic in a factory; `ALWAYS` never runs out.
pub const ALWAYS: u32 = u32::MAX;

/// The core's fakes on one call log, shared by every engine a runner builds.
pub struct Fakes {
    pub log: CallLog,
    pub theme: FakeSystemTheme,
    pub wallpaper: FakeWallpaper,
    pub folder: FakePictureFolder,
    pub store: FakeStore,
    pub trigger: Trigger,
    pub builds: Counter,
    /// How many of the next builds panic before returning a platform.
    pub make_panics: Rc<Cell<u32>>,
}

pub type FakePlatform = Platform<FakeSystemTheme, FakeWallpaper, FakePictureFolder, PanicStore<FakeStore>>;

impl Fakes {
    /// The fakes with the given files on disk and the original desktop on screen.
    pub fn new(config: Option<&Config>, state: Option<&State>) -> Self {
        let log = CallLog::new();
        let store = FakeStore::new(&log);
        if let Some(config) = config {
            store.put(StoreFile::Config, &config_bytes(config)).unwrap();
        }
        if let Some(state) = state {
            store.put(StoreFile::State, &state_bytes(state)).unwrap();
        }
        Self {
            theme: FakeSystemTheme::new(&log),
            wallpaper: FakeWallpaper::new(&log, original_desktop()),
            folder: fake_folder(&log),
            store,
            trigger: Trigger::default(),
            builds: Counter::default(),
            make_panics: Rc::new(Cell::new(0)),
            log,
        }
    }

    /// `config` and the default state on disk.
    pub fn with(config: &Config) -> Self {
        Self::new(Some(config), Some(&State::default()))
    }

    /// A runner factory: counts each build, panics while `make_panics` says so, and otherwise
    /// returns new handles to the shared fake models.
    pub fn factory(&self) -> impl FnMut() -> (FakePlatform, TestRandom) + 'static {
        let theme = self.theme.clone();
        let wallpaper = self.wallpaper.clone();
        let folder = self.folder.clone();
        let store = self.store.clone();
        let trigger = self.trigger.clone();
        let builds = self.builds.clone();
        let make_panics = self.make_panics.clone();
        move || {
            builds.add();
            let left = make_panics.get();
            if left > 0 {
                if left != ALWAYS {
                    make_panics.set(left - 1);
                }
                panic!("injected factory panic");
            }
            (
                Platform {
                    theme: theme.clone(),
                    wallpaper: wallpaper.clone(),
                    folder: folder.clone(),
                    store: PanicStore {
                        inner: store.clone(),
                        trigger: trigger.clone(),
                    },
                    autostart: Box::new(yaw_core::fakes::FakeAutostart::new()),
                },
                TestRandom,
            )
        }
    }

    /// Clear the shared log; pending scripted failures stay.
    pub fn take(&self) -> Vec<Call> {
        self.log.take()
    }

    pub fn config_content(&self) -> Option<Vec<u8>> {
        self.store.content(StoreFile::Config)
    }

    pub fn state_content(&self) -> Option<Vec<u8>> {
        self.store.content(StoreFile::State)
    }

    /// state.json on disk, which must load without a notice.
    pub fn state_on_disk(&self) -> State {
        let bytes = self.state_content().expect("state.json exists");
        let loaded = State::load(Some(&bytes));
        assert_eq!(loaded.notice, None, "state.json loads");
        loaded.state
    }
}

/// Every update a runner reports, in order. `panic_first` makes the first calls panic before they
/// record anything.
pub struct Recorder<U> {
    updates: Rc<RefCell<Vec<U>>>,
    calls: Counter,
}

impl<U> Default for Recorder<U> {
    fn default() -> Self {
        Self {
            updates: Rc::new(RefCell::new(Vec::new())),
            calls: Counter::default(),
        }
    }
}

impl<U: 'static> Recorder<U> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn sink(&self) -> impl FnMut(U) + 'static {
        self.sink_panicking(0)
    }

    /// A sink whose first `panics` calls panic.
    pub fn sink_panicking(&self, panics: u32) -> impl FnMut(U) + 'static {
        let updates = self.updates.clone();
        let calls = self.calls.clone();
        move |update| {
            calls.add();
            if calls.get() <= panics {
                panic!("injected report panic");
            }
            updates.borrow_mut().push(update);
        }
    }

    pub fn count(&self) -> usize {
        self.updates.borrow().len()
    }

    /// Every call of the sink, including those that panicked.
    pub fn calls(&self) -> u32 {
        self.calls.get()
    }

    pub fn take_all(&self) -> Vec<U> {
        std::mem::take(&mut self.updates.borrow_mut())
    }
}

impl<U> Recorder<U> {
    /// Look at the last update without needing to copy it.
    pub fn with_last<R>(&self, look: impl FnOnce(&U) -> R) -> R {
        look(self.updates.borrow().last().expect("an update was reported"))
    }
}

// ---------------------------------------------------------------------------------------------
// Temporary folders
// ---------------------------------------------------------------------------------------------

const PREFIX: &str = "yaw-shell-test-";
static NEXT: AtomicU32 = AtomicU32::new(0);

/// A new folder in the temporary folder, owned by one test and removed with everything in it
/// (read-only attributes cleared first) when dropped.
pub struct TempDir {
    root: PathBuf,
}

impl TempDir {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        let base = std::env::temp_dir();
        assert!(base.is_absolute(), "the temporary folder is an absolute path");
        for _ in 0..1000 {
            let number = NEXT.fetch_add(1, Ordering::Relaxed);
            let root = base.join(format!("{PREFIX}{}-{number}", std::process::id()));
            match fs::create_dir(&root) {
                Ok(()) => return Self { root },
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("cannot create a temporary folder: {}", error.kind()),
            }
        }
        panic!("no free temporary folder name");
    }

    /// A path inside the owned folder, which is not created.
    pub fn join(&self, relative: impl AsRef<Path>) -> PathBuf {
        self.root.join(relative)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = writable(&self.root);
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn writable(folder: &Path) -> std::io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if path.is_dir() {
            writable(&path)?;
        } else {
            set_read_only(&path, false);
        }
    }
    Ok(())
}

/// Set or clear a file's read-only attribute (on Windows, the attribute is all this changes).
#[allow(clippy::permissions_set_readonly_false)]
pub fn set_read_only(path: &Path, read_only: bool) {
    let mut permissions = fs::metadata(path).unwrap().permissions();
    permissions.set_readonly(read_only);
    fs::set_permissions(path, permissions).unwrap();
}

/// The file's modification instant as the file system reports it.
pub fn mtime(path: &Path) -> Timestamp {
    let modified = fs::metadata(path).unwrap().modified().unwrap();
    Timestamp::try_from(modified).unwrap()
}

/// Set a file's modification instant explicitly.
pub fn set_mtime(path: &Path, at: Timestamp) {
    let file = fs::File::options().write(true).open(path).unwrap();
    file.set_times(fs::FileTimes::new().set_modified(std::time::SystemTime::try_from(at).unwrap()))
        .unwrap();
}

/// Windows share-mode bits for `OpenOptionsExt::share_mode` (FILE_SHARE_READ, FILE_SHARE_WRITE).
pub const SHARE_READ: u32 = 0x1;
pub const SHARE_WRITE: u32 = 0x2;

/// Open a file the way another program would hold it: readable, with only `share` allowed to others.
#[cfg(windows)]
pub fn hold(path: &Path, share: u32) -> fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    fs::OpenOptions::new()
        .read(true)
        .share_mode(share)
        .open(path)
        .unwrap()
}

// ---------------------------------------------------------------------------------------------
// Engine-thread tests: events, platform probes, clock and source script
// ---------------------------------------------------------------------------------------------

/// What the worker side of a thread test reports to the controller, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The factory ran on this thread.
    Built(ThreadId),
    /// The fake wallpaper's color changed.
    Color(Color),
    /// The probe wallpaper (part of the platform) was dropped on this thread.
    PlatformDropped(ThreadId),
    /// The test apartment guard was released on this thread.
    ApartmentReleased(ThreadId),
    /// An event source was started at the clock's last sample, after this many reports.
    Attempt { at: Timestamp, reports: u64 },
    /// The starter's initial message was enqueued (whether the inbox accepted it).
    Enqueued(bool),
    /// The starter returned, after this many reports.
    StartEnd { reports: u64 },
    /// A started event source was dropped on this thread.
    SourceDropped(ThreadId),
    /// The COM apartment as seen from the factory or from the platform's Drop: (APTTYPE, qualifier).
    Apartment {
        thread: ThreadId,
        kind: i32,
        qualifier: i32,
    },
    ApartmentAtDrop {
        thread: ThreadId,
        kind: i32,
        qualifier: i32,
    },
}

/// Wallpaper probe: forwards to a fake, reports color changes and its own drop.
pub struct ProbeWallpaper {
    pub fake: FakeWallpaper,
    pub events: Sender<Event>,
    pub on_drop: Option<Box<dyn FnOnce()>>,
}

impl DisplayNames for ProbeWallpaper {
    fn display_names(&mut self) -> Result<BTreeMap<DisplayKey, String>, Failure> {
        self.fake.display_names()
    }
}

impl Wallpaper for ProbeWallpaper {
    fn displays(&mut self) -> Result<Vec<DisplayKey>, Failure> {
        self.fake.displays()
    }

    fn current(&mut self) -> Result<OwnBackground, Failure> {
        self.fake.current()
    }

    fn set_picture(&mut self, display: &DisplayKey, picture: &Path) -> Result<(), Failure> {
        self.fake.set_picture(display, picture)
    }

    fn clear_picture(&mut self, display: &DisplayKey) -> Result<(), Failure> {
        self.fake.clear_picture(display)
    }

    fn set_fit(&mut self, fit: Fit) -> Result<(), Failure> {
        self.fake.set_fit(fit)
    }

    fn set_color(&mut self, color: Color) -> Result<(), Failure> {
        self.fake.set_color(color)?;
        let _ = self.events.send(Event::Color(color));
        Ok(())
    }

    fn start_rotation(&mut self, rotation: &WindowsRotation) -> Result<(), Failure> {
        self.fake.start_rotation(rotation)
    }
}

impl Drop for ProbeWallpaper {
    fn drop(&mut self) {
        if let Some(hook) = self.on_drop.take() {
            hook();
        }
        let _ = self.events.send(Event::PlatformDropped(thread::current().id()));
    }
}

pub type ProbePlatform<S> = Platform<FakeSystemTheme, ProbeWallpaper, FakePictureFolder, S>;

/// A platform of new Rc fakes, built on the calling (worker) thread around `store`.
pub fn probe_platform<S: Store>(
    log: &CallLog,
    store: S,
    events: &Sender<Event>,
) -> (ProbePlatform<S>, TestRandom) {
    (
        Platform {
            theme: FakeSystemTheme::new(log),
            wallpaper: ProbeWallpaper {
                fake: FakeWallpaper::new(log, original_desktop()),
                events: events.clone(),
                on_drop: None,
            },
            folder: fake_folder(log),
            store,
            autostart: Box::new(yaw_core::fakes::FakeAutostart::new()),
        },
        TestRandom,
    )
}

/// A thread-test factory over a fake store holding `config`; reports where it runs.
pub fn probe_factory(
    config: &Config,
    events: &Sender<Event>,
) -> impl FnMut() -> (ProbePlatform<FakeStore>, TestRandom) + Send + 'static {
    let config = config.clone();
    let events = events.clone();
    move || {
        let _ = events.send(Event::Built(thread::current().id()));
        let log = CallLog::new();
        let store = fake_store(&log, &config);
        probe_platform(&log, store, &events)
    }
}

/// The apartment guard of the thread tests: reports where and when it is released.
pub struct ApartmentGuard {
    events: Sender<Event>,
}

impl Drop for ApartmentGuard {
    fn drop(&mut self) {
        let _ = self.events.send(Event::ApartmentReleased(thread::current().id()));
    }
}

pub fn test_apartment(
    events: &Sender<Event>,
) -> impl FnOnce() -> std::io::Result<ApartmentGuard> + Send + 'static {
    let events = events.clone();
    move || Ok(ApartmentGuard { events })
}

/// The controller's view of the events, keeping everything already received.
pub struct EventLog {
    rx: Receiver<Event>,
    seen: Vec<Event>,
}

pub fn event_channel() -> (Sender<Event>, EventLog) {
    let (tx, rx) = mpsc::channel();
    (tx, EventLog { rx, seen: Vec::new() })
}

impl EventLog {
    /// Wait (bounded) for the next event matching `wanted`; earlier events are kept.
    pub fn wait(&mut self, what: &str, wanted: impl Fn(&Event) -> bool) -> Event {
        let end = Instant::now() + DEADLINE;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            match self.rx.recv_timeout(left) {
                Ok(event) => {
                    self.seen.push(event.clone());
                    if wanted(&event) {
                        return event;
                    }
                }
                Err(_) => panic!("timed out waiting for {what}"),
            }
        }
    }

    /// Everything received so far, after taking what is already queued (no waiting).
    pub fn seen(&mut self) -> Vec<Event> {
        while let Ok(event) = self.rx.try_recv() {
            self.seen.push(event);
        }
        self.seen.clone()
    }

    /// The start attempts seen so far, with their clock instants.
    pub fn attempts(&mut self) -> Vec<Timestamp> {
        self.seen()
            .iter()
            .filter_map(|event| match event {
                Event::Attempt { at, .. } => Some(*at),
                _ => None,
            })
            .collect()
    }

    pub fn count(&mut self, wanted: impl Fn(&Event) -> bool) -> usize {
        self.seen().iter().filter(|event| wanted(event)).count()
    }

    /// The thread the factory ran on (waits for the first build if it is not seen yet).
    pub fn worker(&mut self) -> ThreadId {
        let built = self.seen().into_iter().find_map(|event| match event {
            Event::Built(id) => Some(id),
            _ => None,
        });
        if let Some(id) = built {
            return id;
        }
        match self.wait("the first build", |event| matches!(event, Event::Built(_))) {
            Event::Built(id) => id,
            _ => panic!("not a build event"),
        }
    }
}

/// The reports of a thread test, each with the number of clock reads at the moment it was made.
pub struct Reports<U> {
    rx: Receiver<(U, u64)>,
}

pub fn report_channel<U>() -> (Sender<(U, u64)>, Reports<U>) {
    let (tx, rx) = mpsc::channel();
    (tx, Reports { rx })
}

impl<U> Reports<U> {
    /// The next report (bounded wait) and the clock reads made before it.
    pub fn next_report(&self) -> (U, u64) {
        match self.rx.recv_timeout(DEADLINE) {
            Ok(report) => report,
            Err(_) => panic!("timed out waiting for a report"),
        }
    }

    /// The reports already made, without waiting.
    pub fn queued(&self) -> Vec<U> {
        let mut out = Vec::new();
        while let Ok((update, _)) = self.rx.try_recv() {
            out.push(update);
        }
        out
    }
}

/// A report hook: counts the report in `control`, then sends it with the clock reads so far.
pub fn reporter<U: Send + 'static>(
    tx: Sender<(U, u64)>,
    control: &Control,
) -> impl FnMut(U) + Send + 'static {
    let control = control.clone();
    move |update| {
        let reads = control.reads();
        control.count_report();
        let _ = tx.send((update, reads));
    }
}

/// Like `reporter`, but the first report waits (bounded) until `gate` releases or disconnects.
pub fn gated_reporter<U: Send + 'static>(
    tx: Sender<(U, u64)>,
    control: &Control,
    gate: Receiver<()>,
) -> impl FnMut(U) + Send + 'static {
    let control = control.clone();
    let mut first = true;
    move |update| {
        let reads = control.reads();
        control.count_report();
        let _ = tx.send((update, reads));
        if first {
            first = false;
            let _ = gate.recv_timeout(DEADLINE);
        }
    }
}

/// One clock event, with the thread it happened on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClockEvent {
    Now { at: ZonedDateTime, thread: ThreadId },
    ZoneChanged { thread: ThreadId },
}

struct ControlState {
    now: ZonedDateTime,
    step: SignedDuration,
    steps_left: u32,
    last: Option<ZonedDateTime>,
    zone_after_change: Option<TimeZone>,
    events: Vec<ClockEvent>,
    reads: u64,
    zone_changes: u64,
    reports: u64,
}

/// The controller's handle on a thread test's clock and report count. The clock returns the
/// controlled time; a stepping clock advances it by `step` after each read, `steps` times, then
/// holds. `zone_changed` records itself and, when configured, moves to another zone.
#[derive(Clone)]
pub struct Control(Arc<(Mutex<ControlState>, Condvar)>);

impl Control {
    pub fn fixed(now: ZonedDateTime) -> Self {
        Self::stepping(now, 0, 0)
    }

    pub fn stepping(start: ZonedDateTime, step_secs: i64, steps: u32) -> Self {
        Self(Arc::new((
            Mutex::new(ControlState {
                now: start,
                step: SignedDuration::from_secs(step_secs),
                steps_left: steps,
                last: None,
                zone_after_change: None,
                events: Vec::new(),
                reads: 0,
                zone_changes: 0,
                reports: 0,
            }),
            Condvar::new(),
        )))
    }

    /// After `zone_changed`, the clock shows the same instants in `zone`.
    pub fn zone_on_change(self, zone: TimeZone) -> Self {
        self.lock().zone_after_change = Some(zone);
        self
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, ControlState> {
        match self.0.0.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }

    /// Set the controlled time (a fixed clock keeps it).
    pub fn set(&self, now: ZonedDateTime) {
        self.lock().now = now;
    }

    /// The clock's read, as the engine thread sees it.
    pub fn read_clock(&self) -> ZonedDateTime {
        let mut state = self.lock();
        let now = state.now.clone();
        if state.steps_left > 0 {
            state.steps_left -= 1;
            state.now = now.checked_add(state.step).unwrap_or_else(|_| now.clone());
        }
        state.last = Some(now.clone());
        state.reads += 1;
        state.events.push(ClockEvent::Now {
            at: now.clone(),
            thread: thread::current().id(),
        });
        self.0.1.notify_all();
        now
    }

    pub fn zone_changed(&self) {
        let mut state = self.lock();
        state.zone_changes += 1;
        if let Some(zone) = state.zone_after_change.clone() {
            state.now = state.now.with_time_zone(zone);
        }
        state.events.push(ClockEvent::ZoneChanged {
            thread: thread::current().id(),
        });
    }

    /// The last time the clock returned (the controlled time if it was never read).
    pub fn last_now(&self) -> ZonedDateTime {
        let state = self.lock();
        state.last.clone().unwrap_or_else(|| state.now.clone())
    }

    pub fn reads(&self) -> u64 {
        self.lock().reads
    }

    pub fn zone_changes(&self) -> u64 {
        self.lock().zone_changes
    }

    pub fn events(&self) -> Vec<ClockEvent> {
        self.lock().events.clone()
    }

    pub fn reports(&self) -> u64 {
        self.lock().reports
    }

    fn count_report(&self) {
        self.lock().reports += 1;
    }

    /// Wait (bounded) until the clock has been read more than `reads` times: the engine thread has
    /// sampled the time again after a report that carried `reads`.
    pub fn wait_reads_above(&self, reads: u64) {
        let end = Instant::now() + DEADLINE;
        let mut state = self.lock();
        while state.reads <= reads {
            let left = end.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "timed out waiting for a clock read");
            state = match self.0.1.wait_timeout(state, left) {
                Ok((guard, _)) => guard,
                Err(poisoned) => poisoned.into_inner().0,
            };
        }
    }
}

/// What one event-source start does.
#[derive(Clone)]
pub enum Start {
    /// The start fails (short-lived).
    Fail,
    /// The start returns a source that runs while the flag is set.
    Run(Arc<AtomicBool>),
}

#[derive(Clone)]
pub struct SourcePlan {
    pub start: Start,
    /// A message the starter sends through its inbox before it returns (an initial lock state).
    pub enqueue: Option<Message>,
}

impl SourcePlan {
    pub fn fail() -> Self {
        Self {
            start: Start::Fail,
            enqueue: None,
        }
    }

    pub fn run(running: &Arc<AtomicBool>) -> Self {
        Self {
            start: Start::Run(running.clone()),
            enqueue: None,
        }
    }

    pub fn sending(mut self, message: Message) -> Self {
        self.enqueue = Some(message);
        self
    }
}

pub fn flag(running: bool) -> Arc<AtomicBool> {
    Arc::new(AtomicBool::new(running))
}

/// The planned starts in order; once used up, every start returns a healthy source.
#[derive(Clone, Default)]
pub struct SourceScript(Arc<Mutex<VecDeque<SourcePlan>>>);

impl SourceScript {
    pub fn new(plans: Vec<SourcePlan>) -> Self {
        Self(Arc::new(Mutex::new(plans.into())))
    }

    pub fn take_next(&self) -> SourcePlan {
        let next = match self.0.lock() {
            Ok(mut plans) => plans.pop_front(),
            Err(poisoned) => poisoned.into_inner().pop_front(),
        };
        next.unwrap_or_else(|| SourcePlan::run(&flag(true)))
    }
}

/// Runs `cleanup` on the value when dropped (also while a failed assertion unwinds), unless the test
/// takes the value back first.
pub struct OnDrop<T, F: FnOnce(T)> {
    value: Option<(T, F)>,
}

impl<T, F: FnOnce(T)> OnDrop<T, F> {
    pub fn new(value: T, cleanup: F) -> Self {
        Self {
            value: Some((value, cleanup)),
        }
    }

    pub fn get(&self) -> &T {
        &self.value.as_ref().expect("the value is still held").0
    }

    pub fn take(mut self) -> T {
        self.value.take().expect("the value is still held").0
    }
}

impl<T, F: FnOnce(T)> Drop for OnDrop<T, F> {
    fn drop(&mut self) {
        if let Some((value, cleanup)) = self.value.take() {
            cleanup(value);
        }
    }
}
