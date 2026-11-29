//! Shared, synchronous in-memory models for tests. Helpers neither log nor consume failures.

use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use jiff::Timestamp;

use crate::appearance::{Color, Fit, Theme};
use crate::interfaces::{
    Autostart, DisplayNames, DisplayPlace, DrawFailure, Drawing, Drawn, Failure, FailureCause, PictureFolder,
    PictureFormat, Store, StoreFile, SystemTheme, Wallpaper, WebpDecoder,
};
use crate::state::{DisplayKey, OwnBackground, WindowsRotation};

/// The fake drawing's synthetic folder; nothing is written anywhere.
pub const DRAWN_FOLDER: &str = "C:/Users/you/AppData/Local/Yaw/Rendered";

/// The fake's drawn file of `display`: `<DRAWN_FOLDER>/<key>-a.png`, or `-b.png` when `second`.
pub fn drawn_path(display: &DisplayKey, second: bool) -> PathBuf {
    Path::new(DRAWN_FOLDER).join(format!("{}-{}.png", display.0, if second { "b" } else { "a" }))
}

/// An interface operation, used to select a failure queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    /// Read connected display names.
    DisplayNames,
    /// Read the connected displays' layout.
    DisplayLayout,
    /// Apply a theme.
    ApplyTheme,
    /// List displays.
    Displays,
    /// Read the desktop.
    Current,
    /// Set a picture.
    SetPicture,
    /// Clear a picture.
    ClearPicture,
    /// Set the global fit.
    SetFit,
    /// Set the global color.
    SetColor,
    /// Start Windows rotation.
    StartRotation,
    /// Scan a folder.
    Scan,
    /// Query picture existence.
    Exists,
    /// Probe a picture header.
    Check,
    /// Read stored bytes.
    Read,
    /// Write stored bytes.
    Write,
    /// Query a modification stamp.
    Modified,
    /// Move config into broken content.
    SetAsideConfig,
    /// Ask about the WebP decoder.
    WebpDecoder,
    /// Draw a display's background.
    Draw,
    /// Set one picture on every display.
    SetPictureEverywhere,
}

/// An owned snapshot of one interface call's arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Call {
    /// Connected-display names query.
    DisplayNames,
    /// Connected-display layout query.
    DisplayLayout,
    /// Requested theme.
    ApplyTheme(Theme),
    /// Connected-display query.
    Displays,
    /// Desktop query.
    Current,
    /// Per-display picture change.
    SetPicture {
        /// Connected display key.
        display: DisplayKey,
        /// Requested picture.
        picture: PathBuf,
    },
    /// Per-display picture removal.
    ClearPicture {
        /// Connected display key.
        display: DisplayKey,
    },
    /// Requested global fit.
    SetFit(Fit),
    /// Requested global color.
    SetColor(Color),
    /// Requested Windows rotation snapshot.
    StartRotation(WindowsRotation),
    /// Folder query.
    Scan {
        /// Requested folder.
        folder: PathBuf,
        /// Whether descendants are included.
        subfolders: bool,
    },
    /// Picture existence query.
    Exists(PathBuf),
    /// Picture header query.
    Check(PathBuf),
    /// Named-file read.
    Read(StoreFile),
    /// Named-file write; inspect final bytes through FakeStore::content.
    Write(StoreFile),
    /// Named-file modification query.
    Modified(StoreFile),
    /// Config set-aside request.
    SetAsideConfig,
    /// WebP decoder query.
    WebpDecoder,
    /// A display's background drawn into a drawn file.
    Draw {
        /// Connected display key.
        display: DisplayKey,
        /// What is drawn.
        drawing: Drawn,
        /// The display's picture as last read.
        shown: Option<PathBuf>,
    },
    /// One picture on every display.
    SetPictureEverywhere {
        /// The displays it is set for.
        displays: Vec<DisplayKey>,
        /// Requested picture.
        picture: PathBuf,
    },
}

