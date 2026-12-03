//! Shared fixtures of the engine tests (DESIGN.md §4.2, §6): the fakes behind small forwarding
//! wrappers, synthetic configurations, desktops, times and call-log helpers.
//!
//! Only existing APIs are used at module level. The engine itself is named only inside the macros
//! below, which expand inside each test function, so a test file that uses them still stands alone
//! while the engine does not exist. All data is synthetic: display keys are made up, paths are
//! placeholders never touched on disk, zones are UTC or fixed offsets.

#![allow(dead_code, unused_macros)]

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use jiff::tz::{self, TimeZone};
use jiff::{SignedDuration, Timestamp, ZonedDateTime};
use yaw_core::appearance::{Color, Fit, Theme};
use yaw_core::config::{Background, Config, Interval, LoadOutcome, Mode, Schedule, Source, TimeOfDay};
use yaw_core::fakes::{Call, CallLog, FakePictureFolder, FakeStore, FakeSystemTheme, FakeWallpaper, Op};
use yaw_core::interfaces::{DisplayNames, Failure, PictureFormat, Store, StoreFile, Wallpaper};
use yaw_core::problems::BackgroundSetting;
use yaw_core::slideshow::Random;
use yaw_core::state::{DisplayKey, OwnBackground, State, WindowsRotation};

// ---------------------------------------------------------------------------------------------
// Engine macros (the engine's names are imported where they expand)
// ---------------------------------------------------------------------------------------------

/// Start an engine on the world's fakes (clones of the shared handles) at `now`.
macro_rules! start {
    ($world:expr, $now:expr) => {{
        use yaw_core::engine::{Capabilities, Engine, Platform};
        Engine::start(
            Platform {
                theme: $world.theme.clone(),
                wallpaper: $world.wallpaper.clone(),
                folder: $world.folder.clone(),
                store: $world.store.clone(),
                autostart: Box::new(yaw_core::fakes::FakeAutostart::new()),
            },
            $world.random.clone(),
            Capabilities {
                hdr: $world.hdr,
                ..Capabilities::default()
            },
            &$now,
        )
    }};
}

/// The problems the engine shows now, in list order.
macro_rules! shown {
    ($engine:expr) => {
        $engine
            .problems()
            .current()
            .cloned()
            .collect::<Vec<yaw_core::problems::Problem>>()
    };
}

/// The notifications the shell would show now (window closed).
macro_rules! notified {
    ($engine:expr) => {
        $engine.take_notifications(false)
    };
}

// ---------------------------------------------------------------------------------------------
// Names, paths, colors
// ---------------------------------------------------------------------------------------------

pub fn key(name: &str) -> DisplayKey {
    DisplayKey(name.to_string())
}

pub fn a() -> DisplayKey {
    key("A")
}

pub fn b() -> DisplayKey {
    key("B")
}

pub fn path(text: &str) -> PathBuf {
    PathBuf::from(text)
}

/// The user's own pictures (registered, so they exist).
pub const OWN: &str = "C:/Users/you/Own";
pub const U: &str = "C:/Users/you/Own/mine.jpg";
pub const U2: &str = "C:/Users/you/Own/other.jpg";
pub const U3: &str = "C:/Users/you/Own/third.jpg";

/// The default slideshow folders and the single picture's folder.
pub const DAY: &str = "C:/Users/you/Pictures/Day";
pub const NIGHT: &str = "C:/Users/you/Pictures/Night";
pub const SINGLE: &str = "C:/Users/you/Pictures/Single";
pub const P: &str = "C:/Users/you/Pictures/Single/sun.jpg";

pub fn day(name: &str) -> PathBuf {
    path(&format!("{DAY}/{name}"))
}

pub fn night(name: &str) -> PathBuf {
    path(&format!("{NIGHT}/{name}"))
}

/// The user's original shared values, distinct from every value YAW applies.
pub const ORIG_FIT: Fit = Fit::Center;
pub const ORIG_COLOR: Color = Color::rgb(0x12, 0x34, 0x56);

