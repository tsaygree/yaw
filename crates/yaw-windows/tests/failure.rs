#![cfg(windows)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! The Windows layer's failure labels (DESIGN.md §4.5): I/O errors and HRESULTs become the core's
//! platform-neutral labels, without codes, text or paths. Nothing here touches the disk.

use std::io::{Error, ErrorKind};

use windows::core::HRESULT;

/// WINCODEC_ERR_VALUEOVERFLOW, which the windows crate does not name: HRESULT_FROM_WIN32 of
/// ERROR_ARITHMETIC_OVERFLOW (534).
const WINCODEC_ERR_VALUEOVERFLOW: HRESULT = HRESULT(0x8007_0216_u32 as i32);

/// HRESULT_FROM_WIN32 for a Windows error code.
fn from_win32(code: u16) -> HRESULT {
    HRESULT((0x8007_0000_u32 | u32::from(code)) as i32)
}

fn lasting(cause: yaw_core::interfaces::FailureCause) -> yaw_core::interfaces::Failure {
    yaw_core::interfaces::Failure::lasting(cause)
}

fn short_lived(cause: yaw_core::interfaces::FailureCause) -> yaw_core::interfaces::Failure {
    yaw_core::interfaces::Failure::short_lived(cause)
}

/// Windows error codes and their labels: file and path not found, access denied, device not
/// ready, sharing and lock violations, invalid name, not a directory, and a code with no meaning.
fn raw_cases() -> Vec<(u16, yaw_core::interfaces::Failure)> {
    use yaw_core::interfaces::FailureCause::{AccessDenied, NotFound, NotReady, Other};
    vec![
        (2, lasting(NotFound)),
        (3, lasting(NotFound)),
        (5, lasting(AccessDenied)),
        (21, short_lived(NotReady)),
        (32, short_lived(NotReady)),
        (33, short_lived(NotReady)),
        (123, lasting(NotFound)),
        (267, lasting(NotFound)),
        (0x3ffe, short_lived(Other)),
    ]
}

#[test]
fn io_kinds_and_raw_codes_have_expected_labels() {
    use yaw_core::interfaces::FailureCause::{AccessDenied, NotFound, NotReady, Other, Unsupported};
    use yaw_windows::failure::from_io;

    let kinds = [
        (ErrorKind::NotFound, lasting(NotFound)),
        (ErrorKind::NotADirectory, lasting(NotFound)),
        (ErrorKind::InvalidFilename, lasting(NotFound)),
        (ErrorKind::PermissionDenied, lasting(AccessDenied)),
        (ErrorKind::Unsupported, lasting(Unsupported)),
        (ErrorKind::TimedOut, short_lived(NotReady)),
        (ErrorKind::Interrupted, short_lived(NotReady)),
        (ErrorKind::WouldBlock, short_lived(NotReady)),
        (ErrorKind::ResourceBusy, short_lived(NotReady)),
        (ErrorKind::NetworkDown, short_lived(NotReady)),
        (ErrorKind::NetworkUnreachable, short_lived(NotReady)),
        (ErrorKind::HostUnreachable, short_lived(NotReady)),
        (ErrorKind::ConnectionReset, short_lived(NotReady)),
        (ErrorKind::ConnectionAborted, short_lived(NotReady)),
        (ErrorKind::ConnectionRefused, short_lived(NotReady)),
        (ErrorKind::InvalidInput, short_lived(Other)),
        (ErrorKind::Other, short_lived(Other)),
        (ErrorKind::AlreadyExists, short_lived(Other)),
        (ErrorKind::OutOfMemory, short_lived(Other)),
        (ErrorKind::UnexpectedEof, short_lived(Other)),
    ];
    for (kind, expected) in kinds {
        assert_eq!(from_io(&Error::from(kind)), expected, "{kind:?}");
    }

    for (code, expected) in raw_cases() {
        let error = Error::from_raw_os_error(i32::from(code));
        assert_eq!(from_io(&error), expected, "Windows error {code}");
    }
}

#[test]
fn win32_hresult_labels_delegate_to_io() {
    use windows::Win32::Foundation::{E_ACCESSDENIED, E_OUTOFMEMORY};
    use yaw_core::interfaces::FailureCause::{AccessDenied, Other, Unsupported};
    use yaw_windows::failure::{from_hresult, from_io};

    for (code, expected) in raw_cases() {
        let io = from_io(&Error::from_raw_os_error(i32::from(code)));
        assert_eq!(io, expected, "Windows error {code} through from_io");
        assert_eq!(
            from_hresult(from_win32(code)),
            expected,
            "HRESULT of Windows error {code}"
        );
    }

    assert_eq!(E_ACCESSDENIED, from_win32(5));
    assert_eq!(from_hresult(E_ACCESSDENIED), lasting(AccessDenied));
    assert_eq!(
        from_hresult(E_ACCESSDENIED),
        from_io(&Error::from_raw_os_error(5))
    );

    assert_eq!(E_OUTOFMEMORY, from_win32(14));
    assert_eq!(from_hresult(E_OUTOFMEMORY), short_lived(Other));
    assert_eq!(
        from_hresult(E_OUTOFMEMORY),
        from_io(&Error::from_raw_os_error(14))
    );

    // The one intended exception: arithmetic overflow is WIC's VALUEOVERFLOW, a picture WIC cannot
    // handle, so it is Lasting/Unsupported whatever the Win32 mapping says.
    assert_eq!(WINCODEC_ERR_VALUEOVERFLOW, from_win32(534));
    assert_eq!(from_hresult(WINCODEC_ERR_VALUEOVERFLOW), lasting(Unsupported));
}

