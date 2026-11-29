//! Stateless desktop wallpaper calls with bounded confirmation and lossless shell snapshots.
use crate::{com::Apartment, failure, folder::has_nul, picture};
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::time::Duration;
use windows::Win32::Foundation::*;
use windows::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, IBindCtx};
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;
use windows::core::{HRESULT, HSTRING, PCWSTR, PWSTR, w};
use yaw_core::appearance::{Color, Fit};
use yaw_core::interfaces::{Failure, FailureCause, Wallpaper};
use yaw_core::state::{DisplayKey, OwnBackground, WindowsRotation};

#[derive(Debug, Default)]
pub struct WindowsWallpaper;
pub const SPOTLIGHT_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\DesktopSpotlight\Settings";
pub const CONFIRM_POLL: Duration = Duration::from_millis(50);
pub const CONFIRM_CHECKS: u32 = 101;
fn not_found() -> Failure {
    Failure::lasting(FailureCause::NotFound)
}
fn not_ready() -> Failure {
    Failure::short_lived(FailureCause::NotReady)
}
fn map(e: windows::core::Error) -> Failure {
    label(e.code())
}

/// Map Explorer and RPC availability failures, otherwise use the shared OS mapping.
pub fn label(code: HRESULT) -> Failure {
    if matches!(
        code.0 as u32,
        0x80080005
            | 0x80080008
            | 0x80040154
            | 0x80010108
            | 0x80010007
            | 0x80010012
            | 0x80010001
            | 0x8001010a
            | 0x8001010b
            | 0x800706ba
            | 0x800706be
    ) {
        not_ready()
    } else {
        failure::from_hresult(code)
    }
}
/// Hash only the ASCII-case-folded monitor path; never expose its raw hardware identity.
pub fn display_key(monitor_path: &str) -> Result<DisplayKey, Failure> {
    let mut digest = [0u8; 32];
    let folded = monitor_path.to_ascii_lowercase();
    // BCrypt's predefined SHA-256 provider requires no owned provider handle.
    let status = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, folded.as_bytes(), &mut digest) };
    if status.is_err() {
        return Err(Failure::short_lived(FailureCause::Other));
    }
    let hash = digest.iter().take(8).map(|b| format!("{b:02x}")).collect();
    Ok(DisplayKey(hash))
}
/// Only an empty rectangle or invalid monitor ID means disconnected.
pub fn attached(rect: windows::core::Result<RECT>) -> Result<bool, Failure> {
    match rect {
        Ok(r) => Ok(r.right > r.left && r.bottom > r.top),
        Err(e) if e.code() == E_INVALIDARG => Ok(false),
        Err(e) => Err(map(e)),
    }
}
/// Read Spotlight's own undocumented DWORD, without changing any registry value.
pub fn spotlight_enabled(subkey: &str) -> Result<bool, Failure> {
    let mut value = 0u32;
    let mut size = 4;
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(subkey),
            w!("EnabledState"),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut value as *mut u32).cast()),
            Some(&mut size),
        )
    };
    match result {
        ERROR_SUCCESS => Ok(value != 0),
        ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND | ERROR_UNSUPPORTED_TYPE | ERROR_DATATYPE_MISMATCH => {
            Ok(false)
        }
        other => Err(failure::from_io(&std::io::Error::from_raw_os_error(
            other.0 as i32,
        ))),
    }
}
/// Immediate first read followed by at most one hundred waits.
pub fn confirm(
    mut check: impl FnMut() -> Result<bool, Failure>,
    mut wait: impl FnMut(Duration),
) -> Result<(), Failure> {
    for i in 0..CONFIRM_CHECKS {
        if check()? {
            return Ok(());
        }
        if i + 1 < CONFIRM_CHECKS {
            wait(CONFIRM_POLL);
        }
    }
    Err(not_ready())
}
pub fn position(fit: Fit) -> DESKTOP_WALLPAPER_POSITION {
    match fit {
        Fit::Fill => DWPOS_FILL,
        Fit::Fit => DWPOS_FIT,
        Fit::Stretch => DWPOS_STRETCH,
        Fit::Tile => DWPOS_TILE,
        Fit::Center => DWPOS_CENTER,
        Fit::Span => DWPOS_SPAN,
    }
}
pub fn fit(position: DESKTOP_WALLPAPER_POSITION) -> Fit {
    match position {
        DWPOS_CENTER => Fit::Center,
        DWPOS_FIT => Fit::Fit,
        DWPOS_STRETCH => Fit::Stretch,
        DWPOS_TILE => Fit::Tile,
        DWPOS_SPAN => Fit::Span,
        _ => Fit::Fill,
    }
}
pub fn colorref(color: Color) -> COLORREF {
    COLORREF(u32::from(color.r) | (u32::from(color.g) << 8) | (u32::from(color.b) << 16))
}
pub fn color(value: COLORREF) -> Color {
    let [r, g, b, _] = value.0.to_le_bytes();
    Color::rgb(r, g, b)
}

