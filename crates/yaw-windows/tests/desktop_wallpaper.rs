#![cfg(windows)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Opt-in desktop tests of the Windows wallpaper layer (DESIGN.md §4.7, §5.2): they change the real
//! desktop background of every display and put it back. Every test is ignored; they run only with
//! the maintainer at the PC, one file at a time:
//! `cargo test -p yaw-windows --test desktop_wallpaper -- --ignored --test-threads=1`.
//!
//! An independent guard saves the desktop with direct Windows calls before a test changes anything
//! (every monitor's picture and area, the shared fit and color, Windows' slideshow with all its
//! items and options, Spotlight's setting, and Settings' five recent pictures), refuses to start
//! from a desktop it couldn't put back, and restores and verifies all of it at the end, also when
//! the test fails. It never uses the code under test. What it saved is printed to stderr, so the
//! maintainer can put the desktop back by hand if even the guard fails.
//!
//! Every picture is generated in an owned temporary folder; nothing from the real desktop is kept.

mod common;
#[path = "common/wic.rs"]
mod wic;

use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::{TempDir, by_default};
use windows::Win32::Foundation::{COLORREF, ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, RPC_E_CHANGED_MODE};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoTaskMemFree, IBindCtx,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, REG_DWORD, REG_VALUE_TYPE, RegCloseKey, RegDeleteKeyValueW,
    RegOpenKeyExW, RegQueryValueExW, RegSetKeyValueW,
};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    DESKTOP_SLIDESHOW_OPTIONS, DESKTOP_WALLPAPER_POSITION, DSD_FORWARD, DSS_SLIDESHOW, DesktopWallpaper,
    IDesktopWallpaper, ILFree, IShellItem, IShellItemArray, SHCreateItemFromParsingName,
    SHCreateShellItemArrayFromIDLists, SHCreateShellItemArrayFromShellItem, SHParseDisplayName,
    SIGDN_DESKTOPABSOLUTEPARSING,
};
use windows::core::{HSTRING, PCWSTR, PWSTR, w};
use yaw_core::appearance::{Color, Fit};
use yaw_core::interfaces::{Failure, FailureCause, Wallpaper};
use yaw_core::state::{DisplayKey, OwnBackground, WindowsRotation};

/// Spotlight's own setting, read raw (never written).
const SPOTLIGHT: &str = r"Software\Microsoft\Windows\CurrentVersion\DesktopSpotlight\Settings";
/// Settings' list of recent pictures, which every picture change rewrites.
const WALLPAPERS: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Wallpapers";
const HISTORY: [&str; 5] = [
    "BackgroundHistoryPath0",
    "BackgroundHistoryPath1",
    "BackgroundHistoryPath2",
    "BackgroundHistoryPath3",
    "BackgroundHistoryPath4",
];

/// How long the guard waits for Windows to show the restored desktop.
const RESTORE_WAIT: Duration = Duration::from_secs(10);

/// How long a test waits for every display to show a picture of a restarted slideshow. The tests set
/// a one-day interval, so only YAW's advance can change a display this soon.
const ADVANCE_WAIT: Duration = Duration::from_secs(10);

/// The color the tests set: dark blue.
const BLUE: Color = Color::rgb(0x1E, 0x3A, 0x8A);

// ---------------------------------------------------------------------------------------------
// The raw desktop, read and written with direct calls only
// ---------------------------------------------------------------------------------------------

/// One monitor in Windows' list, attached or not.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RawMonitor {
    path: OsString,
    picture: OsString,
    /// The monitor's area (left, top, right, bottom), or the HRESULT of GetMonitorRECT.
    area: Result<(i32, i32, i32, i32), i32>,
}

impl RawMonitor {
    fn attached(&self) -> bool {
        matches!(self.area, Ok((left, top, right, bottom)) if right > left && bottom > top)
    }
}

/// Windows' slideshow: the parsing name of every item, the raw option flags and the interval.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RawSlideshow {
    items: Vec<OsString>,
    options: i32,
    tick: u32,
}

/// A registry value's raw type and bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RawValue {
    kind: u32,
    data: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct RawDesktop {
    monitors: Vec<RawMonitor>,
    position: i32,
    color: u32,
    status: i32,
    slideshow: Option<RawSlideshow>,
    spotlight: Option<RawValue>,
    history: Vec<(String, Option<RawValue>)>,
}

/// COM on this thread for the guard's own calls; released after every object the guard made.
struct GuardCom {
    _com: wic::ComInit,
}

impl GuardCom {
    fn enter() -> Result<Self, String> {
        let com = wic::ComInit::new(COINIT_APARTMENTTHREADED);
        if com.result.is_ok() || com.result == RPC_E_CHANGED_MODE {
            Ok(Self { _com: com })
        } else {
            Err(format!("COM: {:?}", com.result))
        }
    }
}

