//! The one supported Windows Settings destination.
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{PCWSTR, w};
use yaw_core::interfaces::{Failure, FailureCause};
/// Windows Settings' background page.
pub const BACKGROUND_SETTINGS: &str = "ms-settings:personalization-background";
/// Open Windows Settings at the background page.
pub fn open_background_settings() -> Result<(), Failure> {
    let _apartment = crate::com::Sta::enter()?;
    let target: Vec<u16> = BACKGROUND_SETTINGS.encode_utf16().chain(Some(0)).collect();
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(target.as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
    if result.0 as isize > 32 {
        Ok(())
    } else {
        Err(Failure::short_lived(FailureCause::NotReady))
    }
}