/// A single picture's fit and fill.
pub const PIC_FIT: Fit = Fit::Fit;
pub const PIC_FILL: Color = Color::rgb(0x20, 0x21, 0x22);

/// A picture slideshow's fit and fill.
pub const SLIDE_FIT: Fit = Fit::Stretch;
pub const SLIDE_FILL: Color = Color::rgb(0x30, 0x31, 0x32);

pub const C_LIGHT: Color = Color::rgb(0xAA, 0xBB, 0xCC);
pub const C_DARK: Color = Color::rgb(0x11, 0x22, 0x33);
pub const C_NEW: Color = Color::rgb(0x44, 0x55, 0x66);
pub const C_OTHER: Color = Color::rgb(0x77, 0x88, 0x99);

pub fn light() -> BackgroundSetting {
    BackgroundSetting::shared(Theme::Light)
}

pub fn dark() -> BackgroundSetting {
    BackgroundSetting::shared(Theme::Dark)
}

// ---------------------------------------------------------------------------------------------
// Time (UTC unless a fixed offset is asked for; no zone database)
// ---------------------------------------------------------------------------------------------

pub fn ts(instant: &str) -> Timestamp {
    instant.parse().unwrap()
}

/// `time` ("HH:MM" or "HH:MM:SS") on 2026-11-14, in UTC.
pub fn at(time: &str) -> ZonedDateTime {
    on("2026-11-14", time)
}

/// `time` on the next day, 2026-11-15, in UTC.
pub fn next_day(time: &str) -> ZonedDateTime {
    on("2026-11-15", time)
}

pub fn on(date: &str, time: &str) -> ZonedDateTime {
    let time = if time.len() == 5 {
        format!("{time}:00")
    } else {
        time.to_string()
    };
    ts(&format!("{date}T{time}Z")).to_zoned_datetime(TimeZone::UTC)
}

/// The same instant in a fixed zone `hours` ahead of UTC.
pub fn in_offset(now: &ZonedDateTime, hours: i8) -> ZonedDateTime {
    now.timestamp()
        .to_zoned_datetime(TimeZone::fixed(tz::offset(hours)))
}

pub fn plus_secs(now: &ZonedDateTime, seconds: i64) -> ZonedDateTime {
    now.checked_add(SignedDuration::from_secs(seconds)).unwrap()
}

pub fn plus_mins(now: &ZonedDateTime, minutes: i64) -> ZonedDateTime {
    plus_secs(now, minutes * 60)
}

// ---------------------------------------------------------------------------------------------
// Configurations
// ---------------------------------------------------------------------------------------------

/// Light 08:00, Dark 17:00.
pub fn schedule() -> Schedule {
    Schedule {
        light_start: TimeOfDay::new(8, 0).unwrap(),
        dark_start: TimeOfDay::new(17, 0).unwrap(),
    }
}

/// The base configuration: the test schedule, both themes on "Don't change".
pub fn config() -> Config {
    Config {
        schedule: schedule(),
        ..Config::default()
    }
}

/// `config` with `theme`'s background replaced.
pub fn set_bg(mut config: Config, theme: Theme, background: Background) -> Config {
    match theme {
        Theme::Light => config.light.background = background,
        Theme::Dark => config.dark.background = background,
    }
    config
}

pub fn own_bg() -> Background {
    Background::defaults(Theme::Light)
}

pub fn color_bg(value: Color) -> Background {
    let mut background = Background::defaults(Theme::Light);
    background.source = Source::Color;
    background.mode = Mode::Single;
    background.color.value = value;
    background
}

pub fn picture_bg(picture: &str) -> Background {
    let mut background = Background::defaults(Theme::Light);
    background.source = Source::Picture;
    background.mode = Mode::Single;
    background.picture.path = Some(path(picture));
    background.picture.fit = PIC_FIT;
    background.picture.fill = PIC_FILL;
    background
}

