#![cfg(windows)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! One picture on every display, without the desktop (DESIGN.md §5.2, §5.3): Windows'
//! `set_picture_everywhere` checks the picture before it looks up any display or touches the desktop,
//! with the same labels as `set_picture`.
//!
//! Nothing here changes the real desktop: every picture given is refused before the display lookup,
//! the display key is made up, and every picture and folder is generated in an owned temporary folder.

mod common;
#[path = "common/wic.rs"]
mod wic;

use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use common::{TempDir, by_default};
use yaw_core::interfaces::{Failure, FailureCause};

fn lasting(cause: FailureCause) -> Failure {
    Failure::lasting(cause)
}

/// A key no connected display has.
fn unknown_display() -> yaw_core::state::DisplayKey {
    yaw_core::state::DisplayKey("0000000000000000".to_owned())
}

/// `path` with a NUL and a suffix appended, as UTF-16.
fn with_nul(path: &Path, suffix: &str) -> PathBuf {
    let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    wide.push(0);
    wide.extend(suffix.encode_utf16());
    PathBuf::from(OsString::from_wide(&wide))
}

#[test]
fn set_picture_everywhere_refuses_a_picture_before_touching_the_desktop() {
    use yaw_core::interfaces::Wallpaper;
    use yaw_windows::wallpaper::WindowsWallpaper;

    let mut dir = TempDir::new();
    let text = dir.file("text.png", b"not a picture, only text");
    // A deny entry on a file alone leaves it readable: deny the folder that holds the picture.
    let folder = dir.dir("denied");
    let denied = folder.join("denied.png");
    wic::png(&denied, 4, 3, [0x10, 0x20, 0x30, 0xff]);
    dir.deny(&folder);
    assert_eq!(
        std::fs::File::open(&denied)
            .and_then(|mut file| std::io::Read::read(&mut file, &mut [0u8; 8]))
            .map_err(|error| error.kind()),
        Err(std::io::ErrorKind::PermissionDenied),
        "the deny entry is in effect"
    );
    assert_eq!(
        yaw_windows::picture::format(&denied),
        Err(lasting(FailureCause::AccessDenied)),
        "the existing picture check refuses it"
    );
    let mut wallpaper: WindowsWallpaper = by_default();
    let displays = [unknown_display()];

    // The display is unknown, so no call can reach the desktop; the picture's own label comes
    // first, which shows the picture is checked before any display is looked up.
    assert_eq!(
        wallpaper.set_picture_everywhere(&displays, &dir.join("missing.png")),
        Err(lasting(FailureCause::NotFound)),
        "missing"
    );
    assert_eq!(
        wallpaper.set_picture_everywhere(&displays, &text),
        Err(lasting(FailureCause::Unsupported)),
        "text"
    );
    assert_eq!(
        wallpaper.set_picture_everywhere(&displays, &denied),
        Err(lasting(FailureCause::AccessDenied)),
        "denied"
    );
    assert_eq!(
        wallpaper.set_picture_everywhere(&displays, &with_nul(&text, "x.png")),
        Err(lasting(FailureCause::NotFound)),
        "NUL"
    );
}
