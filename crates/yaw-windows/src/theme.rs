//! Registry-backed app and system theme changes, followed by a desktop notification.

use std::io::Error;

use windows::Win32::Foundation::{ERROR_SUCCESS, LPARAM, WPARAM};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_DWORD, RRF_RT_REG_DWORD, RegGetValueW, RegSetKeyValueW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
};
use windows::core::{PCWSTR, w};
use yaw_core::appearance::Theme;
use yaw_core::interfaces::{Failure, FailureCause, SystemTheme};

/// Applies both Windows theme values and notifies running applications.
#[derive(Debug, Clone)]
pub struct WindowsSystemTheme {
    key: Vec<u16>,
    announce: bool,
}

impl Default for WindowsSystemTheme {
    fn default() -> Self {
        Self {
            key: "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"
                .encode_utf16()
                .chain(Some(0))
                .collect(),
            announce: true,
        }
    }
}

impl WindowsSystemTheme {
    /// Select a test key beneath `HKCU\Software\YawTest`, without desktop notifications.
    ///
    /// Callers supply a generated scratch name they own (nested names are supported) and
    /// are responsible for cleaning up that key.
    pub fn scratch(name: &str) -> Self {
        Self {
            key: format!("Software\\YawTest\\{name}")
                .encode_utf16()
                .chain(Some(0))
                .collect(),
            announce: false,
        }
    }

    /// The app theme this key's `AppsUseLightTheme` value selects: Light for any non-zero DWORD, Dark for 0.
    /// None when the key or the value is missing or the value isn't a DWORD. It is the value WebView2's
    /// `prefers-color-scheme` follows, so the settings window's page uses this theme.
    pub fn apps_theme(&self) -> Option<Theme> {
        let mut data = 0u32;
        let mut size = 4u32;
        // SAFETY: HKCU is a predefined handle; key and value are NUL-terminated UTF-16 buffers
        // alive for the call. data is a live u32 and size holds its four-byte length; with
        // RRF_RT_REG_DWORD the call writes at most one DWORD.
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                PCWSTR(self.key.as_ptr()),
                w!("AppsUseLightTheme"),
                RRF_RT_REG_DWORD,
                None,
                Some(std::ptr::from_mut(&mut data).cast()),
                Some(std::ptr::from_mut(&mut size)),
            )
        };
        (status == ERROR_SUCCESS).then_some(if data == 0 { Theme::Dark } else { Theme::Light })
    }
}

impl SystemTheme for WindowsSystemTheme {
    fn apply(&mut self, theme: Theme) -> Result<(), Failure> {
        let data = match theme {
            Theme::Light => 1u32,
            Theme::Dark => 0u32,
        };
        for value in [w!("AppsUseLightTheme"), w!("SystemUsesLightTheme")] {
            // SAFETY: HKCU is a predefined handle; key and value are NUL-terminated UTF-16
            // buffers alive for the call. data is a live u32, with its four-byte size supplied.
            let status = unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    PCWSTR(self.key.as_ptr()),
                    value,
                    REG_DWORD.0,
                    Some(std::ptr::from_ref(&data).cast()),
                    4,
                )
            };
            if status != ERROR_SUCCESS {
                return Err(match i32::try_from(status.0) {
                    Ok(raw) => crate::failure::from_io(&Error::from_raw_os_error(raw)),
                    Err(_) => Failure::short_lived(FailureCause::Other),
                });
            }
        }
        if self.announce {
            let mut reply = 0usize;
            // SAFETY: HWND_BROADCAST is the predefined broadcast target. The message string
            // has static NUL-terminated storage, even if a recipient times out; reply is a
            // pointer-sized output buffer alive for this call.
            let sent = unsafe {
                SendMessageTimeoutW(
                    HWND_BROADCAST,
                    WM_SETTINGCHANGE,
                    WPARAM(0),
                    LPARAM(w!("ImmersiveColorSet").as_ptr() as isize),
                    SMTO_ABORTIFHUNG,
                    5000,
                    Some(&mut reply),
                )
            };
            if sent.0 == 0 {
                return Err(Failure::short_lived(FailureCause::NotReady));
            }
        }
        Ok(())
    }
}