#[test]
fn codec_content_and_format_errors_are_lasting_unsupported() {
    use windows::Win32::Foundation::{
        WINCODEC_ERR_BADHEADER, WINCODEC_ERR_BADIMAGE, WINCODEC_ERR_BADMETADATAHEADER,
        WINCODEC_ERR_BADSTREAMDATA, WINCODEC_ERR_COMPONENTNOTFOUND, WINCODEC_ERR_FRAMEMISSING,
        WINCODEC_ERR_IMAGESIZEOUTOFRANGE, WINCODEC_ERR_INVALIDJPEGSCANINDEX,
        WINCODEC_ERR_INVALIDPROGRESSIVELEVEL, WINCODEC_ERR_TOOMUCHMETADATA, WINCODEC_ERR_UNKNOWNIMAGEFORMAT,
        WINCODEC_ERR_UNSUPPORTEDOPERATION, WINCODEC_ERR_UNSUPPORTEDPIXELFORMAT,
        WINCODEC_ERR_UNSUPPORTEDVERSION,
    };
    use yaw_core::interfaces::FailureCause::Unsupported;
    use yaw_windows::failure::from_hresult;

    let codes = [
        WINCODEC_ERR_UNKNOWNIMAGEFORMAT,
        WINCODEC_ERR_UNSUPPORTEDVERSION,
        WINCODEC_ERR_COMPONENTNOTFOUND,
        WINCODEC_ERR_IMAGESIZEOUTOFRANGE,
        WINCODEC_ERR_TOOMUCHMETADATA,
        WINCODEC_ERR_BADIMAGE,
        WINCODEC_ERR_BADHEADER,
        WINCODEC_ERR_FRAMEMISSING,
        WINCODEC_ERR_BADMETADATAHEADER,
        WINCODEC_ERR_BADSTREAMDATA,
        WINCODEC_ERR_UNSUPPORTEDPIXELFORMAT,
        WINCODEC_ERR_UNSUPPORTEDOPERATION,
        WINCODEC_ERR_INVALIDPROGRESSIVELEVEL,
        WINCODEC_ERR_INVALIDJPEGSCANINDEX,
        WINCODEC_ERR_VALUEOVERFLOW,
    ];
    for code in codes {
        assert_eq!(from_hresult(code), lasting(Unsupported), "{code:?}");
    }
}

#[test]
fn codec_lock_and_stream_errors_are_short_lived_not_ready() {
    use windows::Win32::Foundation::{
        WINCODEC_ERR_ALREADYLOCKED, WINCODEC_ERR_STREAMNOTAVAILABLE, WINCODEC_ERR_STREAMREAD,
        WINCODEC_ERR_STREAMWRITE,
    };
    use yaw_core::interfaces::FailureCause::NotReady;
    use yaw_windows::failure::from_hresult;

    for code in [
        WINCODEC_ERR_ALREADYLOCKED,
        WINCODEC_ERR_STREAMWRITE,
        WINCODEC_ERR_STREAMREAD,
        WINCODEC_ERR_STREAMNOTAVAILABLE,
    ] {
        assert_eq!(from_hresult(code), short_lived(NotReady), "{code:?}");
    }
}

#[test]
fn other_hresult_errors_are_short_lived_other() {
    use windows::Win32::Foundation::{
        E_FAIL, WINCODEC_ERR_INTERNALERROR, WINCODEC_ERR_INVALIDREGISTRATION, WINCODEC_ERR_PROPERTYNOTFOUND,
        WINCODEC_ERR_WRONGSTATE,
    };
    use yaw_core::interfaces::FailureCause::Other;
    use yaw_windows::failure::from_hresult;

    let unknown_codec_error = HRESULT(0x8898_2fff_u32 as i32);
    for code in [
        WINCODEC_ERR_WRONGSTATE,
        WINCODEC_ERR_INTERNALERROR,
        WINCODEC_ERR_INVALIDREGISTRATION,
        WINCODEC_ERR_PROPERTYNOTFOUND,
        unknown_codec_error,
        E_FAIL,
    ] {
        assert_eq!(from_hresult(code), short_lived(Other), "{code:?}");
    }
}

#[test]
fn codec_that_fails_to_start_is_lasting_unsupported() {
    use windows::Win32::Foundation::WINCODEC_ERR_COMPONENTINITIALIZEFAILURE;
    use yaw_core::interfaces::FailureCause::Unsupported;
    use yaw_windows::failure::from_hresult;

    // A decoder that is registered but fails to start counts as a missing decoder.
    assert_eq!(
        from_hresult(WINCODEC_ERR_COMPONENTINITIALIZEFAILURE),
        lasting(Unsupported)
    );
}