fn desktop_wallpaper() -> Result<IDesktopWallpaper, String> {
    unsafe { CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL) }
        .map_err(|e| format!("DesktopWallpaper: {e:?}"))
}

/// Copy a string Windows allocated, then free it.
fn take_string(text: PWSTR) -> OsString {
    if text.is_null() {
        return OsString::new();
    }
    let copy = OsString::from_wide(unsafe { text.as_wide() });
    unsafe { CoTaskMemFree(Some(text.0.cast_const().cast())) };
    copy
}

fn wide(text: &std::ffi::OsStr) -> HSTRING {
    HSTRING::from(text)
}

fn item_names(items: &IShellItemArray) -> Result<Vec<OsString>, String> {
    let count = unsafe { items.GetCount() }.map_err(|e| format!("GetCount: {e:?}"))?;
    let mut names = Vec::new();
    for index in 0..count {
        let item = unsafe { items.GetItemAt(index) }.map_err(|e| format!("GetItemAt: {e:?}"))?;
        let name = unsafe { item.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING) }
            .map_err(|e| format!("GetDisplayName: {e:?}"))?;
        names.push(take_string(name));
    }
    Ok(names)
}

/// A registry value under HKCU, raw; None when the key or the value is missing.
fn read_value(subkey: &str, name: &str) -> Result<Option<RawValue>, String> {
    let mut key = HKEY::default();
    let opened = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            &HSTRING::from(subkey),
            None,
            KEY_READ,
            &mut key,
        )
    };
    if opened == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if opened != ERROR_SUCCESS {
        return Err(format!("open {subkey}: {opened:?}"));
    }
    let value = HSTRING::from(name);
    let mut kind = REG_VALUE_TYPE::default();
    let mut size = 0u32;
    let mut result = unsafe { RegQueryValueExW(key, &value, None, Some(&mut kind), None, Some(&mut size)) };
    let mut data = Vec::new();
    if result == ERROR_SUCCESS {
        data = vec![0u8; size as usize];
        result = unsafe {
            RegQueryValueExW(
                key,
                &value,
                None,
                Some(&mut kind),
                Some(data.as_mut_ptr()),
                Some(&mut size),
            )
        };
        data.truncate(size as usize);
    }
    let _ = unsafe { RegCloseKey(key) };
    if result == ERROR_FILE_NOT_FOUND {
        Ok(None)
    } else if result == ERROR_SUCCESS {
        Ok(Some(RawValue { kind: kind.0, data }))
    } else {
        Err(format!("read {name}: {result:?}"))
    }
}

fn write_value(subkey: &str, name: &str, value: Option<&RawValue>) -> Result<(), String> {
    let result = match value {
        Some(value) => unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                &HSTRING::from(subkey),
                &HSTRING::from(name),
                value.kind,
                Some(value.data.as_ptr().cast()),
                u32::try_from(value.data.len()).map_err(|e| format!("{name}: {e}"))?,
            )
        },
        None => {
            let deleted = unsafe {
                RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(subkey), &HSTRING::from(name))
            };
            if deleted == ERROR_FILE_NOT_FOUND {
                ERROR_SUCCESS
            } else {
                deleted
            }
        }
    };
    if result == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(format!("write {name}: {result:?}"))
    }
}

/// Whether a parsing name parses back into an ID list (which is freed again).
fn parses(name: &OsString) -> bool {
    let mut list: *mut ITEMIDLIST = std::ptr::null_mut();
    let parsed = unsafe { SHParseDisplayName(&wide(name), None::<&IBindCtx>, &mut list, 0, None) };
    if !list.is_null() {
        unsafe { ILFree(Some(list.cast_const())) };
    }
    parsed.is_ok()
}

/// Whether a picture Windows reports lies in one of the tests' temporary folders (any of them, also
/// a deleted one): below the canonical long temporary folder `temp_root`, followed by `\yaw-test-`,
/// compared without regard to case. Only the reported text is compared; the picture need not exist.
fn is_test_picture(picture: &std::ffi::OsStr, temp_root: &std::ffi::OsStr) -> bool {
    let prefix = format!(r"{}\yaw-test-", temp_root.to_string_lossy()).to_lowercase();
    picture.to_string_lossy().to_lowercase().starts_with(&prefix)
}

/// Whether a picture Windows reports has one of these file names, compared without regard to case.
fn named_one_of(picture: &std::ffi::OsStr, names: &[&str]) -> bool {
    Path::new(picture)
        .file_name()
        .is_some_and(|name| names.iter().any(|wanted| name.eq_ignore_ascii_case(wanted)))
}