impl Call {
    /// Return the operation selecting this call's script.
    pub fn op(&self) -> Op {
        match self {
            Self::DisplayNames => Op::DisplayNames,
            Self::DisplayLayout => Op::DisplayLayout,
            Self::ApplyTheme(_) => Op::ApplyTheme,
            Self::Displays => Op::Displays,
            Self::Current => Op::Current,
            Self::SetPicture { .. } => Op::SetPicture,
            Self::ClearPicture { .. } => Op::ClearPicture,
            Self::SetFit(_) => Op::SetFit,
            Self::SetColor(_) => Op::SetColor,
            Self::StartRotation(_) => Op::StartRotation,
            Self::Scan { .. } => Op::Scan,
            Self::Exists(_) => Op::Exists,
            Self::Check(_) => Op::Check,
            Self::Read(_) => Op::Read,
            Self::Write(_) => Op::Write,
            Self::Modified(_) => Op::Modified,
            Self::SetAsideConfig => Op::SetAsideConfig,
            Self::WebpDecoder => Op::WebpDecoder,
            Self::Draw { .. } => Op::Draw,
            Self::SetPictureEverywhere { .. } => Op::SetPictureEverywhere,
        }
    }
}

#[derive(Debug, Default)]
struct LogState {
    calls: Vec<Call>,
    failures: Vec<(Op, VecDeque<Failure>)>,
}

/// A cloneable shared call history and operation-specific FIFO failure scripts.
#[derive(Debug, Clone, Default)]
pub struct CallLog(Rc<RefCell<LogState>>);

impl CallLog {
    /// Create an empty history and scripts.
    pub fn new() -> Self {
        Self::default()
    }

    /// Snapshot all calls, oldest first.
    pub fn calls(&self) -> Vec<Call> {
        self.0.borrow().calls.clone()
    }

    /// Remove recorded calls while retaining all pending failures.
    pub fn take(&self) -> Vec<Call> {
        std::mem::take(&mut self.0.borrow_mut().calls)
    }

    /// Queue one failure for the next matching operation, after earlier matching failures.
    pub fn fail_next(&self, op: Op, failure: Failure) {
        let mut state = self.0.borrow_mut();
        if let Some((_, queue)) = state.failures.iter_mut().find(|(key, _)| *key == op) {
            queue.push_back(failure);
        } else {
            state.failures.push((op, VecDeque::from([failure])));
        }
    }

    fn record(&self, call: Call) -> Result<(), Failure> {
        let mut state = self.0.borrow_mut();
        let op = call.op();
        state.calls.push(call);
        let failure = state
            .failures
            .iter_mut()
            .find(|(key, _)| *key == op)
            .and_then(|(_, queue)| queue.pop_front());
        match failure {
            Some(failure) => Err(failure),
            None => Ok(()),
        }
    }
}

/// Shared theme model, initially unset.
#[derive(Debug, Clone)]
pub struct FakeSystemTheme {
    log: CallLog,
    theme: Rc<RefCell<Option<Theme>>>,
}

impl FakeSystemTheme {
    /// Create an unset theme sharing the supplied log.
    pub fn new(log: &CallLog) -> Self {
        Self {
            log: log.clone(),
            theme: Rc::new(RefCell::new(None)),
        }
    }

    /// Read the last successfully applied theme.
    pub fn theme(&self) -> Option<Theme> {
        *self.theme.borrow()
    }
}

impl SystemTheme for FakeSystemTheme {
    fn apply(&mut self, theme: Theme) -> Result<(), Failure> {
        self.log.record(Call::ApplyTheme(theme))?;
        *self.theme.borrow_mut() = Some(theme);
        Ok(())
    }
}

/// A display rectangle: left, top, width, height.
type Rect = (i32, i32, u32, u32);

/// Shared desktop model; picture-map keys are the connected displays.
#[derive(Debug, Clone)]
pub struct FakeWallpaper {
    log: CallLog,
    desktop: Rc<RefCell<OwnBackground>>,
    names: Rc<RefCell<BTreeMap<DisplayKey, String>>>,
    places: Rc<RefCell<BTreeMap<DisplayKey, Rect>>>,
}

