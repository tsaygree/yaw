//! Raw named-file storage with flushed temporary replacements.
use jiff::Timestamp;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::PathBuf;
use yaw_core::interfaces::{Failure, FailureCause, Store, StoreFile};
use yaw_windows::failure::from_io;

pub struct FileStore {
    folder: PathBuf,
}

impl FileStore {
    pub fn new(folder: PathBuf) -> Self {
        Self { folder }
    }

    fn path(&self, file: StoreFile) -> PathBuf {
        self.folder.join(match file {
            StoreFile::Config => "config.json",
            StoreFile::State => "state.json",
        })
    }
}

fn rename_failure(error: &io::Error) -> Failure {
    if error.kind() == io::ErrorKind::PermissionDenied {
        Failure::short_lived(FailureCause::NotReady)
    } else {
        from_io(error)
    }
}

fn optional<T>(result: io::Result<T>) -> Result<Option<T>, Failure> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(from_io(&error)),
    }
}

impl Store for FileStore {
    fn read(&mut self, file: StoreFile) -> Result<Option<Vec<u8>>, Failure> {
        optional(fs::read(self.path(file)))
    }

    fn write(&mut self, file: StoreFile, content: &[u8]) -> Result<(), Failure> {
        let destination = self.path(file);
        let temporary = destination.with_extension("json.tmp");
        let result = (|| {
            fs::create_dir_all(&self.folder).map_err(|error| from_io(&error))?;
            {
                let mut output = File::create(&temporary).map_err(|error| from_io(&error))?;
                output.write_all(content).map_err(|error| from_io(&error))?;
                output.sync_all().map_err(|error| from_io(&error))?;
            }
            fs::rename(&temporary, destination).map_err(|error| rename_failure(&error))
        })();
        if result.is_err() {
            let _ = fs::remove_file(temporary);
        }
        result
    }

    fn modified(&mut self, file: StoreFile) -> Result<Option<Timestamp>, Failure> {
        optional(fs::metadata(self.path(file)).and_then(|metadata| metadata.modified()))?
            .map(|time| Timestamp::try_from(time).map_err(|_| Failure::lasting(FailureCause::Other)))
            .transpose()
    }

    fn set_aside_config(&mut self) -> Result<(), Failure> {
        fs::rename(
            self.path(StoreFile::Config),
            self.folder.join("config.broken.json"),
        )
        .map_err(|error| rename_failure(&error))
    }
}