/// Advance Windows' slideshow once on each of these monitors (by raw ID); errors are collected.
fn advance(desktop: &IDesktopWallpaper, monitors: &[OsString], errors: &mut Vec<String>) {
    for monitor in monitors {
        if let Err(error) = unsafe { desktop.AdvanceSlideshow(&wide(monitor), DSD_FORWARD) } {
            errors.push(format!("AdvanceSlideshow({monitor:?}): {error:?}"));
        }
    }
}

/// The shell item array of saved parsing names: one item from its name, several from ID lists.
fn rebuild(names: &[OsString]) -> Result<IShellItemArray, String> {
    if let [only] = names {
        let item: IShellItem = unsafe { SHCreateItemFromParsingName(&wide(only), None::<&IBindCtx>) }
            .map_err(|e| format!("item: {e:?}"))?;
        return unsafe { SHCreateShellItemArrayFromShellItem(&item) }.map_err(|e| format!("array: {e:?}"));
    }
    let mut lists: Vec<*mut ITEMIDLIST> = Vec::new();
    let mut failure = None;
    for name in names {
        let mut list: *mut ITEMIDLIST = std::ptr::null_mut();
        match unsafe { SHParseDisplayName(&wide(name), None::<&IBindCtx>, &mut list, 0, None) } {
            Ok(()) => lists.push(list),
            Err(error) => {
                failure = Some(format!("parse {name:?}: {error:?}"));
                break;
            }
        }
    }
    let array = match failure {
        Some(failure) => Err(failure),
        None => {
            let constant: Vec<*const ITEMIDLIST> = lists.iter().map(|list| list.cast_const()).collect();
            unsafe { SHCreateShellItemArrayFromIDLists(&constant) }.map_err(|e| format!("array: {e:?}"))
        }
    };
    for list in lists {
        unsafe { ILFree(Some(list.cast_const())) };
    }
    array
}

impl RawDesktop {
    fn read() -> Result<Self, String> {
        let com = GuardCom::enter()?;
        let result = Self::read_with_com();
        drop(com);
        result
    }

    fn read_with_com() -> Result<Self, String> {
        let desktop = desktop_wallpaper()?;
        let count = unsafe { desktop.GetMonitorDevicePathCount() }.map_err(|e| format!("count: {e:?}"))?;
        let mut monitors = Vec::new();
        for index in 0..count {
            let path = take_string(
                unsafe { desktop.GetMonitorDevicePathAt(index) }.map_err(|e| format!("path: {e:?}"))?,
            );
            let id = wide(&path);
            let picture =
                take_string(unsafe { desktop.GetWallpaper(&id) }.map_err(|e| format!("picture: {e:?}"))?);
            let area = match unsafe { desktop.GetMonitorRECT(&id) } {
                Ok(rect) => Ok((rect.left, rect.top, rect.right, rect.bottom)),
                Err(error) => Err(error.code().0),
            };
            monitors.push(RawMonitor { path, picture, area });
        }
        let position = unsafe { desktop.GetPosition() }
            .map_err(|e| format!("position: {e:?}"))?
            .0;
        let color = unsafe { desktop.GetBackgroundColor() }
            .map_err(|e| format!("color: {e:?}"))?
            .0;
        let status = unsafe { desktop.GetStatus() }
            .map_err(|e| format!("status: {e:?}"))?
            .0;
        let slideshow = if status & DSS_SLIDESHOW.0 != 0 {
            let items = unsafe { desktop.GetSlideshow() }.map_err(|e| format!("slideshow: {e:?}"))?;
            let names = item_names(&items)?;
            let mut options = DESKTOP_SLIDESHOW_OPTIONS::default();
            let mut tick = 0u32;
            unsafe { desktop.GetSlideshowOptions(&mut options, &mut tick) }
                .map_err(|e| format!("slideshow options: {e:?}"))?;
            Some(RawSlideshow {
                items: names,
                options: options.0,
                tick,
            })
        } else {
            None
        };
        let spotlight = read_value(SPOTLIGHT, "EnabledState")?;
        let mut history = Vec::new();
        for name in HISTORY {
            history.push((name.to_owned(), read_value(WALLPAPERS, name)?));
        }
        Ok(Self {
            monitors,
            position,
            color,
            status,
            slideshow,
            spotlight,
            history,
        })
    }

    fn attached(&self) -> impl Iterator<Item = &RawMonitor> {
        self.monitors.iter().filter(|monitor| monitor.attached())
    }

