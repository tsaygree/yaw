#![cfg(windows)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! The shared check of a Win32 status as the registry calls return it (DESIGN.md §4.5):
//! `ERROR_SUCCESS` is success, and any other status gets the label of the I/O error with that code,
//! never the HRESULT mapping. Only synthetic status values; no registry, desktop or file is touched.

use yaw_core::interfaces::{Failure, FailureCause};

#[test]
fn success_is_ok() {
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use yaw_windows::failure::check_win32;

    assert_eq!(check_win32(ERROR_SUCCESS), Ok(()));
}

#[test]
fn registry_refusals_have_their_labels() {
    use windows::Win32::Foundation::{
        ERROR_ACCESS_DENIED, ERROR_ARITHMETIC_OVERFLOW, ERROR_FILE_NOT_FOUND, ERROR_LOCK_VIOLATION,
        ERROR_NOT_READY, ERROR_PATH_NOT_FOUND, ERROR_SHARING_VIOLATION,
    };
    use yaw_windows::failure::check_win32;

    let cases = [
        (ERROR_FILE_NOT_FOUND, Failure::lasting(FailureCause::NotFound)),
        (ERROR_PATH_NOT_FOUND, Failure::lasting(FailureCause::NotFound)),
        (ERROR_ACCESS_DENIED, Failure::lasting(FailureCause::AccessDenied)),
        (ERROR_NOT_READY, Failure::short_lived(FailureCause::NotReady)),
        (
            ERROR_SHARING_VIOLATION,
            Failure::short_lived(FailureCause::NotReady),
        ),
        (ERROR_LOCK_VIOLATION, Failure::short_lived(FailureCause::NotReady)),
        // A raw registry status of 534 is arithmetic overflow, not WIC's VALUEOVERFLOW HRESULT: it takes
        // the I/O mapping, so it is short-lived Other, not lasting Unsupported.
        (
            ERROR_ARITHMETIC_OVERFLOW,
            Failure::short_lived(FailureCause::Other),
        ),
    ];
    for (status, expected) in cases {
        assert_eq!(check_win32(status), Err(expected), "Win32 status {}", status.0);
    }
}

#[test]
fn every_other_code_has_the_label_of_its_io_error() {
    use std::io::Error;

    use windows::Win32::Foundation::WIN32_ERROR;
    use yaw_windows::failure::{check_win32, from_io};

    for code in 1..=u16::MAX {
        assert_eq!(
            check_win32(WIN32_ERROR(u32::from(code))),
            Err(from_io(&Error::from_raw_os_error(i32::from(code)))),
            "Win32 status {code}"
        );
    }

    // Above the low 16 bits, so no masking to the low word can pass; 0x7fff_ffff is i32::MAX.
    let wide: [u32; 3] = [0x0001_0000, 0x0001_0005, 0x7fff_ffff];
    for code in wide {
        assert_eq!(
            check_win32(WIN32_ERROR(code)),
            Err(from_io(&Error::from_raw_os_error(i32::try_from(code).unwrap()))),
            "Win32 status {code:#x}"
        );
    }
}

#[test]
fn a_status_beyond_os_error_codes_is_short_lived_other() {
    use windows::Win32::Foundation::WIN32_ERROR;
    use yaw_windows::failure::check_win32;

    for code in [0x8000_0000_u32, u32::MAX] {
        assert_eq!(
            check_win32(WIN32_ERROR(code)),
            Err(Failure::short_lived(FailureCause::Other)),
            "Win32 status {code:#x}"
        );
    }
}
