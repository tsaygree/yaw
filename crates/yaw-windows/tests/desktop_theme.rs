#![cfg(windows)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Desktop test of the Windows theme adapter (DESIGN.md §4.7, §5.1): it switches the real theme
//! to the opposite of the current one and back, through the adapter the app uses, and restores
//! what it found, also when it fails.
//!
//! It changes the real desktop, so it is ignored by `cargo test` and every check. Run it only on
//! request, with the maintainer's approval and the maintainer at the PC:
//!
//! ```text
//! cargo test -p yaw-windows --test desktop_theme -- --ignored --test-threads=1
//! ```
//!
//! The maintainer watches the taskbar, Start, Explorer and open apps refresh fully and without
//! flicker in both directions. Before the run, choose Light or Dark in Windows Settings: the test
//! refuses to start from a custom (mixed) theme.

use std::ffi::c_void;
use std::time::Duration;

use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_DWORD, REG_VALUE_TYPE, RRF_RT_ANY, RegGetValueW,
};
use windows::core::PCWSTR;
use yaw_core::appearance::Theme;

/// The real theme key below `HKEY_CURRENT_USER`, read independently of the adapter.
const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const APPS: &str = "AppsUseLightTheme";
const SYSTEM: &str = "SystemUsesLightTheme";

/// How long the maintainer gets to look at each state.
const LOOK: Duration = Duration::from_secs(3);

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

/// One real theme value: it must be a `REG_DWORD` of exactly four bytes holding 0 or 1.
fn read(name: &str) -> Result<u32, String> {
    let key = wide(KEY);
    let value = wide(name);
    let mut kind = REG_VALUE_TYPE::default();
    let mut data = [0u8; 8];
    let mut size = u32::try_from(data.len()).unwrap();
    // SAFETY: `key` and `value` are NUL-terminated, `data` holds `size` bytes, and all of them
    // outlive the call.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            PCWSTR(value.as_ptr()),
            RRF_RT_ANY,
            Some(&mut kind),
            Some(data.as_mut_ptr().cast::<c_void>()),
            Some(&mut size),
        )
    };
    if status != ERROR_SUCCESS {
        return Err(format!("{name} cannot be read: {status:?}"));
    }
    if kind != REG_DWORD || size != 4 {
        return Err(format!("{name} is not a four-byte DWORD: {kind:?}, {size} bytes"));
    }
    let number = u32::from_le_bytes([data[0], data[1], data[2], data[3]]);
    if number > 1 {
        return Err(format!("{name} is {number}, not 0 or 1"));
    }
    Ok(number)
}

fn dword(theme: Theme) -> u32 {
    match theme {
        Theme::Light => 1,
        Theme::Dark => 0,
    }
}

/// The current real theme: both values present, valid and equal.
fn current() -> Result<Theme, String> {
    let apps = read(APPS)?;
    let system = read(SYSTEM)?;
    match (apps, system) {
        (1, 1) => Ok(Theme::Light),
        (0, 0) => Ok(Theme::Dark),
        _ => Err(format!("{APPS} is {apps} but {SYSTEM} is {system}")),
    }
}

/// Both real values hold exactly `theme`.
fn assert_real(theme: Theme) {
    let expected = Ok(dword(theme));
    assert_eq!(read(APPS), expected, "{APPS} after applying {theme:?}");
    assert_eq!(read(SYSTEM), expected, "{SYSTEM} after applying {theme:?}");
}

/// Runs `restore` when dropped unless disarmed. During a panic a failed restoration is not a second
/// panic; otherwise it fails the test.
struct Restore<F: FnMut() -> Result<(), String>> {
    restore: Option<F>,
}

impl<F: FnMut() -> Result<(), String>> Restore<F> {
    fn arm(restore: F) -> Self {
        Self {
            restore: Some(restore),
        }
    }

    fn disarm(mut self) {
        self.restore = None;
    }
}

impl<F: FnMut() -> Result<(), String>> Drop for Restore<F> {
    fn drop(&mut self) {
        if let Some(mut restore) = self.restore.take() {
            let result = restore();
            if !std::thread::panicking() {
                assert_eq!(result, Ok(()), "restoring the original theme failed");
            }
        }
    }
}

#[test]
#[ignore = "desktop test: changes the real desktop; run only with the maintainer"]
fn switches_both_directions_and_restores_original_theme() {
    use yaw_core::interfaces::SystemTheme;
    use yaw_windows::theme::WindowsSystemTheme;

    let original = current().unwrap_or_else(|problem| {
        panic!(
            "Choose Light or Dark in Windows Settings before running this desktop test; \
             the initial theme must not be Custom ({problem})"
        )
    });
    let opposite = match original {
        Theme::Light => Theme::Dark,
        Theme::Dark => Theme::Light,
    };

    let guard = Restore::arm(move || {
        WindowsSystemTheme::default()
            .apply(original)
            .map_err(|failure| format!("{failure:?}"))
    });

    assert_eq!(WindowsSystemTheme::default().apply(opposite), Ok(()));
    assert_real(opposite);
    std::thread::sleep(LOOK);

    assert_eq!(WindowsSystemTheme::default().apply(original), Ok(()));
    assert_real(original);
    std::thread::sleep(LOOK);

    guard.disarm();
}