impl FakeWallpaper {
    /// Create a desktop model sharing the supplied log.
    pub fn new(log: &CallLog, desktop: OwnBackground) -> Self {
        Self {
            log: log.clone(),
            desktop: Rc::new(RefCell::new(desktop)),
            names: Rc::new(RefCell::new(BTreeMap::new())),
            places: Rc::new(RefCell::new(BTreeMap::new())),
        }
    }

    /// Snapshot the entire desktop without logging.
    pub fn desktop(&self) -> OwnBackground {
        self.desktop.borrow().clone()
    }

    /// Model an external desktop or connected-display change without logging.
    pub fn set_desktop(&self, desktop: OwnBackground) {
        *self.desktop.borrow_mut() = desktop;
    }

    /// Replace reported names without logging; disconnected names remain stored.
    pub fn set_names(&self, names: BTreeMap<DisplayKey, String>) {
        *self.names.borrow_mut() = names;
    }

    /// Set a display's desktop rectangle without logging; kept for disconnected keys too.
    pub fn set_place(&self, display: &DisplayKey, left: i32, top: i32, width: u32, height: u32) {
        self.places
            .borrow_mut()
            .insert(display.clone(), (left, top, width, height));
    }

    fn change_picture(&self, display: &DisplayKey, picture: Option<PathBuf>) -> Result<(), Failure> {
        let mut desktop = self.desktop.borrow_mut();
        let current = desktop
            .pictures
            .get_mut(display)
            .ok_or(Failure::lasting(FailureCause::NotFound))?;
        *current = picture;
        desktop.rotation = None;
        Ok(())
    }
}

impl DisplayNames for FakeWallpaper {
    fn display_names(&mut self) -> Result<BTreeMap<DisplayKey, String>, Failure> {
        self.log.record(Call::DisplayNames)?;
        let desktop = self.desktop.borrow();
        Ok(self
            .names
            .borrow()
            .iter()
            .filter(|(key, _)| desktop.pictures.contains_key(*key))
            .map(|(key, name)| (key.clone(), name.clone()))
            .collect())
    }

    fn display_layout(&mut self) -> Result<Vec<DisplayPlace>, Failure> {
        self.log.record(Call::DisplayLayout)?;
        let desktop = self.desktop.borrow();
        let names = self.names.borrow();
        let places = self.places.borrow();
        Ok(desktop
            .pictures
            .keys()
            .enumerate()
            .map(|(index, key)| {
                let default = (
                    i32::try_from(index).unwrap_or(i32::MAX).saturating_mul(1920),
                    0,
                    1920,
                    1080,
                );
                let (left, top, width, height) = places.get(key).copied().unwrap_or(default);
                DisplayPlace {
                    key: key.clone(),
                    name: names.get(key).cloned(),
                    left,
                    top,
                    width,
                    height,
                }
            })
            .collect())
    }
}

impl Wallpaper for FakeWallpaper {
    fn displays(&mut self) -> Result<Vec<DisplayKey>, Failure> {
        self.log.record(Call::Displays)?;
        Ok(self.desktop.borrow().pictures.keys().cloned().collect())
    }

    fn current(&mut self) -> Result<OwnBackground, Failure> {
        self.log.record(Call::Current)?;
        Ok(self.desktop())
    }

    fn set_picture(&mut self, display: &DisplayKey, picture: &Path) -> Result<(), Failure> {
        self.log.record(Call::SetPicture {
            display: display.clone(),
            picture: picture.to_path_buf(),
        })?;
        self.change_picture(display, Some(picture.to_path_buf()))
    }

