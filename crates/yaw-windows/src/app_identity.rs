//! YAW's per-user notification identity: the key
//! `HKCU\Software\Classes\AppUserModelId\<identifier>` with `DisplayName` and `IconUri`. This is how
//! Windows learns the name and icon of an unpackaged app's notifications, and it shows them only
//! under an identity it knows (DESIGN.md §4.4, §9.4).

use std::io::Error;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows::Win32::Foundation::{ERROR_SUCCESS, WIN32_ERROR};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegSetKeyValueW};
use windows::core::{PCWSTR, w};
use yaw_core::interfaces::{Failure, FailureCause};

/// Registers an app identity for the current user.
#[derive(Debug, Clone)]
pub struct AppIdentity {
    /// A path below HKEY_CURRENT_USER, without a trailing `\`.
    parent: String,
}

impl Default for AppIdentity {
    fn default() -> Self {
        Self {
            parent: "Software\\Classes\\AppUserModelId".to_string(),
        }
    }
}

impl AppIdentity {
    /// Select a test parent beneath `HKCU\Software\YawTest`.
    ///
    /// Callers supply a generated scratch name they own (nested names are supported) and
    /// are responsible for cleaning up that key.
    pub fn scratch(name: &str) -> Self {
        Self {
            parent: format!("Software\\YawTest\\{name}"),
        }
    }

    /// Register `id` for the current user: `DisplayName` = `display_name`, `IconUri` = `icon` as given.
    /// Other values in the key are left alone.
    pub fn register(&self, id: &str, display_name: &str, icon: &Path) -> Result<(), Failure> {
        if id.is_empty() || id.contains('\\') || id.contains('\0') {
            return Err(Failure::lasting(FailureCause::Other));
        }
        let key: Vec<u16> = format!("{}\\{id}", self.parent)
            .encode_utf16()
            .chain(Some(0))
            .collect();
        let name: Vec<u16> = display_name.encode_utf16().chain(Some(0)).collect();
        set(&key, w!("DisplayName"), &name)?;
        let icon: Vec<u16> = icon.as_os_str().encode_wide().chain(Some(0)).collect();
        set(&key, w!("IconUri"), &icon)
    }
}

/// Write `data` (NUL-terminated UTF-16) as the REG_SZ value `value` of `key`, creating missing keys.
fn set(key: &[u16], value: PCWSTR, data: &[u16]) -> Result<(), Failure> {
    let bytes =
        u32::try_from(data.len().saturating_mul(2)).map_err(|_| Failure::lasting(FailureCause::Other))?;
    // SAFETY: HKCU is a predefined handle; key and value name are NUL-terminated UTF-16 buffers
    // alive for the call. data is a live NUL-terminated UTF-16 buffer of exactly `bytes` bytes.
    let status = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            value,
            REG_SZ.0,
            Some(data.as_ptr().cast()),
            bytes,
        )
    };
    check(status)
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