/// A five-minute, in-order picture slideshow of `folder`.
pub fn slides_bg(folder: &str) -> Background {
    let mut background = Background::defaults(Theme::Light);
    background.source = Source::Picture;
    background.mode = Mode::Slideshow;
    background.picture_slideshow.folder = Some(path(folder));
    background.picture_slideshow.interval_minutes = Interval::new(5).unwrap();
    background.picture_slideshow.fit = SLIDE_FIT;
    background.picture_slideshow.fill = SLIDE_FILL;
    background
}

/// A five-minute, in-order color slideshow.
pub fn color_slides_bg(colors: &[Color]) -> Background {
    let mut background = Background::defaults(Theme::Light);
    background.source = Source::Color;
    background.mode = Mode::Slideshow;
    background.color_slideshow.colors = colors.to_vec();
    background.color_slideshow.interval_minutes = Interval::new(5).unwrap();
    background
}

/// Light and Dark with distinct solid colors.
pub fn colors_config() -> Config {
    set_bg(
        set_bg(config(), Theme::Light, color_bg(C_LIGHT)),
        Theme::Dark,
        color_bg(C_DARK),
    )
}

pub fn config_bytes(config: &Config) -> Vec<u8> {
    config.to_json().unwrap().into_bytes()
}

pub fn state_bytes(state: &State) -> Vec<u8> {
    state.to_json().unwrap().into_bytes()
}

// ---------------------------------------------------------------------------------------------
// Desktops
// ---------------------------------------------------------------------------------------------

/// Display A showing the user's picture U with the user's original fit and color.
pub fn original_desktop() -> OwnBackground {
    OwnBackground {
        pictures: BTreeMap::from([(a(), Some(path(U)))]),
        fit: ORIG_FIT,
        color: ORIG_COLOR,
        rotation: None,
    }
}

/// Displays A (U) and B (U2) with the user's original fit and color.
pub fn two_displays() -> OwnBackground {
    OwnBackground {
        pictures: BTreeMap::from([(a(), Some(path(U))), (b(), Some(path(U2)))]),
        fit: ORIG_FIT,
        color: ORIG_COLOR,
        rotation: None,
    }
}

pub fn windows_slideshow() -> WindowsRotation {
    WindowsRotation::Slideshow {
        folder: path("C:/Users/you/Rotation"),
        interval_ms: 600_000,
        shuffle: true,
    }
}

// ---------------------------------------------------------------------------------------------
// Deterministic randomness
// ---------------------------------------------------------------------------------------------

/// Cycles through its values; an empty list always gives zero.
#[derive(Debug, Clone, Default)]
pub struct TestRandom {
    values: Vec<u64>,
    next: usize,
}

impl TestRandom {
    pub fn new(values: &[u64]) -> Self {
        Self {
            values: values.to_vec(),
            next: 0,
        }
    }
}

impl Random for TestRandom {
    fn next_u64(&mut self) -> u64 {
        let value = if self.values.is_empty() {
            0
        } else {
            self.values[self.next % self.values.len()]
        };
        self.next += 1;
        value
    }
}

// ---------------------------------------------------------------------------------------------
// Forwarding wrappers
// ---------------------------------------------------------------------------------------------

/// One successful write, with its bytes and its place in the shared call log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Written {
    pub file: StoreFile,
    pub bytes: Vec<u8>,
    pub index: usize,
}

#[derive(Debug, Default)]
struct StoreScript {
    targets: Vec<(Op, StoreFile, Failure)>,
    writes: Vec<Written>,
}

/// Forwards to the shared FakeStore; fails a chosen operation on a chosen file (the call is still
/// logged) and records each successful write with its call-log index.
#[derive(Debug, Clone)]
pub struct TestStore {
    pub fake: FakeStore,
    log: CallLog,
    script: Rc<RefCell<StoreScript>>,
}

impl TestStore {
    fn arm(&self, op: Op, file: StoreFile) {
        let mut script = self.script.borrow_mut();
        if let Some(index) = script
            .targets
            .iter()
            .position(|(target_op, target_file, _)| *target_op == op && *target_file == file)
        {
            let (_, _, failure) = script.targets.remove(index);
            self.log.fail_next(op, failure);
        }
    }
}