    fn clear_picture(&mut self, display: &DisplayKey) -> Result<(), Failure> {
        self.log.record(Call::ClearPicture {
            display: display.clone(),
        })?;
        let mut desktop = self.desktop.borrow_mut();
        if !desktop.pictures.contains_key(display) {
            return Err(Failure::lasting(FailureCause::NotFound));
        }
        // Windows can only expose its shared solid color by clearing every display.
        for picture in desktop.pictures.values_mut() {
            *picture = None;
        }
        desktop.rotation = None;
        Ok(())
    }

    fn set_fit(&mut self, fit: Fit) -> Result<(), Failure> {
        self.log.record(Call::SetFit(fit))?;
        self.desktop.borrow_mut().fit = fit;
        Ok(())
    }

    fn set_color(&mut self, color: Color) -> Result<(), Failure> {
        self.log.record(Call::SetColor(color))?;
        self.desktop.borrow_mut().color = color;
        Ok(())
    }

    fn start_rotation(&mut self, rotation: &WindowsRotation) -> Result<(), Failure> {
        self.log.record(Call::StartRotation(rotation.clone()))?;
        self.desktop.borrow_mut().rotation = Some(rotation.clone());
        Ok(())
    }

    fn set_picture_everywhere(&mut self, displays: &[DisplayKey], picture: &Path) -> Result<(), Failure> {
        self.log.record(Call::SetPictureEverywhere {
            displays: displays.to_vec(),
            picture: picture.to_path_buf(),
        })?;
        if displays.is_empty() {
            return Ok(());
        }
        let mut desktop = self.desktop.borrow_mut();
        if displays
            .iter()
            .any(|display| !desktop.pictures.contains_key(display))
        {
            return Err(Failure::lasting(FailureCause::NotFound));
        }
        // A null monitor ID sets every connected display, listed or not.
        for current in desktop.pictures.values_mut() {
            *current = Some(picture.to_path_buf());
        }
        desktop.rotation = None;
        Ok(())
    }
}

/// Synthetic folder lists, without traversal, validation or case folding.
#[derive(Debug, Clone)]
pub struct FakePictureFolder {
    log: CallLog,
    folders: Rc<RefCell<BTreeMap<PathBuf, Vec<PathBuf>>>>,
    checks: Rc<RefCell<BTreeMap<PathBuf, Result<PictureFormat, Failure>>>>,
    existence: Rc<RefCell<BTreeMap<PathBuf, bool>>>,
    webp: Rc<RefCell<Result<WebpDecoder, Failure>>>,
    draw_failures: Rc<RefCell<BTreeMap<PathBuf, VecDeque<Failure>>>>,
}

impl FakePictureFolder {
    /// Create an empty folder model sharing the supplied log.
    pub fn new(log: &CallLog) -> Self {
        Self {
            log: log.clone(),
            folders: Rc::new(RefCell::new(BTreeMap::new())),
            checks: Rc::new(RefCell::new(BTreeMap::new())),
            existence: Rc::new(RefCell::new(BTreeMap::new())),
            webp: Rc::new(RefCell::new(Ok(WebpDecoder::Works))),
            draw_failures: Rc::new(RefCell::new(BTreeMap::new())),
        }
    }

    /// Set the WebP decoder answer without logging; every clone sees it.
    pub fn set_webp_decoder(&self, answer: Result<WebpDecoder, Failure>) {
        *self.webp.borrow_mut() = answer;
    }

    /// Set a header result without logging, scripting failures or adding a file to a folder.
    pub fn set_check(&self, picture: &Path, result: Result<PictureFormat, Failure>) {
        self.checks.borrow_mut().insert(picture.to_path_buf(), result);
    }

    /// Override existence without changing scans, probes or the call log; None removes it.
    pub fn set_exists(&self, file: &Path, exists: Option<bool>) {
        match exists {
            Some(exists) => {
                self.existence.borrow_mut().insert(file.to_path_buf(), exists);
            }
            None => {
                self.existence.borrow_mut().remove(file);
            }
        }
    }

    /// Add or replace a folder's synthetic file list, in its supplied order.
    pub fn put(&self, folder: &Path, files: Vec<PathBuf>) {
        self.folders.borrow_mut().insert(folder.to_path_buf(), files);
    }

