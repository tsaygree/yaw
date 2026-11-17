#![cfg(windows)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! The Windows theme adapter's read of the app theme (DESIGN.md §4.6, §5.1): `apps_theme` reads
//! `AppsUseLightTheme` only, Light for any non-zero `REG_DWORD` and Dark for 0, and None when the key
//! or the value is missing or the value isn't a `REG_DWORD`.
//!
//! Every test owns a generated scratch key `HKCU\Software\YawTest\theme-read-<process id>-<counter>`,
//! which it deletes when it ends, also when it fails. The tests never touch the real theme key and
//! never broadcast a setting change: they use only the scratch constructor.

use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering};

use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, REG_DWORD, REG_SZ, REG_VALUE_TYPE, RegCloseKey, RegDeleteTreeW,
    RegOpenKeyExW, RegSetKeyValueW,
};
use windows::core::PCWSTR;

/// The parent of every scratch key, below `HKEY_CURRENT_USER`. Never deleted or changed here.
const ROOT: &str = r"Software\YawTest";
const APPS: &str = "AppsUseLightTheme";
const SYSTEM: &str = "SystemUsesLightTheme";

static NEXT: AtomicU32 = AtomicU32::new(0);

/// `text` as a NUL-terminated UTF-16 string.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

/// A `REG_SZ` payload: UTF-16 with its terminating NUL, as bytes.
fn sz(text: &str) -> Vec<u8> {
    wide(text).iter().flat_map(|unit| unit.to_le_bytes()).collect()
}

/// Whether the key `path` below `HKEY_CURRENT_USER` exists.
fn key_exists(path: &str) -> bool {
    let path = wide(path);
    let mut key = HKEY::default();
    // SAFETY: `path` is NUL-terminated and outlives the call; `key` receives the handle.
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(path.as_ptr()),
            None,
            KEY_QUERY_VALUE,
            &mut key,
        )
    };
    if status == ERROR_SUCCESS {
        // SAFETY: the handle was just opened and is closed exactly once.
        let _ = unsafe { RegCloseKey(key) };
        true
    } else if status == ERROR_FILE_NOT_FOUND {
        false
    } else {
        panic!("opening a scratch key failed: {status:?}")
    }
}

/// Write a value with the given type and bytes, creating missing keys.
fn raw_set(path: &str, name: &str, kind: REG_VALUE_TYPE, bytes: &[u8]) -> WIN32_ERROR {
    let path = wide(path);
    let name = wide(name);
    let size = u32::try_from(bytes.len()).unwrap();
    // SAFETY: `path` and `name` are NUL-terminated, `bytes` holds `size` bytes, and all three
    // outlive the call.
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            PCWSTR(path.as_ptr()),
            PCWSTR(name.as_ptr()),
            kind.0,
            Some(bytes.as_ptr().cast::<c_void>()),
            size,
        )
    }
}

/// A scratch key owned by one test, below `HKCU\Software\YawTest`. It starts absent; dropping it
/// deletes this key and everything below it, and nothing else.
struct ScratchKey {
    name: String,
    path: String,
}

impl ScratchKey {
    fn new() -> Self {
        let name = format!(
            "theme-read-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let key = Self {
            path: format!(r"{ROOT}\{name}"),
            name,
        };
        assert!(
            !key_exists(&key.path),
            "a new scratch key starts absent: {}",
            key.name
        );
        key
    }

    /// The name to pass to the scratch constructor: relative to `HKCU\Software\YawTest`.
    fn name(&self) -> &str {
        &self.name
    }

    fn set(&self, name: &str, kind: REG_VALUE_TYPE, bytes: &[u8]) {
        assert_eq!(
            raw_set(&self.path, name, kind, bytes),
            ERROR_SUCCESS,
            "writing a scratch value"
        );
    }

    fn set_dword(&self, name: &str, value: u32) {
        self.set(name, REG_DWORD, &value.to_le_bytes());
    }
}

impl Drop for ScratchKey {
    fn drop(&mut self) {
        let path = wide(&self.path);
        // SAFETY: `path` is NUL-terminated and outlives the call; it names only this test's key.
        let status = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(path.as_ptr())) };
        if !std::thread::panicking() {
            assert!(
                status == ERROR_SUCCESS || status == ERROR_FILE_NOT_FOUND,
                "deleting the scratch key {} failed: {status:?}",
                self.name
            );
        }
    }
}

#[test]
fn apps_theme_reads_what_apply_writes() {
    use yaw_core::appearance::Theme;
    use yaw_core::interfaces::SystemTheme;
    use yaw_windows::theme::WindowsSystemTheme;

    let key = ScratchKey::new();
    let mut theme = WindowsSystemTheme::scratch(key.name());

    assert_eq!(theme.apply(Theme::Dark), Ok(()));
    assert_eq!(theme.apps_theme(), Some(Theme::Dark), "after applying Dark");

    assert_eq!(theme.apply(Theme::Light), Ok(()));
    assert_eq!(theme.apps_theme(), Some(Theme::Light), "after applying Light");
}

#[test]
fn apps_theme_reads_only_apps_use_light_theme() {
    use yaw_core::appearance::Theme;
    use yaw_windows::theme::WindowsSystemTheme;

    let key = ScratchKey::new();
    let theme = WindowsSystemTheme::scratch(key.name());

    key.set_dword(APPS, 0);
    key.set_dword(SYSTEM, 1);
    assert_eq!(
        theme.apps_theme(),
        Some(Theme::Dark),
        "apps 0, system 1: the system value is ignored"
    );

    key.set_dword(APPS, 2);
    key.set_dword(SYSTEM, 0);
    assert_eq!(
        theme.apps_theme(),
        Some(Theme::Light),
        "apps 2, system 0: any non-zero is Light and the system value is ignored"
    );
}

#[test]
fn apps_theme_is_none_without_a_dword() {
    use yaw_windows::theme::WindowsSystemTheme;

    // (a) The key doesn't exist.
    let missing = ScratchKey::new();
    assert_eq!(
        WindowsSystemTheme::scratch(missing.name()).apps_theme(),
        None,
        "the key doesn't exist"
    );

    // (b) The key exists without the value.
    let without = ScratchKey::new();
    without.set_dword(SYSTEM, 1);
    assert_eq!(
        WindowsSystemTheme::scratch(without.name()).apps_theme(),
        None,
        "the key has no AppsUseLightTheme"
    );

    // (c) The value is a REG_SZ.
    let text = ScratchKey::new();
    text.set(APPS, REG_SZ, &sz("1"));
    assert_eq!(
        WindowsSystemTheme::scratch(text.name()).apps_theme(),
        None,
        "AppsUseLightTheme is a REG_SZ"
    );
}