impl Store for TestStore {
    fn read(&mut self, file: StoreFile) -> Result<Option<Vec<u8>>, Failure> {
        self.arm(Op::Read, file);
        self.fake.read(file)
    }

    fn write(&mut self, file: StoreFile, content: &[u8]) -> Result<(), Failure> {
        self.arm(Op::Write, file);
        let result = self.fake.write(file, content);
        if result.is_ok() {
            let index = self.log.calls().len().saturating_sub(1);
            self.script.borrow_mut().writes.push(Written {
                file,
                bytes: content.to_vec(),
                index,
            });
        }
        result
    }

    fn modified(&mut self, file: StoreFile) -> Result<Option<Timestamp>, Failure> {
        self.arm(Op::Modified, file);
        self.fake.modified(file)
    }

    fn set_aside_config(&mut self) -> Result<(), Failure> {
        self.fake.set_aside_config()
    }
}

/// Forwards to the shared FakeWallpaper; fails SetPicture of a chosen display (the call is still
/// logged), so other displays of the same message succeed.
#[derive(Debug, Clone)]
pub struct TestWallpaper {
    pub fake: FakeWallpaper,
    log: CallLog,
    targets: Rc<RefCell<Vec<(DisplayKey, Failure)>>>,
}

impl DisplayNames for TestWallpaper {
    fn display_names(&mut self) -> Result<BTreeMap<DisplayKey, String>, Failure> {
        self.fake.display_names()
    }
}

impl Wallpaper for TestWallpaper {
    fn displays(&mut self) -> Result<Vec<DisplayKey>, Failure> {
        self.fake.displays()
    }

    fn current(&mut self) -> Result<OwnBackground, Failure> {
        self.fake.current()
    }

    fn set_picture(&mut self, display: &DisplayKey, picture: &Path) -> Result<(), Failure> {
        let mut targets = self.targets.borrow_mut();
        if let Some(index) = targets.iter().position(|(target, _)| target == display) {
            let (_, failure) = targets.remove(index);
            self.log.fail_next(Op::SetPicture, failure);
        }
        drop(targets);
        self.fake.set_picture(display, picture)
    }

    fn clear_picture(&mut self, display: &DisplayKey) -> Result<(), Failure> {
        self.fake.clear_picture(display)
    }

    fn set_fit(&mut self, fit: Fit) -> Result<(), Failure> {
        self.fake.set_fit(fit)
    }

    fn set_color(&mut self, color: Color) -> Result<(), Failure> {
        self.fake.set_color(color)
    }

    fn start_rotation(&mut self, rotation: &WindowsRotation) -> Result<(), Failure> {
        self.fake.start_rotation(rotation)
    }
}

// ---------------------------------------------------------------------------------------------
// The world: every fake on one call log
// ---------------------------------------------------------------------------------------------

pub struct World {
    pub log: CallLog,
    pub theme: FakeSystemTheme,
    pub wallpaper: TestWallpaper,
    pub folder: FakePictureFolder,
    pub store: TestStore,
    pub random: TestRandom,
    pub hdr: bool,
}

impl World {
    /// The fakes with the given files and desktop. The user's own pictures, the slideshow folders
    /// (Day: a.jpg, b.jpg; Night: c.jpg, d.jpg) and the single picture are registered.
    pub fn new(config: Option<&Config>, state: Option<&State>, desktop: OwnBackground) -> Self {
        let log = CallLog::new();
        let folder = FakePictureFolder::new(&log);
        folder.put(&path(OWN), vec![path(U), path(U2), path(U3)]);
        folder.put(&path(DAY), vec![day("a.jpg"), day("b.jpg")]);
        folder.put(&path(NIGHT), vec![night("c.jpg"), night("d.jpg")]);
        folder.put(&path(SINGLE), vec![path(P)]);
        let fake_store = FakeStore::new(&log);
        if let Some(config) = config {
            fake_store.put(StoreFile::Config, &config_bytes(config)).unwrap();
        }
        if let Some(state) = state {
            fake_store.put(StoreFile::State, &state_bytes(state)).unwrap();
        }
        Self {
            theme: FakeSystemTheme::new(&log),
            wallpaper: TestWallpaper {
                fake: FakeWallpaper::new(&log, desktop),
                log: log.clone(),
                targets: Rc::new(RefCell::new(Vec::new())),
            },
            folder,
            store: TestStore {
                fake: fake_store,
                log: log.clone(),
                script: Rc::new(RefCell::new(StoreScript::default())),
            },
            random: TestRandom::default(),
            hdr: false,
            log,
        }
    }

