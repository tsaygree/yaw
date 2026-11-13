//! Test-only file system helpers: an owned temporary folder that cleans up after itself, and the
//! fixture commands (junctions, attributes, deny entries) it undoes. No test lives here.
//!
//! Every target that includes this module uses only part of it.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::fs;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU32, Ordering};

/// The name prefix of every folder these helpers create in the temporary folder.
const PREFIX: &str = "yaw-test-";

/// Windows' hidden and system attribute bits.
pub const HIDDEN: u32 = 0x2;
pub const SYSTEM: u32 = 0x4;

/// Everyone, by its well-known SID, for icacls.
const EVERYONE: &str = "*S-1-1-0";

static NEXT: AtomicU32 = AtomicU32::new(0);

/// A new folder in the temporary folder, owned by one test. Dropping it undoes the deny entries
/// and attributes it set, removes its junctions without following them, then removes the folder.
pub struct TempDir {
    base: PathBuf,
    root: PathBuf,
    junctions: Vec<PathBuf>,
    denied: Vec<PathBuf>,
    marked: Vec<PathBuf>,
}

impl TempDir {
    /// Create a uniquely named folder, retrying on a name collision.
    pub fn new() -> Self {
        let base = std::env::temp_dir();
        assert!(base.is_absolute(), "the temporary folder is an absolute path");
        for _ in 0..1000 {
            let number = NEXT.fetch_add(1, Ordering::Relaxed);
            let root = base.join(format!("{PREFIX}{}-{number}", std::process::id()));
            match fs::create_dir(&root) {
                Ok(()) => {
                    return Self {
                        base,
                        root,
                        junctions: Vec::new(),
                        denied: Vec::new(),
                        marked: Vec::new(),
                    };
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("cannot create a temporary folder: {error}"),
            }
        }
        panic!("no free temporary folder name");
    }

    /// The owned folder.
    pub fn path(&self) -> &Path {
        &self.root
    }

    /// A path inside the owned folder, which is not created.
    pub fn join(&self, relative: impl AsRef<Path>) -> PathBuf {
        self.root.join(relative)
    }

    /// Create a folder (and its parents) inside the owned folder.
    pub fn dir(&self, relative: impl AsRef<Path>) -> PathBuf {
        let path = self.root.join(relative);
        fs::create_dir_all(&path).unwrap();
        path
    }

    /// Write a file (creating its parents) inside the owned folder.
    pub fn file(&self, relative: impl AsRef<Path>, content: &[u8]) -> PathBuf {
        let path = self.root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(&path, content).unwrap();
        path
    }

    /// Make `link` (inside the owned folder) a junction to `target`, with `mklink /J`.
    pub fn junction(&mut self, link: &Path, target: &Path) {
        self.assert_owned(link);
        let output = Command::new("cmd")
            .arg("/C")
            .arg("mklink")
            .arg("/J")
            .arg(link)
            .arg(target)
            .output()
            .unwrap();
        check(&output, "mklink /J");
        self.junctions.push(link.to_path_buf());
        let metadata = fs::symlink_metadata(link).unwrap();
        assert!(metadata.file_type().is_symlink(), "the junction exists as a link");
    }

    /// Deny Everyone read and execute on a file or folder (inherited by its contents), with icacls.
    pub fn deny(&mut self, path: &Path) {
        self.assert_owned(path);
        let output = Command::new("icacls")
            .arg(path)
            .arg("/deny")
            .arg(format!("{EVERYONE}:(OI)(CI)(RX)"))
            .output()
            .unwrap();
        check(&output, "icacls /deny");
        self.denied.push(path.to_path_buf());
    }

    /// Set the hidden and/or system attribute of a file or folder, with attrib, and confirm it.
    pub fn mark(&mut self, path: &Path, hidden: bool, system: bool) {
        assert!(hidden || system, "mark sets at least one attribute");
        self.assert_owned(path);
        let mut command = Command::new("attrib");
        if hidden {
            command.arg("+h");
        }
        if system {
            command.arg("+s");
        }
        let output = command.arg(path).output().unwrap();
        check(&output, "attrib");
        self.marked.push(path.to_path_buf());
        let attributes = fs::symlink_metadata(path).unwrap().file_attributes();
        assert_eq!(
            attributes & HIDDEN != 0,
            hidden,
            "hidden attribute of the fixture"
        );
        assert_eq!(
            attributes & SYSTEM != 0,
            system,
            "system attribute of the fixture"
        );
    }

    fn assert_owned(&self, path: &Path) {
        assert!(
            path.starts_with(&self.root),
            "fixture paths stay in the owned folder"
        );
    }

    fn cleanup(&mut self) -> Result<(), String> {
        let owned = self.root.is_absolute()
            && self.root.parent() == Some(self.base.as_path())
            && self
                .root
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with(PREFIX));
        if !owned {
            return Err(format!("refusing to clean up {}", self.root.display()));
        }
        let mut problems = Vec::new();
        for path in self.denied.drain(..).rev() {
            let output = Command::new("icacls")
                .arg(&path)
                .arg("/remove:d")
                .arg(EVERYONE)
                .output();
            if !output.as_ref().is_ok_and(|output| output.status.success()) {
                problems.push(format!("icacls /remove:d {}", path.display()));
            }
        }
        for path in self.marked.drain(..).rev() {
            let output = Command::new("attrib").arg("-h").arg("-s").arg(&path).output();
            if !output.as_ref().is_ok_and(|output| output.status.success()) {
                problems.push(format!("attrib -h -s {}", path.display()));
            }
        }
        for link in self.junctions.drain(..).rev() {
            // remove_dir removes the junction itself, never what it points to.
            if let Err(error) = fs::remove_dir(&link) {
                problems.push(format!("remove junction {}: {error}", link.display()));
            }
        }
        if let Err(error) = fs::remove_dir_all(&self.root) {
            problems.push(format!("remove {}: {error}", self.root.display()));
        }
        if problems.is_empty() {
            Ok(())
        } else {
            Err(problems.join("; "))
        }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let result = self.cleanup();
        if !std::thread::panicking() {
            assert_eq!(result, Ok(()), "temporary folder cleanup");
        }
    }
}

/// Panic with the command's output unless it succeeded.
fn check(output: &Output, what: &str) {
    assert!(
        output.status.success(),
        "{what} failed ({:?}): {} {}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Every entry below `root`, without following links: folders map to None, files to their bytes.
pub fn snapshot(root: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
    let mut entries = BTreeMap::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(folder) = pending.pop() {
        for entry in fs::read_dir(&folder).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            let file_type = entry.file_type().unwrap();
            if file_type.is_dir() {
                entries.insert(path.clone(), None);
                pending.push(path);
            } else {
                entries.insert(path.clone(), Some(fs::read(&path).unwrap()));
            }
        }
    }
    entries
}

/// Sort a list of paths for comparison; the scan promises no order.
pub fn sorted(mut paths: Vec<PathBuf>) -> Vec<PathBuf> {
    paths.sort();
    paths
}

/// A value made through its Default implementation (the adapters are built this way).
pub fn by_default<T: Default>() -> T {
    T::default()
}