    /// Why this desktop couldn't be put back, if it couldn't.
    fn unrestorable(&self) -> Option<String> {
        let spotlight_on = self.spotlight.as_ref().is_some_and(|value| {
            value.kind == REG_DWORD.0 && value.data.len() == 4 && value.data.iter().any(|byte| *byte != 0)
        });
        if spotlight_on {
            return Some("Windows Spotlight is on; no documented call turns it on again".to_owned());
        }
        if self.slideshow.is_none() {
            let empty = self
                .attached()
                .filter(|monitor| monitor.picture.is_empty())
                .count();
            if empty > 0 && empty < self.attached().count() {
                return Some("a color next to a picture can't be set again".to_owned());
            }
            // Without a slideshow each saved picture is set again, so it must still exist. (With one,
            // the current frame isn't set again: the restarted slideshow picks its own.)
            if self
                .attached()
                .any(|monitor| !monitor.picture.is_empty() && !Path::new(&monitor.picture).is_file())
            {
                return Some("a saved picture no longer exists".to_owned());
            }
        }
        if let Some(slideshow) = &self.slideshow {
            let com = match GuardCom::enter() {
                Ok(com) => com,
                Err(error) => return Some(error),
            };
            let unparsable = slideshow.items.iter().find(|name| !parses(name)).cloned();
            drop(com);
            if let Some(name) = unparsable {
                return Some(format!("the slideshow item {name:?} doesn't parse back"));
            }
        }
        None
    }

    /// Whether `now` shows this saved desktop again: fit, color, the slideshow, the recent pictures,
    /// and each attached monitor's picture. Without a slideshow the pictures are the saved ones; with
    /// one, the slideshow picks its own frames, but every attached monitor must show a picture that
    /// is not one of the tests' (`temp_root` is the canonical long temporary folder).
    fn shown_again(&self, now: &Self, temp_root: &std::ffi::OsStr) -> bool {
        let slideshow_bit = |status: i32| status & DSS_SLIDESHOW.0 != 0;
        let pictures = |desktop: &Self| -> Vec<(OsString, OsString)> {
            desktop
                .attached()
                .map(|monitor| (monitor.path.clone(), monitor.picture.clone()))
                .collect()
        };
        let frames_clean = || {
            now.attached()
                .all(|monitor| !monitor.picture.is_empty() && !is_test_picture(&monitor.picture, temp_root))
        };
        now.position == self.position
            && now.color == self.color
            && slideshow_bit(now.status) == slideshow_bit(self.status)
            && now.slideshow == self.slideshow
            && if self.slideshow.is_some() {
                frames_clean()
            } else {
                pictures(now) == pictures(self)
            }
            && now.history == self.history
    }

    /// Whether nothing changed but a running slideshow's next picture.
    fn same_apart_from_slideshow_frames(&self, now: &Self) -> bool {
        if self.slideshow.is_none() {
            return self == now;
        }
        let without_pictures = |desktop: &Self| {
            let mut copy = desktop.clone();
            for monitor in &mut copy.monitors {
                monitor.picture = OsString::new();
            }
            copy
        };
        without_pictures(self) == without_pictures(now)
    }
}

/// Saves the desktop when armed and puts it back; restores once more when dropped still armed.
struct Guard {
    saved: RawDesktop,
    /// The canonical long temporary folder, found once when armed (where a failure may panic), so
    /// that restoring never panics.
    temp_root: OsString,
    armed: bool,
}

impl Guard {
    /// Save the desktop, print it, and refuse (before any change) to start from one that couldn't
    /// be put back.
    #[allow(clippy::print_stderr)]
    fn arm() -> Self {
        let saved = RawDesktop::read().unwrap_or_else(|error| panic!("cannot read the desktop: {error}"));
        eprintln!("desktop before the test (to restore by hand if the guard fails): {saved:#?}");
        if let Some(reason) = saved.unrestorable() {
            panic!("refusing to change the desktop: {reason}");
        }
        let temp_root = long(&std::env::temp_dir()).into_os_string();
        Self {
            saved,
            temp_root,
            armed: true,
        }
    }

    /// Attempt every restore step, then verify with raw reads; disarm only when all succeeded.
    /// Errors of a required step fail the restore; errors of advancing a slideshow are only advisory:
    /// they are reported when the verification fails and dropped when it succeeds.
    fn restore(&mut self) -> Result<(), Vec<String>> {
        let mut errors = Vec::new();
        let mut advisory = Vec::new();
        match GuardCom::enter() {
            Ok(com) => {
                self.restore_desktop(&mut errors, &mut advisory);
                drop(com);
            }
            Err(error) => errors.push(error),
        }
        for (name, value) in &self.saved.history {
            if let Err(error) = write_value(WALLPAPERS, name, value.as_ref()) {
                errors.push(error);
            }
        }
        let start = Instant::now();
        let mut retried = false;
        let verified = loop {
            if let Ok(now) = RawDesktop::read() {
                if self.saved.shown_again(&now, &self.temp_root) {
                    break true;
                }
                // Halfway, once: advance the slideshow again on the monitors still showing a test
                // picture (never a clean one, never all at once, no restart of the slideshow).
                if self.saved.slideshow.is_some() && !retried && start.elapsed() >= RESTORE_WAIT / 2 {
                    retried = true;
                    let left: Vec<OsString> = now
                        .attached()
                        .filter(|monitor| is_test_picture(&monitor.picture, &self.temp_root))
                        .map(|monitor| monitor.path.clone())
                        .collect();
                    if !left.is_empty() {
                        Self::advance_again(&left, &mut advisory);
                    }
                }
            }
            if start.elapsed() >= RESTORE_WAIT {
                break false;
            }
            std::thread::sleep(Duration::from_millis(100));
        };
        if !verified {
            errors.append(&mut advisory);
            errors.push("the restored desktop did not read back as saved".to_owned());
        }
        if errors.is_empty() {
            self.armed = false;
            Ok(())
        } else {
            Err(errors)
        }
    }

