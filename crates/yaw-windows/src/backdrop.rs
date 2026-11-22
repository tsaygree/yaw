//! Checked Mica application for the settings window (DESIGN.md §9.6).
use std::ffi::c_void;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{
    DWMSBT_AUTO, DWMSBT_MAINWINDOW, DWMWA_SYSTEMBACKDROP_TYPE, DwmExtendFrameIntoClientArea,
    DwmSetWindowAttribute,
};
use windows::Win32::UI::Controls::MARGINS;
use yaw_core::interfaces::Failure;

/// Apply the system backdrop and extend its frame through the entire client area.
/// The caller supplies the window handle and calls on its owning thread.
pub fn apply_mica(window: isize) -> Result<(), Failure> {
    let window = HWND(window as *mut c_void);
    let backdrop = DWMSBT_MAINWINDOW;
    // SAFETY: the attribute value is live and has the size expected by this DWM attribute.
    // DWM validates the caller-supplied window handle.
    unsafe {
        DwmSetWindowAttribute(
            window,
            DWMWA_SYSTEMBACKDROP_TYPE,
            (&raw const backdrop).cast(),
            size_of_val(&backdrop) as u32,
        )
    }
    .map_err(|error| crate::failure::from_hresult(error.code()))?;
    let margins = MARGINS {
        cxLeftWidth: -1,
        cxRightWidth: -1,
        cyTopHeight: -1,
        cyBottomHeight: -1,
    };
    // SAFETY: margins is a live, initialized MARGINS; DWM validates the window handle.
    if let Err(error) = unsafe { DwmExtendFrameIntoClientArea(window, &margins) } {
        let reset = DWMSBT_AUTO;
        // SAFETY: the reset value is live and has the size expected by this DWM attribute.
        // A failed reset is best-effort; preserve the original frame-extension error.
        let _ = unsafe {
            DwmSetWindowAttribute(
                window,
                DWMWA_SYSTEMBACKDROP_TYPE,
                (&raw const reset).cast(),
                size_of_val(&reset) as u32,
            )
        };
        return Err(crate::failure::from_hresult(error.code()));
    }
    Ok(())
}