    /// Remove only this folder list; files in another list remain known.
    pub fn remove(&self, folder: &Path) {
        self.folders.borrow_mut().remove(folder);
    }

    /// Queue a source failure for the next draws of `Drawn::Picture { path: picture, .. }`, FIFO per picture,
    /// without logging.
    pub fn fail_draw_picture(&self, picture: &Path, failure: Failure) {
        self.draw_failures
            .borrow_mut()
            .entry(picture.to_path_buf())
            .or_default()
            .push_back(failure);
    }
}

impl Drawing for FakePictureFolder {
    fn draw(
        &mut self,
        display: &DisplayKey,
        drawing: &Drawn,
        shown: Option<&Path>,
    ) -> Result<PathBuf, DrawFailure> {
        self.log
            .record(Call::Draw {
                display: display.clone(),
                drawing: drawing.clone(),
                shown: shown.map(Path::to_path_buf),
            })
            .map_err(DrawFailure::Output)?;
        if let Drawn::Picture { path, .. } = drawing
            && let Some(failure) = self
                .draw_failures
                .borrow_mut()
                .get_mut(path)
                .and_then(VecDeque::pop_front)
        {
            return Err(DrawFailure::Picture(failure));
        }
        let second = shown == Some(drawn_path(display, false).as_path());
        Ok(drawn_path(display, second))
    }

    fn is_drawn(&self, picture: &Path) -> bool {
        picture.parent() == Some(Path::new(DRAWN_FOLDER))
    }
}

impl PictureFolder for FakePictureFolder {
    fn webp_decoder(&mut self) -> Result<WebpDecoder, Failure> {
        self.log.record(Call::WebpDecoder)?;
        *self.webp.borrow()
    }

    fn check(&mut self, picture: &Path) -> Result<PictureFormat, Failure> {
        self.log.record(Call::Check(picture.to_path_buf()))?;
        if let Some(result) = self.checks.borrow().get(picture) {
            return *result;
        }
        if self
            .folders
            .borrow()
            .values()
            .any(|files| files.iter().any(|file| file == picture))
        {
            Ok(PictureFormat::Jpeg)
        } else {
            Err(Failure::lasting(FailureCause::NotFound))
        }
    }

    fn scan(&mut self, folder: &Path, subfolders: bool) -> Result<Vec<PathBuf>, Failure> {
        self.log.record(Call::Scan {
            folder: folder.to_path_buf(),
            subfolders,
        })?;
        let folders = self.folders.borrow();
        let files = folders
            .get(folder)
            .ok_or(Failure::lasting(FailureCause::NotFound))?;
        Ok(files
            .iter()
            .filter(|file| subfolders || file.parent() == Some(folder))
            .cloned()
            .collect())
    }

    fn exists(&mut self, file: &Path) -> Result<bool, Failure> {
        self.log.record(Call::Exists(file.to_path_buf()))?;
        if let Some(exists) = self.existence.borrow().get(file) {
            return Ok(*exists);
        }
        Ok(self
            .folders
            .borrow()
            .values()
            .any(|files| files.iter().any(|known| known == file)))
    }
}

#[derive(Debug, Default)]
struct StoreState {
    files: BTreeMap<StoreFile, (Vec<u8>, Timestamp)>,
    broken: Option<Vec<u8>>,
    counter: u32,
}

impl StoreState {
    fn replace(&mut self, file: StoreFile, content: &[u8]) -> Result<(), Failure> {
        let failure = Failure::lasting(FailureCause::Other);
        let counter = self.counter.checked_add(1).ok_or(failure)?;
        let stamp = Timestamp::from_second(i64::from(counter)).map_err(|_| failure)?;
        self.files.insert(file, (content.to_vec(), stamp));
        self.counter = counter;
        Ok(())
    }
}

/// Named byte files with deterministic stamps allocated from one shared counter.
#[derive(Debug, Clone)]
pub struct FakeStore {
    log: CallLog,
    state: Rc<RefCell<StoreState>>,
}

