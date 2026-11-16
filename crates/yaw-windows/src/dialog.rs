//! Owned native file/folder dialogs; no dialog state is retained.
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::*;
use windows::core::{PCWSTR, PWSTR};
use yaw_core::interfaces::Failure;
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
fn map(error: windows::core::Error) -> Failure {
    crate::failure::from_hresult(error.code())
}
struct Allocated(PWSTR);
impl Drop for Allocated {
    fn drop(&mut self) {
        unsafe {
            CoTaskMemFree(Some(self.0.0.cast()));
        }
    }
}
/// Show a file open dialog; `Ok(None)` when the user cancels.
pub fn choose_file(
    owner: Option<isize>,
    title: &str,
    filter: Option<(&str, &str)>,
    start: Option<&Path>,
) -> Result<Option<PathBuf>, Failure> {
    choose(owner, title, filter, start, false)
}
/// Show a folder picker; `Ok(None)` when the user cancels.
pub fn choose_folder(
    owner: Option<isize>,
    title: &str,
    start: Option<&Path>,
) -> Result<Option<PathBuf>, Failure> {
    choose(owner, title, None, start, true)
}
fn choose(
    owner: Option<isize>,
    title: &str,
    filter: Option<(&str, &str)>,
    start: Option<&Path>,
    folder: bool,
) -> Result<Option<PathBuf>, Failure> {
    let _apartment = crate::com::Sta::enter()?;
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).map_err(map)?;
        let flags = FOS_FORCEFILESYSTEM
            | FOS_PATHMUSTEXIST
            | FOS_NOCHANGEDIR
            | if folder {
                FOS_PICKFOLDERS
            } else {
                FOS_FILEMUSTEXIST
            };
        dialog
            .SetOptions(dialog.GetOptions().map_err(map)? | flags)
            .map_err(map)?;
        let title = wide(title);
        dialog.SetTitle(PCWSTR(title.as_ptr())).map_err(map)?;
        let buffers = filter.map(|(name, pattern)| (wide(name), wide(pattern)));
        if let Some((name, pattern)) = &buffers {
            dialog
                .SetFileTypes(&[COMDLG_FILTERSPEC {
                    pszName: PCWSTR(name.as_ptr()),
                    pszSpec: PCWSTR(pattern.as_ptr()),
                }])
                .map_err(map)?;
        }
        if let Some(start) = start {
            use std::os::windows::ffi::OsStrExt;
            let start: Vec<u16> = start.as_os_str().encode_wide().chain(Some(0)).collect();
            if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(start.as_ptr()), None) {
                let _ = dialog.SetFolder(&item);
            }
        }
        if let Err(error) = dialog.Show(owner.map(|value| HWND(value as *mut _))) {
            if error.code() == windows::core::HRESULT::from_win32(ERROR_CANCELLED.0) {
                return Ok(None);
            }
            return Err(map(error));
        }
        let item = dialog.GetResult().map_err(map)?;
        let path = Allocated(item.GetDisplayName(SIGDN_FILESYSPATH).map_err(map)?);
        use std::os::windows::ffi::OsStringExt;
        Ok(Some(std::ffi::OsString::from_wide(path.0.as_wide()).into()))
    }
}
