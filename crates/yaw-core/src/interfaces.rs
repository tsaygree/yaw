//! Pure platform contracts. The engine owns ordering, retry policy and problem text.

use std::path::{Path, PathBuf};

use jiff::Timestamp;

use crate::appearance::{Color, Fit, Theme};
use crate::state::{DisplayKey, OwnBackground, WindowsRotation};

/// Whether retrying can help without an external change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FailureKind {
    /// A retry may help.
    ShortLived,
    /// External conditions must change.
    Lasting,
}

/// A platform-neutral cause, without text, paths or OS error codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FailureCause {
    /// The requested resource is absent.
    NotFound,
    /// Access was refused.
    AccessDenied,
    /// The operation is unsupported.
    Unsupported,
    /// The platform is not ready.
    NotReady,
    /// Another cause.
    Other,
}

/// A platform label; the core chooses retry and reporting behavior.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Failure {
    /// Whether retrying may help.
    pub kind: FailureKind,
    /// The platform-neutral cause.
    pub cause: FailureCause,
}

impl Failure {
    /// Label the supplied cause as potentially helped by a retry.
    pub const fn short_lived(cause: FailureCause) -> Self {
        Self {
            kind: FailureKind::ShortLived,
            cause,
        }
    }

    /// Label the supplied cause as requiring an external change.
    pub const fn lasting(cause: FailureCause) -> Self {
        Self {
            kind: FailureKind::Lasting,
            cause,
        }
    }
}

/// A named persisted file, without exposing its location.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StoreFile {
    /// config.json.
    Config,
    /// state.json.
    State,
}

/// Applies the system and application theme together.
pub trait SystemTheme {
    /// Change both theme settings and notify running applications.
    fn apply(&mut self, theme: Theme) -> Result<(), Failure>;
}

/// Small desktop operations; the engine determines their order.
///
/// Change calls return Ok only once `current` would reflect the change, unless Windows or the user
/// changed it again. The Windows implementation waits a bounded time and returns a ShortLived
/// failure if confirmation is unavailable. Err does not promise rollback of an OS operation.
/// The fake applies changes synchronously and scripted errors leave its model unchanged.
pub trait Wallpaper {
    /// List connected display keys.
    fn displays(&mut self) -> Result<Vec<DisplayKey>, Failure>;
    /// Read connected displays' pictures (None means color only), shared fit/color and active rotation.
    fn current(&mut self) -> Result<OwnBackground, Failure>;
    /// Set one connected display's picture and stop Windows rotation; unknown keys are Lasting/NotFound.
    fn set_picture(&mut self, display: &DisplayKey, picture: &Path) -> Result<(), Failure>;
    /// Clear one connected display's picture and stop rotation; unknown keys are Lasting/NotFound.
    fn clear_picture(&mut self, display: &DisplayKey) -> Result<(), Failure>;
    /// Change the global picture fit.
    fn set_fit(&mut self, fit: Fit) -> Result<(), Failure>;
    /// Change the global background color.
    fn set_color(&mut self, color: Color) -> Result<(), Failure>;
    /// Restore a Windows slideshow or Spotlight snapshot, without applying an entire desktop.
    fn start_rotation(&mut self, rotation: &WindowsRotation) -> Result<(), Failure>;
}

/// Queries pictures without choosing supported extensions.
pub trait PictureFolder {
    /// Return files in unspecified order, including descendants only when requested.
    /// Real traversal skips links/junctions and limits depth. No extension filtering is done here.
    /// A missing folder is Lasting/NotFound.
    fn scan(&mut self, folder: &Path, subfolders: bool) -> Result<Vec<PathBuf>, Failure>;
    /// Ask whether a picture file exists: absence is false, access/query errors are failures.
    fn exists(&mut self, file: &Path) -> Result<bool, Failure>;
}

/// Raw named-file storage, without parsing JSON or skipping equal writes.
pub trait Store {
    /// Read all bytes; a missing file is Ok(None).
    fn read(&mut self, file: StoreFile) -> Result<Option<Vec<u8>>, Failure>;
    /// Atomically replace all bytes; crash safety belongs to the platform/shell implementation.
    fn write(&mut self, file: StoreFile, content: &[u8]) -> Result<(), Failure>;
    /// Read the modification instant; a missing file is Ok(None).
    fn modified(&mut self, file: StoreFile) -> Result<Option<Timestamp>, Failure>;
    /// Move config.json to config.broken.json, replacing it and removing config.json.
    /// A missing config is Lasting/NotFound.
    fn set_aside_config(&mut self) -> Result<(), Failure>;
}