    /// The default fixture: `config`, the default state and the original desktop.
    pub fn with(config: &Config) -> Self {
        Self::new(Some(config), Some(&State::default()), original_desktop())
    }

    /// `config`, `state` and `desktop` already on disk and on screen.
    pub fn seeded(config: &Config, state: &State, desktop: OwnBackground) -> Self {
        Self::new(Some(config), Some(state), desktop)
    }

    pub fn calls(&self) -> Vec<Call> {
        self.log.calls()
    }

    /// Clear the shared log (pending failures stay) and the recorded writes.
    pub fn take(&self) -> Vec<Call> {
        self.store.script.borrow_mut().writes.clear();
        self.log.take()
    }

    pub fn fail(&self, op: Op, failure: Failure) {
        self.log.fail_next(op, failure);
    }

    /// Fail the next `op` (Read, Write or Modified) on `file` only.
    pub fn fail_store(&self, op: Op, file: StoreFile, failure: Failure) {
        self.store.script.borrow_mut().targets.push((op, file, failure));
    }

    /// Fail the next SetPicture of `display` only.
    pub fn fail_set_picture_on(&self, display: &DisplayKey, failure: Failure) {
        self.wallpaper
            .targets
            .borrow_mut()
            .push((display.clone(), failure));
    }

    pub fn put_config(&self, config: &Config) {
        self.store
            .fake
            .put(StoreFile::Config, &config_bytes(config))
            .unwrap();
    }

    pub fn put_config_bytes(&self, bytes: &[u8]) {
        self.store.fake.put(StoreFile::Config, bytes).unwrap();
    }

    pub fn config_content(&self) -> Option<Vec<u8>> {
        self.store.fake.content(StoreFile::Config)
    }

    /// config.json on disk, which must load cleanly.
    pub fn config_on_disk(&self) -> Config {
        let bytes = self.config_content().expect("config.json exists");
        let loaded = Config::load(Some(&bytes));
        assert_eq!(loaded.outcome, LoadOutcome::Loaded, "config.json loads");
        assert!(loaded.problems.is_empty(), "config.json has no invalid value");
        loaded.config
    }

    /// state.json on disk, which must load without a notice.
    pub fn state_on_disk(&self) -> State {
        let bytes = self
            .store
            .fake
            .content(StoreFile::State)
            .expect("state.json exists");
        let loaded = State::load(Some(&bytes));
        assert_eq!(loaded.notice, None, "state.json loads");
        loaded.state
    }

    /// Every successful state.json write since the last `take`, with its call-log index.
    pub fn state_writes(&self) -> Vec<(usize, State)> {
        self.store
            .script
            .borrow()
            .writes
            .iter()
            .filter(|written| written.file == StoreFile::State)
            .map(|written| {
                let loaded = State::load(Some(&written.bytes));
                assert_eq!(loaded.notice, None, "written state.json loads");
                (written.index, loaded.state)
            })
            .collect()
    }

    pub fn desktop(&self) -> OwnBackground {
        self.wallpaper.fake.desktop()
    }

    pub fn set_desktop(&self, desktop: OwnBackground) {
        self.wallpaper.fake.set_desktop(desktop);
    }

    pub fn set_check(&self, picture: &Path, result: Result<PictureFormat, Failure>) {
        self.folder.set_check(picture, result);
    }
}

// ---------------------------------------------------------------------------------------------
// Call-log helpers
// ---------------------------------------------------------------------------------------------

/// Wallpaper calls that change the desktop.
pub fn is_mutation(call: &Call) -> bool {
    matches!(
        call,
        Call::SetPicture { .. }
            | Call::ClearPicture { .. }
            | Call::SetFit(_)
            | Call::SetColor(_)
            | Call::StartRotation(_)
    )
}

