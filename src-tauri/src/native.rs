//! Injectable native boundary; objects remain on the thread that creates them.
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use yaw_core::interfaces::{Failure, FailureCause, PictureFolder};
use yaw_core::native::DialogSpec;
use yaw_core::state::DisplayKey;

/// Everything native the shell does for the window, injectable for tests (DESIGN.md §4.3).
pub trait Native: Send + Sync {
    fn choose_picture(&self, owner: Option<isize>, spec: &DialogSpec) -> Result<Option<PathBuf>, Failure>;
    fn choose_folder(&self, owner: Option<isize>, spec: &DialogSpec) -> Result<Option<PathBuf>, Failure>;
    fn copy_text(&self, owner: Option<isize>, text: &str) -> Result<(), Failure>;
    fn open_background_settings(&self) -> Result<(), Failure>;
    fn windows_build(&self) -> Option<u32>;
    /// Apply Mica on the window's main thread; absent implementations retain a solid backdrop.
    fn apply_mica(&self, _window: isize) -> Result<(), Failure> {
        Err(Failure::lasting(FailureCause::Unsupported))
    }
    fn scan(&self, folder: &Path, include_subfolders: bool) -> Result<Vec<PathBuf>, Failure>;
    fn thumbnail(&self, path: &Path, size: u32) -> Result<Vec<u8>, Failure>;
    /// Show each numbered display's number on its screen (DESIGN.md §9.1); absent implementations show nothing.
    fn identify_displays(&self, _numbers: &[(DisplayKey, u32)]) -> Result<(), Failure> {
        Err(Failure::lasting(FailureCause::Unsupported))
    }
}
/// Per-app native-request state: at most one dialog is open at a time.
#[derive(Default)]
pub struct Requests {
    dialog: AtomicBool,
}
pub(crate) struct DialogGuard<'a>(&'a AtomicBool);
impl Requests {
    pub(crate) fn acquire(&self) -> Option<DialogGuard<'_>> {
        self.dialog
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()
            .map(|_| DialogGuard(&self.dialog))
    }
}
impl Drop for DialogGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

fn isolated<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, Failure> + Send + 'static,
) -> Result<T, Failure> {
    let worker = std::thread::Builder::new()
        .name("yaw-native".into())
        .spawn(work)
        .map_err(|_| Failure::short_lived(FailureCause::NotReady))?;
    worker.join().map_err(|payload| {
        std::mem::forget(payload);
        Failure::short_lived(FailureCause::NotReady)
    })?
}
/// The real implementation through `yaw_windows`.
pub struct WindowsNative;
impl Native for WindowsNative {
    fn choose_picture(&self, owner: Option<isize>, spec: &DialogSpec) -> Result<Option<PathBuf>, Failure> {
        let spec = spec.clone();
        isolated(move || {
            yaw_windows::dialog::choose_file(
                owner,
                &spec.title,
                spec.filter
                    .as_ref()
                    .map(|(name, pattern)| (name.as_str(), pattern.as_str())),
                spec.start.as_deref(),
            )
        })
    }
    fn choose_folder(&self, owner: Option<isize>, spec: &DialogSpec) -> Result<Option<PathBuf>, Failure> {
        let spec = spec.clone();
        isolated(move || yaw_windows::dialog::choose_folder(owner, &spec.title, spec.start.as_deref()))
    }
    fn copy_text(&self, owner: Option<isize>, text: &str) -> Result<(), Failure> {
        yaw_windows::clipboard::copy_text(owner, text)
    }
    fn open_background_settings(&self) -> Result<(), Failure> {
        isolated(yaw_windows::settings::open_background_settings)
    }
    fn windows_build(&self) -> Option<u32> {
        yaw_windows::capability::build().ok()
    }
    fn apply_mica(&self, window: isize) -> Result<(), Failure> {
        yaw_windows::backdrop::apply_mica(window)
    }
    fn scan(&self, folder: &Path, include_subfolders: bool) -> Result<Vec<PathBuf>, Failure> {
        yaw_windows::folder::WindowsPictureFolder::default().scan(folder, include_subfolders)
    }
    fn thumbnail(&self, path: &Path, size: u32) -> Result<Vec<u8>, Failure> {
        yaw_windows::picture::thumbnail(path, size, size)
    }
    fn identify_displays(&self, numbers: &[(DisplayKey, u32)]) -> Result<(), Failure> {
        let places = yaw_windows::display::layout()?;
        yaw_windows::identify::show(yaw_windows::identify::labels(numbers, &places));
        Ok(())
    }
}
