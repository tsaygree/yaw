//! YAW's per-user start-with-Windows entry: the value "YAW" in
//! HKCU\Software\Microsoft\Windows\CurrentVersion\Run, holding the quoted path of yaw.exe (DESIGN.md §4.4).

use std::ffi::OsString;
use std::io::Error;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegDeleteKeyValueW, RegSetKeyValueW};
use windows::core::{PCWSTR, w};
use yaw_core::interfaces::{Autostart, Failure, FailureCause};

/// Sets or removes YAW's value in the per-user `Run` key.
#[derive(Debug, Clone)]
pub struct WindowsAutostart {
    key: Vec<u16>,
}

impl Default for WindowsAutostart {
    fn default() -> Self {
        Self {
            key: "Software\\Microsoft\\Windows\\CurrentVersion\\Run"
                .encode_utf16()
                .chain(Some(0))
                .collect(),
        }
    }
}

impl WindowsAutostart {
    /// Select a test key beneath `HKCU\Software\YawTest`.
    ///
    /// Callers supply a generated scratch name they own (nested names are supported) and
    /// are responsible for cleaning up that key.
    pub fn scratch(name: &str) -> Self {
        Self {
            key: format!("Software\\YawTest\\{name}")
                .encode_utf16()
                .chain(Some(0))
                .collect(),
        }
    }

    /// The command stored in the entry: the program's path in quotes, with no arguments.
    ///
    /// Windows paths can't contain `"`, so quoting is enough.
    pub fn command(program: &Path) -> OsString {
        let mut command = OsString::from("\"");
        command.push(program.as_os_str());
        command.push("\"");
        command
    }
}

impl Autostart for WindowsAutostart {
    fn set(&mut self, on: bool) -> Result<(), Failure> {
        let status = if on {
            let exe = std::env::current_exe().map_err(|error| crate::failure::from_io(&error))?;
            let data: Vec<u16> = Self::command(&exe).encode_wide().chain(Some(0)).collect();
            let bytes = u32::try_from(data.len().saturating_mul(2))
                .map_err(|_| Failure::lasting(FailureCause::Other))?;
            // SAFETY: HKCU is a predefined handle; key and value name are NUL-terminated UTF-16
            // buffers alive for the call. data is a live NUL-terminated UTF-16 buffer of exactly
            // `bytes` bytes.
            unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    PCWSTR(self.key.as_ptr()),
                    w!("YAW"),
                    REG_SZ.0,
                    Some(data.as_ptr().cast()),
                    bytes,
                )
            }
        } else {
            // SAFETY: HKCU is a predefined handle; key and value name are NUL-terminated UTF-16
            // buffers alive for the call.
            let status =
                unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, PCWSTR(self.key.as_ptr()), w!("YAW")) };
            if status == ERROR_FILE_NOT_FOUND {
                return Ok(());
            }
            status
        };
        check(status)
    }
}

fn check(status: WIN32_ERROR) -> Result<(), Failure> {
    if status == ERROR_SUCCESS {
        return Ok(());
    }
    Err(match i32::try_from(status.0) {
        Ok(raw) => crate::failure::from_io(&Error::from_raw_os_error(raw)),
        Err(_) => Failure::short_lived(FailureCause::Other),
    })
}
