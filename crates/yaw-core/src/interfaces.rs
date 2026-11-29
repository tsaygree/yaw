//! Pure platform contracts. The engine owns ordering, retry policy and problem text.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use jiff::Timestamp;

use crate::appearance::{Color, Fit, Theme};
use crate::state::{DisplayKey, OwnBackground, WindowsRotation};

/// A connected display: its key (as in `Wallpaper::displays`), its reported name and its desktop rectangle in
/// physical pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DisplayPlace {
    /// The display's opaque key.
    pub key: DisplayKey,
    /// The Windows-reported monitor name, if any.
    pub name: Option<String>,
    /// Left edge in desktop coordinates.
    pub left: i32,
    /// Top edge in desktop coordinates.
    pub top: i32,
    /// Width in physical pixels.
    pub width: u32,
    /// Height in physical pixels.
    pub height: u32,
}

/// Connected displays with a Windows-reported monitor name; unnamed displays are omitted.
/// Keys are opaque hashes: monitor paths and other raw display IDs never cross this boundary.
pub trait DisplayNames {
    fn display_names(&mut self) -> Result<BTreeMap<DisplayKey, String>, Failure>;
    /// Connected displays with their reported names and rectangles. Implementations without it have no layout.
    fn display_layout(&mut self) -> Result<Vec<DisplayPlace>, Failure> {
        Err(Failure::lasting(FailureCause::Unsupported))
    }
}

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
    /// Refused pictures are Lasting/Unsupported (cannot show) or Lasting/AccessDenied (cannot read).
    /// Missing pictures are Lasting/NotFound too; the engine distinguishes them from missing displays
    /// using PictureFolder::exists. Temporary platform failures retain ShortLived labels.
    fn set_picture(&mut self, display: &DisplayKey, picture: &Path) -> Result<(), Failure>;
    /// Clear every connected display and stop rotation. An unknown key is Lasting/NotFound.
    fn clear_picture(&mut self, display: &DisplayKey) -> Result<(), Failure>;
    /// Change the global picture fit.
    fn set_fit(&mut self, fit: Fit) -> Result<(), Failure>;
    /// Change the global background color.
    fn set_color(&mut self, color: Color) -> Result<(), Failure>;
    /// Restart Windows' own slideshow from a snapshot, without applying an entire desktop.
    /// The core never passes Spotlight, which no documented call turns on (DESIGN.md §5.4).
    fn start_rotation(&mut self, rotation: &WindowsRotation) -> Result<(), Failure>;
    /// Set one picture on every connected display at once and stop Windows rotation (Span, DESIGN.md
    /// §5.3). The engine calls it only when every connected display is to show `picture`; `displays`
    /// are the displays it sets it for, and an implementation may set it on every connected display.
    /// An empty list changes nothing and succeeds. An unknown key is Lasting/NotFound, and picture
    /// failures are labelled as for `set_picture`. Implementations without such a call set the
    /// picture on each of `displays` in turn, stopping at the first failure.
    fn set_picture_everywhere(&mut self, displays: &[DisplayKey], picture: &Path) -> Result<(), Failure> {
        for display in displays {
            self.set_picture(display, picture)?;
        }
        Ok(())
    }
}

/// Queries pictures without choosing supported extensions.
pub trait PictureFolder {
    /// Return files in unspecified order, including descendants only when requested.
    /// Real traversal skips descendant links/junctions and hidden/system entries, and bounds depth
    /// to eight descendant levels. Unreadable subfolders are skipped. The selected root may itself
    /// be a link or hidden/system. No extension filtering is done here.
    /// A missing folder is Lasting/NotFound.
    fn scan(&mut self, folder: &Path, subfolders: bool) -> Result<Vec<PathBuf>, Failure>;
    /// Ask whether a picture file exists: absence is false, access/query errors are failures.
    fn exists(&mut self, file: &Path) -> Result<bool, Failure>;
    /// Probe the container header and frame-0 size without decoding pixels. Success does not
    /// guarantee complete decoding or wallpaper application. Missing files are Lasting/NotFound;
    /// invalid/empty headers, missing decoders and decoders that fail to start are
    /// Lasting/Unsupported. Other IO/temporary failures retain their labels.
    fn check(&mut self, picture: &Path) -> Result<PictureFormat, Failure>;
    /// Ask whether Windows' WebP decoder works now. A decoder that is installed but fails to start is
    /// FailsToStart, not a failure; a failure means Windows couldn't be asked.
    fn webp_decoder(&mut self) -> Result<WebpDecoder, Failure>;
}

/// A background drawn at a display's size into one of YAW's drawn files (DESIGN.md §5.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Drawn {
    /// A picture with its own fit and empty-space color.
    Picture { path: PathBuf, fit: Fit, fill: Color },
    /// A solid color.
    Color(Color),
}

/// Why a drawing failed: its source picture (labelled as the header check labels it), or the output (the
/// display's size, the drawn file).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawFailure {
    Picture(Failure),
    Output(Failure),
}

/// Draws pictures and colors per display (DESIGN.md §5.3). Each display has two drawn files used in turn.
pub trait Drawing {
    /// Draw at `display`'s current size into the one of its two drawn files that isn't `shown` (the display's
    /// picture as last read), replacing that file's earlier content, and return the file's path. A display that
    /// isn't connected is Output(Lasting/NotFound).
    fn draw(
        &mut self,
        display: &DisplayKey,
        drawing: &Drawn,
        shown: Option<&Path>,
    ) -> Result<PathBuf, DrawFailure>;
    /// Whether `picture` is one of YAW's drawn files (no I/O).
    fn is_drawn(&self, picture: &Path) -> bool;
}

/// Container recognized by content, independently of the filename suffix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PictureFormat {
    /// JPEG container.
    Jpeg,
    /// PNG container.
    Png,
    /// Windows bitmap container.
    Bmp,
    /// GIF container.
    Gif,
    /// TIFF container.
    Tiff,
    /// WebP container, when a decoder is available.
    Webp,
    /// JPEG XR/WMP, conservatively treated as HDR without measuring pixel dynamic range.
    JpegXr,
    /// Another decoded container; this does not make it a supported picture format.
    Other,
}

/// Whether Windows' WebP decoder works (DESIGN.md §6.3). Works is also the value when YAW couldn't ask,
/// so each WebP picture is then tried like any other picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum WebpDecoder {
    /// A WebP decoder is installed and starts.
    #[default]
    Works,
    /// No WebP decoder is installed.
    Missing,
    /// A WebP decoder is installed but fails to start.
    FailsToStart,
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

/// The per-user entry that starts YAW when the user signs in.
pub trait Autostart {
    /// Register YAW (`true`), replacing an earlier entry's command, or remove the entry (`false`).
    /// Removing an absent entry succeeds.
    fn set(&mut self, on: bool) -> Result<(), Failure>;
}