// Each returned shell string is a COM task allocation, including strings obtained before later errors.
struct Text(PWSTR);
impl Text {
    fn path(&self) -> PathBuf {
        if self.0.is_null() {
            return PathBuf::new();
        }
        // The shell returns a valid, terminated UTF-16 allocation; preserve its spelling exactly.
        let wide = unsafe { self.0.as_wide() };
        PathBuf::from(OsString::from_wide(wide))
    }
}
impl Drop for Text {
    fn drop(&mut self) {
        unsafe { CoTaskMemFree(Some(self.0.0.cast())) };
    }
}
struct Pidl(*mut ITEMIDLIST);
impl Drop for Pidl {
    fn drop(&mut self) {
        unsafe { ILFree(Some(self.0.cast_const())) };
    }
}

/// Read every parsing name in order. The caller must hold a COM apartment.
pub fn rotation_from(
    items: &IShellItemArray,
    shuffle: bool,
    interval_ms: u32,
) -> Result<Option<WindowsRotation>, Failure> {
    let mut pictures = Vec::new();
    unsafe {
        for i in 0..items.GetCount().map_err(map)? {
            let item = items.GetItemAt(i).map_err(map)?;
            pictures.push(Text(item.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING).map_err(map)?).path());
        }
    }
    if pictures.len() == 1 {
        Ok(pictures
            .into_iter()
            .next()
            .map(|folder| WindowsRotation::Slideshow {
                folder,
                interval_ms,
                shuffle,
            }))
    } else if pictures.is_empty() {
        Ok(None)
    } else {
        Ok(Some(WindowsRotation::Pictures {
            pictures,
            interval_ms,
            shuffle,
        }))
    }
}
/// Rebuild a shell selection, skipping deleted chosen files. The caller must hold COM.
pub fn slideshow_items(rotation: &WindowsRotation) -> Result<IShellItemArray, Failure> {
    match rotation {
        WindowsRotation::Spotlight => Err(Failure::lasting(FailureCause::Unsupported)),
        WindowsRotation::Slideshow { folder, .. } => {
            if has_nul(folder) {
                return Err(not_found());
            }
            unsafe {
                let item: IShellItem =
                    SHCreateItemFromParsingName(&HSTRING::from(folder.as_os_str()), None::<&IBindCtx>)
                        .map_err(map)?;
                SHCreateShellItemArrayFromShellItem(&item).map_err(map)
            }
        }
        WindowsRotation::Pictures { pictures, .. } => {
            let mut owned = Vec::new();
            for path in pictures {
                if has_nul(path) {
                    continue;
                }
                let mut pidl = Pidl(std::ptr::null_mut());
                let parsed = unsafe {
                    SHParseDisplayName(
                        &HSTRING::from(path.as_os_str()),
                        None::<&IBindCtx>,
                        &mut pidl.0,
                        0,
                        None,
                    )
                };
                match parsed {
                    Ok(()) => owned.push(pidl),
                    Err(e) if label(e.code()).cause == FailureCause::NotFound => {}
                    Err(e) => return Err(map(e)),
                }
            }
            if owned.is_empty() {
                return Err(not_found());
            }
            let pointers: Vec<_> = owned.iter().map(|p| p.0.cast_const()).collect();
            unsafe { SHCreateShellItemArrayFromIDLists(&pointers).map_err(map) }
        }
    }
}
fn desktop() -> Result<IDesktopWallpaper, Failure> {
    unsafe { CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL) }.map_err(|_| not_ready())
}
fn monitors(desktop: &IDesktopWallpaper) -> Result<Vec<(HSTRING, DisplayKey)>, Failure> {
    let mut result = Vec::new();
    unsafe {
        for i in 0..desktop.GetMonitorDevicePathCount().map_err(map)? {
            let raw = Text(desktop.GetMonitorDevicePathAt(i).map_err(map)?);
            let id = HSTRING::from(raw.path().as_os_str());
            if attached(desktop.GetMonitorRECT(&id))? {
                result.push((id.clone(), display_key(&id.to_string_lossy())?));
            }
        }
    }
    Ok(result)
}
/// The size in physical pixels of the attached monitor with key `display` (read only); no such display is
/// Lasting/NotFound.
pub fn monitor_size(display: &DisplayKey) -> Result<(u32, u32), Failure> {
    let _apartment = Apartment::enter()?;
    let desktop = desktop()?;
    let (id, _) = monitors(&desktop)?
        .into_iter()
        .find(|(_, key)| key == display)
        .ok_or_else(not_found)?;
    let rect = unsafe { desktop.GetMonitorRECT(&id) }.map_err(map)?;
    let side = |low: i32, high: i32| {
        u32::try_from(i64::from(high) - i64::from(low))
            .map_err(|_| Failure::lasting(FailureCause::Unsupported))
    };
    Ok((side(rect.left, rect.right)?, side(rect.top, rect.bottom)?))
}
fn read_picture(desktop: &IDesktopWallpaper, id: &HSTRING) -> Result<Option<PathBuf>, Failure> {
    let path = Text(unsafe { desktop.GetWallpaper(id) }.map_err(map)?).path();
    Ok((!path.as_os_str().is_empty()).then_some(path))
}
fn off(desktop: &IDesktopWallpaper) -> Result<bool, Failure> {
    Ok(!spotlight_enabled(SPOTLIGHT_KEY)?
        && unsafe { desktop.GetStatus() }.map_err(map)?.0 & DSS_SLIDESHOW.0 == 0)
}
fn options(desktop: &IDesktopWallpaper) -> Result<(bool, u32), Failure> {
    let mut options = DESKTOP_SLIDESHOW_OPTIONS(0);
    let mut tick = 0;
    unsafe { desktop.GetSlideshowOptions(&mut options, &mut tick) }.map_err(map)?;
    Ok((options.0 & DSO_SHUFFLEIMAGES.0 != 0, tick))
}
/// Finish a restart of Windows' slideshow (DESIGN.md §5.2). A restart Windows didn't confirm passes
/// its failure on and advances nothing. Otherwise the slideshow advances once on every listed monitor,
/// each by its own ID, in order: a null ID would advance only the monitor due to change next. Best
/// effort: a failed listing advances nothing and a failed advance doesn't stop the others; neither
/// fails the restart, and such a display changes at the slideshow's next change.
pub fn advance_after_restart(
    restarted: Result<(), Failure>,
    monitors: impl FnOnce() -> Result<Vec<HSTRING>, Failure>,
    mut advance: impl FnMut(&HSTRING) -> windows::core::Result<()>,
) -> Result<(), Failure> {
    restarted?;
    if let Ok(ids) = monitors() {
        for id in &ids {
            let _ = advance(id);
        }
    }
    Ok(())
}
impl Wallpaper for WindowsWallpaper {
    fn displays(&mut self) -> Result<Vec<DisplayKey>, Failure> {
        let _apartment = Apartment::enter()?;
        let desktop = desktop()?;
        Ok(monitors(&desktop)?.into_iter().map(|(_, key)| key).collect())
    }
    fn current(&mut self) -> Result<OwnBackground, Failure> {
        let _apartment = Apartment::enter()?;
        let desktop = desktop()?;
        let mut pictures = std::collections::BTreeMap::new();
        for (id, key) in monitors(&desktop)? {
            pictures.insert(key, read_picture(&desktop, &id)?);
        }
        let rotation = if spotlight_enabled(SPOTLIGHT_KEY)? {
            Some(WindowsRotation::Spotlight)
        } else if unsafe { desktop.GetStatus() }.map_err(map)?.0 & DSS_SLIDESHOW.0 != 0 {
            let (shuffle, tick) = options(&desktop)?;
            rotation_from(&unsafe { desktop.GetSlideshow() }.map_err(map)?, shuffle, tick)?
        } else {
            None
        };
        Ok(OwnBackground {
            pictures,
            fit: fit(unsafe { desktop.GetPosition() }.map_err(map)?),
            color: color(unsafe { desktop.GetBackgroundColor() }.map_err(map)?),
            rotation,
        })
    }
    fn set_picture(&mut self, display: &DisplayKey, path: &Path) -> Result<(), Failure> {
        if has_nul(path) {
            return Err(not_found());
        }
        picture::format(path)?;
        let _apartment = Apartment::enter()?;
        let desktop = desktop()?;
        let monitors = monitors(&desktop)?;
        let (id, _) = monitors
            .iter()
            .find(|(_, key)| key == display)
            .ok_or_else(not_found)?;
        let mut all_same = true;
        for (other, key) in &monitors {
            if key != display && read_picture(&desktop, other)?.as_deref() != Some(path) {
                all_same = false;
            }
        }
        let target = if all_same {
            PCWSTR::null()
        } else {
            PCWSTR(id.as_ptr())
        };
        unsafe { desktop.SetWallpaper(target, &HSTRING::from(path.as_os_str())) }.map_err(map)?;
        confirm(
            || Ok(read_picture(&desktop, id)?.as_deref() == Some(path) && off(&desktop)?),
            std::thread::sleep,
        )
    }
    fn set_picture_everywhere(&mut self, displays: &[DisplayKey], path: &Path) -> Result<(), Failure> {
        if displays.is_empty() {
            return Ok(());
        }
        if has_nul(path) {
            return Err(not_found());
        }
        picture::format(path)?;
        let _apartment = Apartment::enter()?;
        let desktop = desktop()?;
        let monitors = monitors(&desktop)?;
        let ids = displays
            .iter()
            .map(|display| {
                monitors
                    .iter()
                    .find(|(_, key)| key == display)
                    .map(|(id, _)| id)
                    .ok_or_else(not_found)
            })
            .collect::<Result<Vec<_>, Failure>>()?;
        // One null-monitor-ID call: Windows spans only a picture set on every display at once.
        unsafe { desktop.SetWallpaper(PCWSTR::null(), &HSTRING::from(path.as_os_str())) }.map_err(map)?;
        confirm(
            || {
                for id in &ids {
                    if read_picture(&desktop, id)?.as_deref() != Some(path) {
                        return Ok(false);
                    }
                }
                off(&desktop)
            },
            std::thread::sleep,
        )
    }
    fn clear_picture(&mut self, display: &DisplayKey) -> Result<(), Failure> {
        let _apartment = Apartment::enter()?;
        let desktop = desktop()?;
        let monitors = monitors(&desktop)?;
        let (id, _) = monitors
            .iter()
            .find(|(_, key)| key == display)
            .ok_or_else(not_found)?;
        unsafe { desktop.SetWallpaper(PCWSTR::null(), w!("")) }.map_err(map)?;
        confirm(
            || Ok(read_picture(&desktop, id)?.is_none() && off(&desktop)?),
            std::thread::sleep,
        )
    }
    fn set_fit(&mut self, value: Fit) -> Result<(), Failure> {
        let _apartment = Apartment::enter()?;
        let desktop = desktop()?;
        let native = position(value);
        unsafe { desktop.SetPosition(native) }.map_err(map)?;
        confirm(
            || Ok(unsafe { desktop.GetPosition() }.map_err(map)? == native),
            std::thread::sleep,
        )
    }
    fn set_color(&mut self, value: Color) -> Result<(), Failure> {
        let _apartment = Apartment::enter()?;
        let desktop = desktop()?;
        let native = colorref(value);
        unsafe { desktop.SetBackgroundColor(native) }.map_err(map)?;
        confirm(
            || Ok(unsafe { desktop.GetBackgroundColor() }.map_err(map)? == native),
            std::thread::sleep,
        )
    }
    fn start_rotation(&mut self, rotation: &WindowsRotation) -> Result<(), Failure> {
        let (shuffle, tick) = match rotation {
            WindowsRotation::Spotlight => return Err(Failure::lasting(FailureCause::Unsupported)),
            WindowsRotation::Slideshow {
                shuffle, interval_ms, ..
            }
            | WindowsRotation::Pictures {
                shuffle, interval_ms, ..
            } => (*shuffle, *interval_ms),
        };
        let _apartment = Apartment::enter()?;
        let items = slideshow_items(rotation)?;
        let desktop = desktop()?;
        unsafe {
            desktop.SetSlideshow(&items).map_err(map)?;
            desktop
                .SetSlideshowOptions(
                    if shuffle {
                        DSO_SHUFFLEIMAGES
                    } else {
                        DESKTOP_SLIDESHOW_OPTIONS(0)
                    },
                    tick,
                )
                .map_err(map)?;
        }
        let restarted = confirm(
            || {
                if unsafe { desktop.GetStatus() }.map_err(map)?.0 & DSS_SLIDESHOW.0 == 0
                    || options(&desktop)? != (shuffle, tick)
                {
                    return Ok(false);
                }
                unsafe {
                    let current = desktop.GetSlideshow().map_err(map)?;
                    let count = items.GetCount().map_err(map)?;
                    if current.GetCount().map_err(map)? != count {
                        return Ok(false);
                    }
                    for i in 0..count {
                        if current
                            .GetItemAt(i)
                            .map_err(map)?
                            .Compare(
                                &items.GetItemAt(i).map_err(map)?,
                                (SICHINT_CANONICAL.0 | SICHINT_TEST_FILESYSPATH_IF_NOT_EQUAL.0) as u32,
                            )
                            .map_err(map)?
                            != 0
                        {
                            return Ok(false);
                        }
                    }
                }
                Ok(true)
            },
            std::thread::sleep,
        );
        // Windows keeps each display's picture until the slideshow's next change: show the next one now.
        advance_after_restart(
            restarted,
            || Ok(monitors(&desktop)?.into_iter().map(|(id, _)| id).collect()),
            |id| unsafe { desktop.AdvanceSlideshow(id, DSD_FORWARD) },
        )
    }
}
