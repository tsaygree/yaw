//! Translate OS failures into platform-neutral labels without diagnostic data.
use std::io::{Error, ErrorKind};
use windows::Win32::Foundation::*;
use windows::core::HRESULT;
use yaw_core::interfaces::{Failure, FailureCause};

// HRESULT_FROM_WIN32(ERROR_ARITHMETIC_OVERFLOW), absent from these bindings.
const WINCODEC_ERR_VALUEOVERFLOW: HRESULT = HRESULT(0x80070216_u32 as i32);

/// Map an IO error, preserving retryable device and sharing failures.
pub fn from_io(error: &Error) -> Failure {
    use ErrorKind::*;
    if matches!(error.raw_os_error(), Some(21 | 32 | 33)) {
        return Failure::short_lived(FailureCause::NotReady);
    }
    match error.kind() {
        NotFound | NotADirectory | InvalidFilename => Failure::lasting(FailureCause::NotFound),
        PermissionDenied => Failure::lasting(FailureCause::AccessDenied),
        Unsupported => Failure::lasting(FailureCause::Unsupported),
        TimedOut | Interrupted | WouldBlock | ResourceBusy | NetworkDown | NetworkUnreachable
        | HostUnreachable | ConnectionReset | ConnectionAborted | ConnectionRefused => {
            Failure::short_lived(FailureCause::NotReady)
        }
        _ => Failure::short_lived(FailureCause::Other),
    }
}

/// Map WIC and Win32 HRESULTs, without exposing native codes to the core.
pub fn from_hresult(code: HRESULT) -> Failure {
    if matches!(
        code,
        WINCODEC_ERR_UNKNOWNIMAGEFORMAT
            | WINCODEC_ERR_UNSUPPORTEDVERSION
            | WINCODEC_ERR_COMPONENTNOTFOUND
            | WINCODEC_ERR_COMPONENTINITIALIZEFAILURE
            | WINCODEC_ERR_IMAGESIZEOUTOFRANGE
            | WINCODEC_ERR_TOOMUCHMETADATA
            | WINCODEC_ERR_BADIMAGE
            | WINCODEC_ERR_BADHEADER
            | WINCODEC_ERR_FRAMEMISSING
            | WINCODEC_ERR_BADMETADATAHEADER
            | WINCODEC_ERR_BADSTREAMDATA
            | WINCODEC_ERR_UNSUPPORTEDPIXELFORMAT
            | WINCODEC_ERR_UNSUPPORTEDOPERATION
            | WINCODEC_ERR_INVALIDPROGRESSIVELEVEL
            | WINCODEC_ERR_INVALIDJPEGSCANINDEX
            | WINCODEC_ERR_VALUEOVERFLOW
    ) {
        return Failure::lasting(FailureCause::Unsupported);
    }
    if matches!(
        code,
        WINCODEC_ERR_ALREADYLOCKED
            | WINCODEC_ERR_STREAMWRITE
            | WINCODEC_ERR_STREAMREAD
            | WINCODEC_ERR_STREAMNOTAVAILABLE
    ) {
        return Failure::short_lived(FailureCause::NotReady);
    }
    let bits = code.0 as u32;
    if bits & 0xffffff00 == 0x88982f00 {
        return Failure::short_lived(FailureCause::Other);
    }
    if bits & 0xffff0000 == 0x80070000
        && let Ok(raw) = i32::try_from(bits & 0xffff)
    {
        return from_io(&Error::from_raw_os_error(raw));
    }
    Failure::short_lived(FailureCause::Other)
}

/// Map a Win32 status as the registry calls return it: `ERROR_SUCCESS` is `Ok`, any other code gets
/// the label of the I/O error with that code (never the HRESULT mapping above).
pub fn check_win32(status: WIN32_ERROR) -> Result<(), Failure> {
    if status == ERROR_SUCCESS {
        return Ok(());
    }
    Err(match i32::try_from(status.0) {
        Ok(raw) => from_io(&Error::from_raw_os_error(raw)),
        Err(_) => Failure::short_lived(FailureCause::Other),
    })
}