    /// The halfway retry's advance, with the guard's own COM and desktop object.
    fn advance_again(monitors: &[OsString], advisory: &mut Vec<String>) {
        match GuardCom::enter() {
            Ok(com) => {
                match desktop_wallpaper() {
                    Ok(desktop) => advance(&desktop, monitors, advisory),
                    Err(error) => advisory.push(error),
                }
                drop(com);
            }
            Err(error) => advisory.push(error),
        }
    }

    fn restore_desktop(&self, errors: &mut Vec<String>, advisory: &mut Vec<String>) {
        let desktop = match desktop_wallpaper() {
            Ok(desktop) => desktop,
            Err(error) => {
                errors.push(error);
                return;
            }
        };
        let saved = &self.saved;
        if let Err(error) = unsafe { desktop.SetPosition(DESKTOP_WALLPAPER_POSITION(saved.position)) } {
            errors.push(format!("SetPosition: {error:?}"));
        }
        if let Err(error) = unsafe { desktop.SetBackgroundColor(COLORREF(saved.color)) } {
            errors.push(format!("SetBackgroundColor: {error:?}"));
        }
        // A saved slideshow's frames are not set again: the restarted slideshow picks its own, and a
        // frame may be a test picture that no longer exists.
        if saved.slideshow.is_none() {
            if saved.attached().all(|monitor| monitor.picture.is_empty()) {
                if let Err(error) = unsafe { desktop.SetWallpaper(PCWSTR::null(), w!("")) } {
                    errors.push(format!("SetWallpaper(null): {error:?}"));
                }
            } else {
                for monitor in saved.attached() {
                    if let Err(error) =
                        unsafe { desktop.SetWallpaper(&wide(&monitor.path), &wide(&monitor.picture)) }
                    {
                        errors.push(format!("SetWallpaper({:?}): {error:?}", monitor.path));
                    }
                }
            }
        }
        if let Some(slideshow) = &saved.slideshow {
            match rebuild(&slideshow.items) {
                Ok(items) => {
                    if let Err(error) = unsafe { desktop.SetSlideshow(&items) } {
                        errors.push(format!("SetSlideshow: {error:?}"));
                    }
                }
                Err(error) => errors.push(error),
            }
            if let Err(error) = unsafe {
                desktop.SetSlideshowOptions(DESKTOP_SLIDESHOW_OPTIONS(slideshow.options), slideshow.tick)
            } {
                errors.push(format!("SetSlideshowOptions: {error:?}"));
            }
            // Show a slideshow picture on every monitor now rather than at the next tick.
            let monitors: Vec<OsString> = saved.attached().map(|monitor| monitor.path.clone()).collect();
            advance(&desktop, &monitors, advisory);
        }
    }
}

