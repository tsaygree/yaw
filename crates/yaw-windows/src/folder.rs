//! Windows filesystem queries without extension filtering or link traversal.
use crate::{failure::from_io, picture};
use std::fs;
use std::os::windows::{ffi::OsStrExt, fs::MetadataExt};
use std::path::{Path, PathBuf};
use yaw_core::interfaces::{Failure, FailureCause, PictureFolder, PictureFormat, WebpDecoder};

/// Maximum descendant directory level (root files are level zero).
pub const MAX_DEPTH: usize = 8;

pub(crate) fn has_nul(path: &Path) -> bool {
    path.as_os_str().encode_wide().any(|unit| unit == 0)
}

/// Stateless folder adapter; COM interfaces never outlive individual operations.
#[derive(Debug, Default)]
pub struct WindowsPictureFolder;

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
