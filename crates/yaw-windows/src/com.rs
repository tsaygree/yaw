//! Per-call COM lifetime, compatible with an existing caller apartment.
use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use yaw_core::interfaces::{Failure, FailureCause};

pub(crate) struct Apartment(bool);
impl Apartment {
    pub(crate) fn enter() -> Result<Self, Failure> {
        // No interfaces exist yet. Successful calls each own one matching uninitialization.
        let result = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if result.is_ok() {
            Ok(Self(true))
        } else if result == RPC_E_CHANGED_MODE {
            Ok(Self(false))
        } else {
            Err(Failure::short_lived(FailureCause::NotReady))
        }
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            // All interfaces created after this guard have already been dropped.
            unsafe { CoUninitialize() };
        }
    }
}