impl Drop for Guard {
    #[allow(clippy::print_stderr)]
    fn drop(&mut self) {
        if self.armed
            && let Err(errors) = self.restore()
        {
            eprintln!(
                "the desktop could not be restored: {errors:?}; saved: {:#?}",
                self.saved
            );
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------------------------

/// The canonical long form of an existing path, without the `\\?\` prefix.
fn long(path: &Path) -> PathBuf {
    let canonical = std::fs::canonicalize(path).unwrap();
    let wide: Vec<u16> = canonical.as_os_str().encode_wide().collect();
    let prefix: Vec<u16> = r"\\?\".encode_utf16().collect();
    let rest = wide.strip_prefix(prefix.as_slice()).unwrap_or(&wide);
    PathBuf::from(OsString::from_wide(rest))
}

/// A small solid PNG in `dir`, by its canonical long path.
fn png(dir: &TempDir, name: &str, width: u32, height: u32, color: [u8; 4]) -> PathBuf {
    let path = dir.join(name);
    wic::png(&path, width, height, color);
    long(&path)
}

fn distinct_color(index: usize) -> [u8; 4] {
    let step = u8::try_from(index % 8).unwrap() * 30;
    [0x20 + step, 0x80, 0xE0 - step, 0xFF]
}

fn lasting(cause: FailureCause) -> Failure {
    Failure::lasting(cause)
}

fn unknown_display() -> DisplayKey {
    DisplayKey("0000000000000000".to_owned())
}

fn current() -> OwnBackground {
    by_default::<yaw_windows::wallpaper::WindowsWallpaper>()
        .current()
        .unwrap()
}

fn displays() -> Vec<DisplayKey> {
    by_default::<yaw_windows::wallpaper::WindowsWallpaper>()
        .displays()
        .unwrap()
}

// ---------------------------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------------------------

#[test]
#[ignore = "desktop test: changes the real desktop; run only with the maintainer"]
fn reads_every_connected_display() {
    use yaw_windows::wallpaper::display_key;

    let first = displays();
    assert!(!first.is_empty(), "at least one display");
    for key in &first {
        assert_eq!(key.0.len(), 16, "{key:?}");
        assert!(
            key.0
                .chars()
                .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c)),
            "{key:?}"
        );
    }
    let unique: std::collections::BTreeSet<_> = first.iter().collect();
    assert_eq!(unique.len(), first.len(), "unique keys");
    assert_eq!(displays(), first, "stable keys");
    let now = current();
    assert_eq!(now.pictures.keys().cloned().collect::<Vec<_>>(), {
        let mut sorted = first.clone();
        sorted.sort();
        sorted
    });

    // Cross-check with the raw reading: the attached monitors, in Windows' order, and their pictures.
    let raw = RawDesktop::read().unwrap();
    let raw_keys: Vec<DisplayKey> = raw
        .attached()
        .map(|monitor| display_key(monitor.path.to_str().unwrap()).unwrap())
        .collect();
    assert_eq!(raw_keys, first);
    for (monitor, key) in raw.attached().zip(&raw_keys) {
        let expected = (!monitor.picture.is_empty()).then(|| PathBuf::from(&monitor.picture));
        assert_eq!(now.pictures.get(key), Some(&expected), "{key:?}");
    }
}

#[test]
#[ignore = "desktop test: changes the real desktop; run only with the maintainer"]
fn sets_a_picture_on_each_display() {
    use yaw_windows::wallpaper::WindowsWallpaper;

    let dir = TempDir::new();
    let mut guard = Guard::arm();
    let mut wallpaper: WindowsWallpaper = by_default();
    let keys = wallpaper.displays().unwrap();

    // Each display in turn gets its own picture; the others keep theirs.
    for (index, key) in keys.iter().enumerate() {
        let picture = png(
            &dir,
            &format!("display-{index}.png"),
            32,
            24,
            distinct_color(index),
        );
        let before = wallpaper.current().unwrap();
        assert_eq!(wallpaper.set_picture(key, &picture), Ok(()), "{key:?}");
        let after = wallpaper.current().unwrap();
        assert_eq!(after.pictures.get(key), Some(&Some(picture.clone())), "{key:?}");
        assert_eq!(after.rotation, None);
        for other in keys.iter().filter(|other| *other != key) {
            assert_eq!(after.pictures.get(other), before.pictures.get(other), "{other:?}");
        }
    }

    // One picture on every display.
    let shared = png(&dir, "shared.png", 32, 24, [0x40, 0xA0, 0x40, 0xFF]);
    for key in &keys {
        assert_eq!(wallpaper.set_picture(key, &shared), Ok(()), "{key:?}");
    }
    let after = wallpaper.current().unwrap();
    for key in &keys {
        assert_eq!(after.pictures.get(key), Some(&Some(shared.clone())), "{key:?}");
    }
    assert_eq!(after.rotation, None);

    assert_eq!(guard.restore(), Ok(()));
}

#[test]
#[ignore = "desktop test: changes the real desktop; run only with the maintainer"]
fn sets_each_fit_and_the_empty_space_color() {
    use yaw_windows::wallpaper::WindowsWallpaper;

    let dir = TempDir::new();
    let mut guard = Guard::arm();
    let mut wallpaper: WindowsWallpaper = by_default();
    let picture = png(&dir, "small.png", 64, 48, [0xC0, 0x60, 0x20, 0xFF]);
    for key in wallpaper.displays().unwrap() {
        assert_eq!(wallpaper.set_picture(&key, &picture), Ok(()), "{key:?}");
    }

    for fit in [
        Fit::Fill,
        Fit::Fit,
        Fit::Stretch,
        Fit::Tile,
        Fit::Center,
        Fit::Span,
    ] {
        assert_eq!(wallpaper.set_fit(fit), Ok(()), "{fit:?}");
        assert_eq!(wallpaper.current().unwrap().fit, fit);
    }
    assert_eq!(wallpaper.set_fit(Fit::Center), Ok(()));
    assert_eq!(wallpaper.set_color(BLUE), Ok(()));
    let now = wallpaper.current().unwrap();
    assert_eq!(now.fit, Fit::Center);
    assert_eq!(now.color, BLUE);

    assert_eq!(guard.restore(), Ok(()));
}

#[test]
#[ignore = "desktop test: changes the real desktop; run only with the maintainer"]
fn sets_a_color_on_every_display() {
    use yaw_windows::wallpaper::WindowsWallpaper;

    let dir = TempDir::new();
    let mut guard = Guard::arm();
    let mut wallpaper: WindowsWallpaper = by_default();
    let keys = wallpaper.displays().unwrap();
    for (index, key) in keys.iter().enumerate() {
        let picture = png(
            &dir,
            &format!("display-{index}.png"),
            32,
            24,
            distinct_color(index),
        );
        assert_eq!(wallpaper.set_picture(key, &picture), Ok(()), "{key:?}");
    }

    // Clearing one display clears every display.
    let first = keys.first().unwrap();
    assert_eq!(wallpaper.clear_picture(first), Ok(()));
    let now = wallpaper.current().unwrap();
    assert!(now.pictures.values().all(Option::is_none), "{now:?}");

    assert_eq!(wallpaper.set_color(BLUE), Ok(()));
    let now = wallpaper.current().unwrap();
    assert!(now.pictures.values().all(Option::is_none), "{now:?}");
    assert_eq!(now.color, BLUE);
    assert_eq!(now.rotation, None);

    assert_eq!(guard.restore(), Ok(()));
}

#[test]
#[ignore = "desktop test: changes the real desktop; run only with the maintainer"]
fn restarts_windows_slideshows_and_turns_them_off() {
    use yaw_windows::wallpaper::WindowsWallpaper;

    let dir = TempDir::new();
    let folder = dir.dir("rotation");
    wic::png(&folder.join("one.png"), 32, 24, distinct_color(1));
    wic::png(&folder.join("two.png"), 32, 24, distinct_color(2));
    let folder = long(&folder);
    let chosen = vec![
        png(&dir, "c.png", 32, 24, distinct_color(3)),
        png(&dir, "a.png", 32, 24, distinct_color(4)),
        png(&dir, "b.png", 32, 24, distinct_color(5)),
    ];
    let still = png(&dir, "still.png", 32, 24, distinct_color(6));
    let mut guard = Guard::arm();
    let mut wallpaper: WindowsWallpaper = by_default();
    let first = wallpaper.displays().unwrap().first().cloned().unwrap();

    // A folder: restarted with its options; a picture turns it off.
    let rotation = WindowsRotation::Slideshow {
        folder,
        interval_ms: 600_000,
        shuffle: true,
    };
    assert_eq!(wallpaper.start_rotation(&rotation), Ok(()));
    assert_eq!(wallpaper.current().unwrap().rotation, Some(rotation));
    assert_eq!(wallpaper.set_picture(&first, &still), Ok(()));
    assert_eq!(wallpaper.current().unwrap().rotation, None);

    // Chosen pictures: read back in their order with their options; clearing turns it off.
    let rotation = WindowsRotation::Pictures {
        pictures: chosen,
        interval_ms: 1_800_000,
        shuffle: false,
    };
    assert_eq!(wallpaper.start_rotation(&rotation), Ok(()));
    assert_eq!(wallpaper.current().unwrap().rotation, Some(rotation));
    assert_eq!(wallpaper.clear_picture(&first), Ok(()));
    assert_eq!(wallpaper.current().unwrap().rotation, None);

    assert_eq!(guard.restore(), Ok(()));
}

#[test]
#[ignore = "desktop test: changes the real desktop; run only with the maintainer"]
fn restarting_a_slideshow_shows_its_pictures_on_every_display() {
    use yaw_windows::wallpaper::WindowsWallpaper;

    let dir = TempDir::new();
    let folder = dir.dir("advance");
    wic::png(&folder.join("one.png"), 32, 24, distinct_color(1));
    wic::png(&folder.join("two.png"), 32, 24, distinct_color(2));
    wic::png(&folder.join("three.png"), 32, 24, distinct_color(3));
    let folder = long(&folder);
    let chosen = vec![
        png(&dir, "c.png", 32, 24, distinct_color(4)),
        png(&dir, "a.png", 32, 24, distinct_color(5)),
        png(&dir, "b.png", 32, 24, distinct_color(6)),
    ];
    let yaw = png(&dir, "yaw.png", 32, 24, distinct_color(7));
    let mut guard = Guard::arm();
    let mut wallpaper: WindowsWallpaper = by_default();
    let displays = wallpaper.displays().unwrap();
    assert!(!displays.is_empty());

    // A one-day interval: Windows' own timer can't change a display during the wait.
    let cases = [
        (
            WindowsRotation::Slideshow {
                folder,
                interval_ms: 86_400_000,
                shuffle: false,
            },
            ["one.png", "two.png", "three.png"],
        ),
        (
            WindowsRotation::Pictures {
                pictures: chosen,
                interval_ms: 86_400_000,
                shuffle: false,
            },
            ["c.png", "a.png", "b.png"],
        ),
    ];
    for (rotation, names) in cases {
        // YAW's picture on every display (this turns Windows' slideshow off), read back raw.
        for display in &displays {
            assert_eq!(wallpaper.set_picture(display, &yaw), Ok(()));
        }
        let before = RawDesktop::read().unwrap();
        assert!(
            before
                .attached()
                .all(|monitor| monitor.picture.as_os_str() == yaw.as_os_str()),
            "YAW's picture is not on every display: {before:#?}"
        );

        assert_eq!(wallpaper.start_rotation(&rotation), Ok(()));

        // Right after the restart, every display leaves YAW's picture for one of the slideshow's.
        let start = Instant::now();
        let mut last = None;
        let shown = loop {
            let reading = RawDesktop::read();
            if let Ok(now) = &reading
                && now
                    .attached()
                    .all(|monitor| named_one_of(&monitor.picture, &names))
            {
                break true;
            }
            last = Some(reading);
            if start.elapsed() >= ADVANCE_WAIT {
                break false;
            }
            std::thread::sleep(Duration::from_millis(100));
        };
        assert!(
            shown,
            "after {ADVANCE_WAIT:?}, not every display shows a picture of {rotation:?}: {last:#?}"
        );
    }

    assert_eq!(guard.restore(), Ok(()));
}

#[test]
#[ignore = "desktop test: changes the real desktop; run only with the maintainer"]
fn labels_failures_without_changing_the_desktop() {
    use yaw_windows::wallpaper::WindowsWallpaper;

    let dir = TempDir::new();
    let picture = png(&dir, "valid.png", 32, 24, distinct_color(7));
    let mut guard = Guard::arm();
    let before = RawDesktop::read().unwrap();
    let mut wallpaper: WindowsWallpaper = by_default();

    assert_eq!(
        wallpaper.set_picture(&unknown_display(), &picture),
        Err(lasting(FailureCause::NotFound))
    );
    assert_eq!(
        wallpaper.clear_picture(&unknown_display()),
        Err(lasting(FailureCause::NotFound))
    );
    assert_eq!(
        wallpaper.start_rotation(&WindowsRotation::Spotlight),
        Err(lasting(FailureCause::Unsupported))
    );

    let after = RawDesktop::read().unwrap();
    assert!(
        before.same_apart_from_slideshow_frames(&after),
        "before {before:#?}\nafter {after:#?}"
    );

    assert_eq!(guard.restore(), Ok(()));
}

#[test]
#[ignore = "desktop test: changes the real desktop; run only with the maintainer"]
fn keeps_the_spelling_of_the_picture_path() {
    use yaw_windows::wallpaper::WindowsWallpaper;

    let dir = TempDir::new();
    let picture = png(&dir, "spelling.png", 32, 24, distinct_color(0));
    // The same file, with its name in another letter case than on disk.
    let respelled = picture.with_file_name("SPELLING.PNG");
    let mut guard = Guard::arm();
    let mut wallpaper: WindowsWallpaper = by_default();
    let first = wallpaper.displays().unwrap().first().cloned().unwrap();

    assert_eq!(wallpaper.set_picture(&first, &respelled), Ok(()));
    assert_eq!(
        wallpaper.current().unwrap().pictures.get(&first),
        Some(&Some(respelled.clone()))
    );

    assert_eq!(guard.restore(), Ok(()));
}

#[test]
#[ignore = "desktop test: changes the real desktop; run only with the maintainer"]
fn keeps_the_callers_com_apartment() {
    use yaw_windows::wallpaper::WindowsWallpaper;

    let dir = TempDir::new();
    let picture = png(&dir, "apartment.png", 32, 24, distinct_color(2));

    wic::assert_com_kept_in_every_apartment(
        Arc::new(|| {
            let keys = by_default::<WindowsWallpaper>().displays();
            assert!(keys.as_ref().is_ok_and(|keys| !keys.is_empty()), "{keys:?}");
        }),
        Arc::new(move || {
            assert_eq!(
                by_default::<WindowsWallpaper>().set_picture(&unknown_display(), &picture),
                Err(lasting(FailureCause::NotFound))
            );
        }),
    );
}