pub fn mutations(calls: &[Call]) -> Vec<Call> {
    calls.iter().filter(|call| is_mutation(call)).cloned().collect()
}

pub fn themes(calls: &[Call]) -> Vec<Theme> {
    calls
        .iter()
        .filter_map(|call| match call {
            Call::ApplyTheme(theme) => Some(*theme),
            _ => None,
        })
        .collect()
}

pub fn count(calls: &[Call], wanted: &Call) -> usize {
    calls.iter().filter(|call| *call == wanted).count()
}

pub fn count_op(calls: &[Call], op: Op) -> usize {
    calls.iter().filter(|call| call.op() == op).count()
}

pub fn index(calls: &[Call], wanted: &Call) -> usize {
    calls
        .iter()
        .position(|call| call == wanted)
        .unwrap_or_else(|| panic!("{wanted:?} in {calls:?}"))
}

pub fn first_op(calls: &[Call], op: Op) -> Option<usize> {
    calls.iter().position(|call| call.op() == op)
}

pub fn last_op(calls: &[Call], op: Op) -> Option<usize> {
    calls.iter().rposition(|call| call.op() == op)
}

pub fn first_mutation(calls: &[Call]) -> Option<usize> {
    calls.iter().position(is_mutation)
}

pub fn last_mutation(calls: &[Call]) -> Option<usize> {
    calls.iter().rposition(is_mutation)
}

pub fn set_picture(display: &DisplayKey, picture: &Path) -> Call {
    Call::SetPicture {
        display: display.clone(),
        picture: picture.to_path_buf(),
    }
}

pub fn clear_picture(display: &DisplayKey) -> Call {
    Call::ClearPicture {
        display: display.clone(),
    }
}

pub fn scan(folder: &str, subfolders: bool) -> Call {
    Call::Scan {
        folder: path(folder),
        subfolders,
    }
}

