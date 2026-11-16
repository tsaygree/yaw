//! Read-only capabilities: HDR support from the Windows build, and whether WIC's WebP decoder works.
//! `RtlGetVersion` avoids the manifest-dependent answer returned by `GetVersionEx`.

use crate::{com, picture};
use windows::Wdk::System::SystemServices::RtlGetVersion;
use windows::Win32::Foundation::{
    S_OK, WINCODEC_ERR_COMPONENTINITIALIZEFAILURE, WINCODEC_ERR_COMPONENTNOTFOUND,
};
use windows::Win32::Graphics::Imaging::GUID_ContainerFormatWebp;
use windows::Win32::System::SystemInformation::OSVERSIONINFOW;
use windows::core::HRESULT;
use yaw_core::engine::Capabilities;
use yaw_core::interfaces::{Failure, FailureCause, WebpDecoder};

/// Windows 11 24H2's first build supporting JPEG XR wallpaper.
const HDR_BUILD: u32 = 26_100;

/// Map a supplied Windows build to wallpaper capabilities without querying the OS; `webp` stays at its default.
pub fn for_build(build: u32) -> Capabilities {
    Capabilities {
        hdr: build >= HDR_BUILD,
        ..Capabilities::default()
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

/// Map WIC's answer to a WebP decoder request: success is Works, WINCODEC_ERR_COMPONENTNOTFOUND is Missing,
/// WINCODEC_ERR_COMPONENTINITIALIZEFAILURE (0x88982F8B) is FailsToStart, anything else is a failure.
pub fn webp_from_hresult(code: HRESULT) -> Result<WebpDecoder, Failure> {
    if code.is_ok() {
        Ok(WebpDecoder::Works)
    } else if code == WINCODEC_ERR_COMPONENTNOTFOUND {
        Ok(WebpDecoder::Missing)
    } else if code == WINCODEC_ERR_COMPONENTINITIALIZEFAILURE {
        Ok(WebpDecoder::FailsToStart)
    } else {
        Err(crate::failure::from_hresult(code))
    }
}

/// Ask WIC for a WebP decoder: opens no file and decodes nothing.
pub fn webp_decoder() -> Result<WebpDecoder, Failure> {
    let _apartment = com::Apartment::enter()?;
    let factory = picture::factory()?;
    // SAFETY: the apartment guard outlives the factory and the decoder; the GUID reference and the
    // null vendor pointer are valid for the duration of the call.
    let result = unsafe { factory.CreateDecoder(&GUID_ContainerFormatWebp, std::ptr::null()) };
    webp_from_hresult(match result {
        Ok(_) => S_OK,
        Err(error) => error.code(),
    })
}

/// Read the build-derived capabilities and the WebP decoder state without changing the desktop or opening a
/// picture; a WebP question Windows can't answer counts as Works.
pub fn report() -> Result<Capabilities, Failure> {
    let capabilities = for_build(build()?);
    Ok(Capabilities {
        webp: webp_decoder().unwrap_or_default(),
        ..capabilities
    })
}
