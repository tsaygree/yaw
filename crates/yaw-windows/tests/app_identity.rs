#![cfg(windows)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! YAW's notification identity (DESIGN.md §4.4, §9.4): registering writes the key
//! `<parent>\<identifier>` with `DisplayName` and `IconUri` as `REG_SZ`, creating missing keys,
//! replacing both values and leaving any other value alone; an empty identifier, or one holding a
//! backslash or a NUL, is refused before anything is written; a refused write is a lasting
//! access-denied failure.
//!
//! Every test owns a generated scratch key `HKCU\Software\YawTest\app-identity-<process id>-<counter>`,
//! which it deletes when it ends, also when it fails. The tests never touch the real
//! `AppUserModelId` key: they use only the scratch constructor. The new module is imported inside
//! each test, so that this file's helpers stand alone. Icon paths are placeholders never touched.

use std::ffi::c_void;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS, WIN32_ERROR,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, REG_DWORD, REG_SZ, REG_VALUE_TYPE, RRF_RT_ANY, RegCloseKey,
    RegCreateKeyW, RegDeleteTreeW, RegEnumValueW, RegGetValueW, RegOpenKeyExW, RegSetKeyValueW,
};
use windows::core::{PCWSTR, PWSTR};
use yaw_core::interfaces::{Failure, FailureCause};

/// The parent of every scratch key, below `HKEY_CURRENT_USER`. Never deleted or changed here.
const ROOT: &str = r"Software\YawTest";
/// The identifier the tests register (a synthetic one, never YAW's own).
const ID: &str = "app.yaw.test";
const ICON: &str = r"C:\Synthetic\Yaw\icon.png";

/// The longest registry value name, in UTF-16 units, plus its terminating NUL.
const MAX_VALUE_NAME: usize = 16_384;

static NEXT: AtomicU32 = AtomicU32::new(0);

/// `text` as a NUL-terminated UTF-16 string.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

/// A `REG_SZ` payload: UTF-16 with its terminating NUL, as bytes.
fn sz(text: &str) -> Vec<u8> {
    wide(text).iter().flat_map(|unit| unit.to_le_bytes()).collect()
}

/// One registry value as stored: its type and exact bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Raw {
    kind: REG_VALUE_TYPE,
    bytes: Vec<u8>,
}

/// A `REG_SZ` value holding `text`.
fn reg_sz(text: &str) -> Option<Raw> {
    Some(Raw {
        kind: REG_SZ,
        bytes: sz(text),
    })
}

/// An open registry key, closed when dropped (also during a panic).
struct Handle(HKEY);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle was opened by this guard's creator and is closed exactly once.
        let _ = unsafe { RegCloseKey(self.0) };
    }
}

/// Open `path` below `HKEY_CURRENT_USER` for reading values.
fn open(path: &str) -> Result<Handle, WIN32_ERROR> {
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
        Ok(Handle(key))
    } else {
        Err(status)
    }
}

/// Whether the key `path` below `HKEY_CURRENT_USER` exists.
fn key_exists(path: &str) -> bool {
    match open(path) {
        Ok(_) => true,
        Err(status) if status == ERROR_FILE_NOT_FOUND => false,
        Err(status) => panic!("opening a scratch key failed: {status:?}"),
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

/// Read a value's type and exact bytes; `None` when the value (or its key) is absent.
fn raw_get(path: &str, name: &str) -> Option<Raw> {
    let path = wide(path);
    let name = wide(name);
    let mut kind = REG_VALUE_TYPE::default();
    let mut size = 0u32;
    // SAFETY: `path` and `name` are NUL-terminated and outlive the call; with no data buffer the
    // call only reports the type and the size in bytes.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(path.as_ptr()),
            PCWSTR(name.as_ptr()),
            RRF_RT_ANY,
            Some(&mut kind),
            None,
            Some(&mut size),
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return None;
    }
    assert_eq!(status, ERROR_SUCCESS, "reading the size of a scratch value");
    let mut bytes = vec![0u8; usize::try_from(size).unwrap()];
    // SAFETY: as above; `bytes` holds `size` bytes and `size` says so.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(path.as_ptr()),
            PCWSTR(name.as_ptr()),
            RRF_RT_ANY,
            Some(&mut kind),
            Some(bytes.as_mut_ptr().cast::<c_void>()),
            Some(&mut size),
        )
    };
    assert_eq!(status, ERROR_SUCCESS, "reading a scratch value");
    bytes.truncate(usize::try_from(size).unwrap());
    Some(Raw { kind, bytes })
}

