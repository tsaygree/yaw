//! Windows filesystem queries without extension filtering or link traversal, and YAW's drawn files: each
//! display has two in YAW's drawing folder, used in turn (DESIGN.md §5.3).
use crate::{failure::from_io, picture};
use std::fs;
use std::os::windows::{ffi::OsStrExt, fs::MetadataExt};
use std::path::{Path, PathBuf};
use yaw_core::interfaces::{
    DrawFailure, Drawing, Drawn, Failure, FailureCause, PictureFolder, PictureFormat, WebpDecoder,
};
use yaw_core::state::DisplayKey;

/// Maximum descendant directory level (root files are level zero).
pub const MAX_DEPTH: usize = 8;

pub(crate) fn has_nul(path: &Path) -> bool {
    path.as_os_str().encode_wide().any(|unit| unit == 0)
}

/// Folder adapter; COM interfaces never outlive individual operations. It draws only with a drawing folder
/// (`drawing_into`); the default draws nothing.
#[derive(Debug, Default, Clone)]
pub struct WindowsPictureFolder {
    drawn: Option<PathBuf>,
}

impl WindowsPictureFolder {
    /// An adapter that draws into `folder`, which it creates when it draws.
    pub fn drawing_into(folder: PathBuf) -> Self {
        Self { drawn: Some(folder) }
    }
}

/// The drawn file of `display` in `folder`: `<key>-a.png`, or `<key>-b.png` when the display shows the
/// `-a` file now (`shown`, compared ignoring ASCII case).
pub fn drawn_file(folder: &Path, display: &DisplayKey, shown: Option<&Path>) -> PathBuf {
    let first = folder.join(format!("{}-a.png", display.0));
    if shown.is_some_and(|shown| shown.as_os_str().eq_ignore_ascii_case(first.as_os_str())) {
        folder.join(format!("{}-b.png", display.0))
    } else {
        first
    }
}

fn collect(folder: &Path, depth: usize, recursive: bool, files: &mut Vec<PathBuf>) -> Result<(), Failure> {
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if depth == 0 => return Err(from_io(&error)),
        Err(_) => return Ok(()),
    };
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) if depth == 0 => return Err(from_io(&error)),
            Err(_) => break,
        };
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_symlink() {
            continue;
        }
        let Ok(metadata) = entry.metadata() else { continue };
        if metadata.file_attributes() & (0x2 | 0x4) != 0 {
            continue;
        }
        let path = folder.join(entry.file_name());
        if kind.is_file() {
            files.push(path);
        } else if kind.is_dir() && recursive && depth < MAX_DEPTH {
            collect(&path, depth + 1, recursive, files)?;
        }
    }
    Ok(())
}

impl PictureFolder for WindowsPictureFolder {
    fn scan(&mut self, folder: &Path, subfolders: bool) -> Result<Vec<PathBuf>, Failure> {
        if has_nul(folder) {
            return Err(Failure::lasting(FailureCause::NotFound));
        }
        let mut files = Vec::new();
        collect(folder, 0, subfolders, &mut files)?;
        Ok(files)
    }
    fn exists(&mut self, file: &Path) -> Result<bool, Failure> {
        if has_nul(file) {
            return Ok(false);
        }
        match fs::metadata(file) {
            Ok(metadata) => Ok(metadata.is_file()),
            Err(error) => {
                let failure = from_io(&error);
                if failure == Failure::lasting(FailureCause::NotFound) {
                    Ok(false)
                } else {
                    Err(failure)
                }
            }
        }
    }
    fn check(&mut self, picture: &Path) -> Result<PictureFormat, Failure> {
        picture::format(picture)
    }
    fn webp_decoder(&mut self) -> Result<WebpDecoder, Failure> {
        crate::capability::webp_decoder()
    }
}

impl Drawing for WindowsPictureFolder {
    fn draw(
        &mut self,
        display: &DisplayKey,
        drawing: &Drawn,
        shown: Option<&Path>,
    ) -> Result<PathBuf, DrawFailure> {
        let output = |error: &std::io::Error| DrawFailure::Output(from_io(error));
        let Some(folder) = &self.drawn else {
            return Err(DrawFailure::Output(Failure::lasting(FailureCause::Unsupported)));
        };
        let size = crate::wallpaper::monitor_size(display).map_err(DrawFailure::Output)?;
        let bytes = picture::draw(drawing, size)?;
        fs::create_dir_all(folder).map_err(|error| output(&error))?;
        let file = drawn_file(folder, display, shown);
        let mut temporary = file.clone().into_os_string();
        temporary.push(".tmp");
        let temporary = PathBuf::from(temporary);
        fs::write(&temporary, &bytes).map_err(|error| output(&error))?;
        fs::rename(&temporary, &file).map_err(|error| output(&error))?;
        Ok(file)
    }

    fn is_drawn(&self, picture: &Path) -> bool {
        self.drawn.as_ref().is_some_and(|folder| {
            picture
                .parent()
                .is_some_and(|parent| parent.as_os_str().eq_ignore_ascii_case(folder.as_os_str()))
        })
    }
}
