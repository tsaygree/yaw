//! Read-only capabilities derived from the Windows build, without probing displays or codecs.
//! `RtlGetVersion` avoids the manifest-dependent answer returned by `GetVersionEx`.

use windows::Wdk::System::SystemServices::RtlGetVersion;
use windows::Win32::System::SystemInformation::OSVERSIONINFOW;
use yaw_core::engine::Capabilities;
use yaw_core::interfaces::{Failure, FailureCause};

/// Windows 11 24H2's first build supporting JPEG XR wallpaper.
const HDR_BUILD: u32 = 26_100;

/// Map a supplied Windows build to wallpaper capabilities without querying the OS.
pub fn for_build(build: u32) -> Capabilities {
    Capabilities {
        hdr: build >= HDR_BUILD,
    }
}

/// Read the real Windows build through `RtlGetVersion`, independently of the app manifest.
pub fn build() -> Result<u32, Failure> {
    let mut version = OSVERSIONINFOW {
        dwOSVersionInfoSize: u32::try_from(std::mem::size_of::<OSVERSIONINFOW>())
            .map_err(|_| Failure::short_lived(FailureCause::Other))?,
        ..Default::default()
    };
    // SAFETY: version is an initialized, valid OSVERSIONINFOW with its size set correctly.
    // Its writable storage remains live for the entire call, which only fills this structure.
    let status = unsafe { RtlGetVersion(&mut version) };
    if status.is_err() {
        return Err(Failure::short_lived(FailureCause::Other));
    }
    Ok(version.dwBuildNumber)
}

/// Read build-derived wallpaper capabilities without changing the desktop or probing codecs.
pub fn report() -> Result<Capabilities, Failure> {
    build().map(for_build)
}