impl FakeStore {
    /// Create empty files and broken content, with a zero stamp counter.
    pub fn new(log: &CallLog) -> Self {
        Self {
            log: log.clone(),
            state: Rc::new(RefCell::new(StoreState::default())),
        }
    }

    /// Model a fixture or hand edit, allocating a stamp without logging or consuming scripts.
    /// Exhaustion returns Lasting/Other without changing the model.
    pub fn put(&self, file: StoreFile, content: &[u8]) -> Result<(), Failure> {
        self.state.borrow_mut().replace(file, content)
    }

    /// Remove bytes and stamp without changing broken content or resetting the counter.
    pub fn remove(&self, file: StoreFile) {
        self.state.borrow_mut().files.remove(&file);
    }

    /// Snapshot a file's bytes without logging.
    pub fn content(&self, file: StoreFile) -> Option<Vec<u8>> {
        self.state
            .borrow()
            .files
            .get(&file)
            .map(|(bytes, _)| bytes.clone())
    }

    /// Snapshot the bytes most recently set aside, without logging.
    pub fn broken(&self) -> Option<Vec<u8>> {
        self.state.borrow().broken.clone()
    }
}

impl Store for FakeStore {
    fn read(&mut self, file: StoreFile) -> Result<Option<Vec<u8>>, Failure> {
        self.log.record(Call::Read(file))?;
        Ok(self.content(file))
    }

    fn write(&mut self, file: StoreFile, content: &[u8]) -> Result<(), Failure> {
        self.log.record(Call::Write(file))?;
        self.state.borrow_mut().replace(file, content)
    }

    fn modified(&mut self, file: StoreFile) -> Result<Option<Timestamp>, Failure> {
        self.log.record(Call::Modified(file))?;
        Ok(self.state.borrow().files.get(&file).map(|(_, stamp)| *stamp))
    }

    fn set_aside_config(&mut self) -> Result<(), Failure> {
        self.log.record(Call::SetAsideConfig)?;
        let mut state = self.state.borrow_mut();
        let (bytes, _) = state
            .files
            .remove(&StoreFile::Config)
            .ok_or(Failure::lasting(FailureCause::NotFound))?;
        state.broken = Some(bytes);
        Ok(())
    }
}

/// Shared start-with-Windows entry, initially absent. It keeps its own call record and FIFO one-shot failure
/// script, outside the cross-interface [`CallLog`], so the engine's call at every start leaves call-log assertions
/// unchanged. Every call is recorded before failure/model handling; a scripted failure leaves the entry unchanged.
#[derive(Debug, Clone, Default)]
pub struct FakeAutostart(Rc<RefCell<AutostartModel>>);

#[derive(Debug, Default)]
struct AutostartModel {
    registered: bool,
    calls: Vec<bool>,
    failures: VecDeque<Failure>,
}

impl FakeAutostart {
    /// Create an absent entry with no calls and no scripted failures.
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether the entry is registered now.
    pub fn registered(&self) -> bool {
        self.0.borrow().registered
    }

    /// Every `set` argument in call order, failed calls included.
    pub fn calls(&self) -> Vec<bool> {
        self.0.borrow().calls.clone()
    }

    /// Queue one failure for the next `set`, after earlier queued failures.
    pub fn fail_next(&self, failure: Failure) {
        self.0.borrow_mut().failures.push_back(failure);
    }

    /// Unlogged helper: an entry left by an earlier run (`true`) or none (`false`).
    pub fn put(&self, on: bool) {
        self.0.borrow_mut().registered = on;
    }
}

impl Autostart for FakeAutostart {
    fn set(&mut self, on: bool) -> Result<(), Failure> {
        let mut model = self.0.borrow_mut();
        model.calls.push(on);
        if let Some(failure) = model.failures.pop_front() {
            return Err(failure);
        }
        model.registered = on;
        Ok(())
    }
}