/// The names of every value of the key `path`, which must exist.
fn value_names(path: &str) -> Vec<String> {
    let key = open(path).expect("the scratch key exists");
    let mut names = Vec::new();
    for index in 0u32.. {
        let mut name = vec![0u16; MAX_VALUE_NAME];
        let mut length = u32::try_from(name.len()).unwrap();
        // SAFETY: `name` holds `length` UTF-16 units and both outlive the call; no data is read.
        let status = unsafe {
            RegEnumValueW(
                key.0,
                index,
                Some(PWSTR(name.as_mut_ptr())),
                &mut length,
                None,
                None,
                None,
                None,
            )
        };
        if status == ERROR_NO_MORE_ITEMS {
            break;
        }
        assert_eq!(status, ERROR_SUCCESS, "enumerating scratch values");
        name.truncate(usize::try_from(length).unwrap());
        names.push(String::from_utf16(&name).unwrap());
    }
    names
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
            "app-identity-{}-{}",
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

    /// A path below `HKEY_CURRENT_USER`: this key, or a child of it for a non-empty `child`.
    fn path(&self, child: &str) -> String {
        if child.is_empty() {
            self.path.clone()
        } else {
            format!(r"{}\{child}", self.path)
        }
    }

    /// Create this key (or a child), empty.
    fn create(&self, child: &str) {
        let path = wide(&self.path(child));
        let mut key = HKEY::default();
        // SAFETY: `path` is NUL-terminated and outlives the call; `key` receives the handle,
        // which the guard closes.
        let status = unsafe { RegCreateKeyW(HKEY_CURRENT_USER, PCWSTR(path.as_ptr()), &mut key) };
        assert_eq!(status, ERROR_SUCCESS, "creating a scratch key");
        drop(Handle(key));
    }

    fn set(&self, child: &str, name: &str, kind: REG_VALUE_TYPE, bytes: &[u8]) {
        assert_eq!(
            raw_set(&self.path(child), name, kind, bytes),
            ERROR_SUCCESS,
            "writing a scratch value"
        );
    }

    fn get(&self, child: &str, name: &str) -> Option<Raw> {
        raw_get(&self.path(child), name)
    }

    fn exists(&self, child: &str) -> bool {
        key_exists(&self.path(child))
    }

    /// The value names of this key (or a child), sorted.
    fn value_names(&self, child: &str) -> Vec<String> {
        let mut names = value_names(&self.path(child));
        names.sort();
        names
    }

    /// Deny `SetValue` to Everyone on the child `child` only, with PowerShell, then prove that a
    /// raw write there is refused with `ERROR_ACCESS_DENIED` and creates nothing.
    ///
    /// The script calls .NET directly instead of cmdlets, and the child process gets no inherited
    /// `PSModulePath`: on CI, PowerShell 7 puts its own module folders there, and Windows
    /// PowerShell cannot autoload those modules.
    fn deny_set_value(&self, child: &str) {
        let path = self.path(child);
        let script = format!(
            "$ErrorActionPreference = 'Stop'; \
             $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('{path}', \
             [Microsoft.Win32.RegistryKeyPermissionCheck]::ReadWriteSubTree, \
             [System.Security.AccessControl.RegistryRights]'ChangePermissions, ReadPermissions'); \
             if ($null -eq $key) {{ throw 'the scratch key does not exist' }}; \
             try {{ \
             $acl = $key.GetAccessControl(); \
             $sid = [System.Security.Principal.SecurityIdentifier]::new('S-1-1-0'); \
             $acl.AddAccessRule([System.Security.AccessControl.RegistryAccessRule]::new($sid, \
             [System.Security.AccessControl.RegistryRights]::SetValue, \
             [System.Security.AccessControl.AccessControlType]::Deny)); \
             $key.SetAccessControl($acl) \
             }} finally {{ $key.Close() }}"
        );
        let output = Command::new("powershell.exe")
            .env_remove("PSModulePath")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .output()
            .expect("PowerShell starts");
        assert!(
            output.status.success(),
            "denying SetValue on the scratch key failed: {}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let probe = "YawDenyProbe";
        assert_eq!(
            raw_set(&path, probe, REG_DWORD, &0u32.to_le_bytes()),
            ERROR_ACCESS_DENIED,
            "a raw write to the denied scratch key is refused"
        );
        assert_eq!(self.get(child, probe), None, "the refused probe created no value");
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
fn registering_writes_the_name_and_the_icon_path() {
    use yaw_windows::app_identity::AppIdentity;

    let key = ScratchKey::new();
    assert!(!key.exists(""));

    let identity = AppIdentity::scratch(key.name());
    assert_eq!(identity.register(ID, "YAW", Path::new(ICON)), Ok(()));

    assert!(key.exists(ID));
    assert_eq!(
        key.value_names(ID),
        vec!["DisplayName".to_owned(), "IconUri".to_owned()]
    );
    assert_eq!(key.get(ID, "DisplayName"), reg_sz("YAW"));
    assert_eq!(key.get(ID, "IconUri"), reg_sz(ICON));
}

#[test]
fn registering_again_replaces_both_values_and_keeps_others() {
    use yaw_windows::app_identity::AppIdentity;

    let key = ScratchKey::new();
    key.set(ID, "DisplayName", REG_SZ, &sz("Old"));
    key.set(ID, "IconUri", REG_DWORD, &1u32.to_le_bytes());
    key.set(ID, "Other", REG_SZ, &sz("keep"));
    let other = key.get(ID, "Other");

    let moved = r"C:\Synthetic\Moved\icon.png";
    let identity = AppIdentity::scratch(key.name());
    assert_eq!(identity.register(ID, "YAW", Path::new(moved)), Ok(()));

    assert_eq!(key.get(ID, "DisplayName"), reg_sz("YAW"));
    assert_eq!(key.get(ID, "IconUri"), reg_sz(moved));
    assert_eq!(key.get(ID, "Other"), other);
}

#[test]
fn a_bad_identifier_is_refused_and_writes_nothing() {
    use yaw_windows::app_identity::AppIdentity;

    let key = ScratchKey::new();
    let identity = AppIdentity::scratch(key.name());
    for id in ["", r"app\yaw", "app.yaw\0x"] {
        assert_eq!(
            identity.register(id, "YAW", Path::new(ICON)),
            Err(Failure::lasting(FailureCause::Other)),
            "identifier {id:?}"
        );
    }
    assert!(!key.exists(""), "nothing was created");
}

#[test]
fn refused_writes_are_lasting_access_denied() {
    use yaw_windows::app_identity::AppIdentity;

    let key = ScratchKey::new();
    key.create(ID);
    key.deny_set_value(ID);

    let identity = AppIdentity::scratch(key.name());
    assert_eq!(
        identity.register(ID, "YAW", Path::new(ICON)),
        Err(Failure::lasting(FailureCause::AccessDenied))
    );
    assert_eq!(key.value_names(ID), Vec::<String>::new());
}
