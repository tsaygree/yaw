//! Owned small and big icons for a native window.
use std::ffi::c_void;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIcon, DestroyIcon, GetSystemMetrics, HICON, ICON_BIG, ICON_SMALL, IsWindow, SM_CXICON, SM_CXSMICON,
    SendMessageW, WM_SETICON,
};
use yaw_core::interfaces::{Failure, FailureCause};

/// System-DPI small and big icon widths.
pub fn sizes() -> (u32, u32) {
    // SAFETY: these system metrics need no pointer or initialization.
    unsafe {
        (
            u32::try_from(GetSystemMetrics(SM_CXSMICON))
                .ok()
                .filter(|n| *n > 0)
                .unwrap_or(16),
            u32::try_from(GetSystemMetrics(SM_CXICON))
                .ok()
                .filter(|n| *n > 0)
                .unwrap_or(32),
        )
    }
}

/// Only the two handles created here are owned; foreign WM_SETICON results are never destroyed.
pub struct WindowIcons {
    small: isize,
    big: isize,
}
impl Drop for WindowIcons {
    fn drop(&mut self) {
        for icon in [self.small, self.big] {
            if icon != 0 {
                // SAFETY: each nonzero handle is uniquely owned and released once.
                let _ = unsafe { DestroyIcon(HICON(icon as *mut c_void)) };
            }
        }
    }
}

fn invalid() -> Failure {
    Failure::lasting(FailureCause::Other)
}
fn validate((rgba, size): (&[u8], u32)) -> Result<(i32, usize), Failure> {
    let width = i32::try_from(size).ok().filter(|n| *n > 0).ok_or_else(invalid)?;
    let n = usize::try_from(size).map_err(|_| invalid())?;
    let bytes = n
        .checked_mul(n)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(invalid)?;
    if bytes != rgba.len() {
        return Err(invalid());
    }
    let mask = n
        .checked_add(31)
        .and_then(|n| n.checked_div(32))
        .and_then(|n| n.checked_mul(4))
        .and_then(|row| row.checked_mul(usize::try_from(size).ok()?))
        .ok_or_else(invalid)?;
    Ok((width, mask))
}
fn create(rgba: &[u8], width: i32, mask: usize) -> Result<isize, Failure> {
    let mut bgra = rgba.to_vec();
    for pixel in bgra.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let mask = vec![0; mask];
    // SAFETY: validated dimensions, complete BGRA pixels and sufficiently sized AND mask.
    unsafe { CreateIcon(None, width, width, 1, 32, mask.as_ptr(), bgra.as_ptr()) }
        .map(|icon| icon.0 as isize)
        .map_err(|error| crate::failure::from_hresult(error.code()))
}

/// Install both icons synchronously on the window's owning thread. Keep the returned pair alive
/// until another pair is installed or the window is destroyed. Drop never unsets window icons.
pub fn set(window: isize, small: (&[u8], u32), big: (&[u8], u32)) -> Result<WindowIcons, Failure> {
    let (sw, sm) = validate(small)?;
    let (bw, bm) = validate(big)?;
    let window = HWND(window as *mut c_void);
    // SAFETY: IsWindow validates the supplied handle without dereferencing it in this code.
    if !unsafe { IsWindow(Some(window)) }.as_bool() {
        return Err(invalid());
    }
    let mut icons = WindowIcons {
        small: create(small.0, sw, sm)?,
        big: 0,
    };
    icons.big = create(big.0, bw, bm)?;
    // SAFETY: caller runs on the owning thread; both newly created icons remain owned and live.
    // WM_SETICON returns the old handle (possibly foreign), not a success flag.
    unsafe {
        SendMessageW(
            window,
            WM_SETICON,
            Some(WPARAM(ICON_SMALL as usize)),
            Some(LPARAM(icons.small)),
        );
        SendMessageW(
            window,
            WM_SETICON,
            Some(WPARAM(ICON_BIG as usize)),
            Some(LPARAM(icons.big)),
        );
    }
    Ok(icons)
}