/// Assert `wanted` appear in `calls` in this order (other calls may come between).
pub fn assert_in_order(calls: &[Call], wanted: &[Call]) {
    let mut from = 0;
    for call in wanted {
        match calls.iter().skip(from).position(|c| c == call) {
            Some(offset) => from += offset + 1,
            None => panic!("{call:?} after position {from} in {calls:?}"),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Several displays and per-display settings (DESIGN.md §6.7)
// ---------------------------------------------------------------------------------------------

use yaw_core::config::{DisplaySettings, DisplayTheme, Spread};
use yaw_core::state::{AppliedBackground, Shown, SlideshowState, ThemeSlideshows};

/// A third synthetic display.
pub fn c() -> DisplayKey {
    key("C")
}

/// Displays A (U), B (U2) and C (U3) with the user's original fit and color.
pub fn three_displays() -> OwnBackground {
    OwnBackground {
        pictures: BTreeMap::from([(a(), Some(path(U))), (b(), Some(path(U2))), (c(), Some(path(U3)))]),
        fit: ORIG_FIT,
        color: ORIG_COLOR,
        rotation: None,
    }
}

/// A desktop with these displays' pictures and the given shared fit and color.
pub fn desktop_of(pictures: &[(DisplayKey, Option<&str>)], fit: Fit, color: Color) -> OwnBackground {
    OwnBackground {
        pictures: pictures
            .iter()
            .map(|(display, picture)| (display.clone(), picture.map(path)))
            .collect(),
        fit,
        color,
        rotation: None,
    }
}

/// `display`'s own settings of `theme`.
pub fn own_setting(display: &DisplayKey, theme: Theme) -> BackgroundSetting {
    BackgroundSetting {
        theme,
        display: Some(display.clone()),
    }
}

/// `config` with `display`'s own `theme` background set (Some) or removed (None). The entry is
/// created when missing and kept (with its name) when both themes become None.
pub fn set_own(
    mut config: Config,
    display: &DisplayKey,
    theme: Theme,
    background: Option<Background>,
) -> Config {
    let entry = config.displays.entry(display.clone()).or_insert(DisplaySettings {
        name: None,
        light: None,
        dark: None,
    });
    let value = background.map(|background| DisplayTheme { background });
    match theme {
        Theme::Light => entry.light = value,
        Theme::Dark => entry.dark = value,
    }
    config
}

/// `config` with `display`'s entry named `name` (created without own settings when missing).
pub fn set_name(mut config: Config, display: &DisplayKey, name: &str) -> Config {
    config
        .displays
        .entry(display.clone())
        .or_insert(DisplaySettings {
            name: None,
            light: None,
            dark: None,
        })
        .name = Some(name.to_string());
    config
}

/// `config` with `theme`'s picture and color slideshow spreads.
pub fn set_spread(mut config: Config, theme: Theme, picture: Spread, color: Spread) -> Config {
    let settings = match theme {
        Theme::Light => &mut config.light,
        Theme::Dark => &mut config.dark,
    };
    settings.spread.picture_slideshow = picture;
    settings.spread.color_slideshow = color;
    config
}

/// A position showing `item` since `at`, with an empty bag.
pub fn shown_since<T>(item: T, at: &ZonedDateTime) -> SlideshowState<T> {
    SlideshowState {
        current: Some(Shown {
            item,
            at: at.timestamp(),
        }),
        bag: Vec::new(),
    }
}

/// `display`'s positions for `theme` (None when the state has no entry for the display).
pub fn display_slot(state: &State, display: &DisplayKey, theme: Theme) -> Option<ThemeSlideshows> {
    state.slideshows.displays.get(display).map(|set| match theme {
        Theme::Light => set.light.clone(),
        Theme::Dark => set.dark.clone(),
    })
}

/// `display`'s picture position for `theme`, None without an entry.
pub fn picture_slot(state: &State, display: &DisplayKey, theme: Theme) -> Option<SlideshowState<PathBuf>> {
    display_slot(state, display, theme).map(|slot| slot.picture)
}

/// `display`'s color position for `theme`, None without an entry.
pub fn color_slot(state: &State, display: &DisplayKey, theme: Theme) -> Option<SlideshowState<Color>> {
    display_slot(state, display, theme).map(|slot| slot.color)
}

/// The shared positions for `theme`.
pub fn shared_slot(state: &State, theme: Theme) -> ThemeSlideshows {
    match theme {
        Theme::Light => state.slideshows.shared.light.clone(),
        Theme::Dark => state.slideshows.shared.dark.clone(),
    }
}

/// A requested picture value.
pub fn applied_picture(picture: &Path, fit: Fit, fill: Color) -> AppliedBackground {
    AppliedBackground::Picture {
        path: picture.to_path_buf(),
        fit,
        fill,
    }
}

/// A requested color value.
pub fn applied_color(value: Color) -> AppliedBackground {
    AppliedBackground::Color { value }
}

/// The last-applied value of `display` (None when absent).
pub fn last_of(state: &State, display: &DisplayKey) -> Option<AppliedBackground> {
    state.last_applied.backgrounds.get(display).cloned()
}

/// Every SetPicture call, in order.
pub fn set_pictures_of(calls: &[Call]) -> Vec<Call> {
    calls
        .iter()
        .filter(|call| matches!(call, Call::SetPicture { .. }))
        .cloned()
        .collect()
}

/// Whether any call is a global fit/color change, a clear or a rotation start.
pub fn global_calls(calls: &[Call]) -> Vec<Call> {
    calls
        .iter()
        .filter(|call| {
            matches!(
                call,
                Call::SetFit(_) | Call::SetColor(_) | Call::ClearPicture { .. } | Call::StartRotation(_)
            )
        })
        .cloned()
        .collect()
}

/// Every call of the wallpaper aimed at `display`.
pub fn calls_on(calls: &[Call], display: &DisplayKey) -> Vec<Call> {
    calls
        .iter()
        .filter(|call| match call {
            Call::SetPicture { display: d, .. } | Call::ClearPicture { display: d } => d == display,
            _ => false,
        })
        .cloned()
        .collect()
}
