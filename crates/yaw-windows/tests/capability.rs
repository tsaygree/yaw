#![cfg(windows)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! The Windows capability report (DESIGN.md §4.3): its HDR part comes from the Windows build alone
//! (the WebP part: `capability_webp.rs`). HDR (`.jxr`) pictures need Windows 11 24H2, build 26100
//! or later; the build is the real one, not the answer a compatibility manifest shapes. Nothing here
//! writes anything, and no test assumes which build runs it.

use std::ffi::c_void;

use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
use windows::core::w;
use yaw_core::engine::Capabilities;

/// The build Windows records in `HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion`
/// `CurrentBuildNumber`: an oracle independent of the code under test. Only reads.
fn registry_build() -> u32 {
    let mut data = [0u16; 32];
    let capacity = u32::try_from(std::mem::size_of_val(&data)).unwrap();
    let mut size = capacity;
    // SAFETY: HKEY_LOCAL_MACHINE is a predefined handle that needs no opening or closing. The key
    // and value names are NUL-terminated UTF-16 literals from `w!`, static for the whole call.
    // `data` is a live, u16-aligned buffer of `capacity` bytes, and `size` holds that capacity on
    // the way in and the number of bytes written on the way out.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion"),
            w!("CurrentBuildNumber"),
            RRF_RT_REG_SZ,
            None,
            Some(data.as_mut_ptr().cast::<c_void>()),
            Some(&mut size),
        )
    };
    assert_eq!(
        status, ERROR_SUCCESS,
        "CurrentBuildNumber cannot be read from the registry"
    );
    assert!(
        size.is_multiple_of(2),
        "CurrentBuildNumber has an odd byte count: {size}"
    );
    assert!(size >= 2, "CurrentBuildNumber is empty: {size} bytes");
    assert!(
        size <= capacity,
        "CurrentBuildNumber does not fit the buffer: {size} bytes"
    );
    let units = usize::try_from(size / 2).unwrap();
    let written = &data[..units];
    let end = written
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or_else(|| panic!("CurrentBuildNumber has no terminating NUL: {written:?}"));
    let text = String::from_utf16(&written[..end])
        .unwrap_or_else(|error| panic!("CurrentBuildNumber is not UTF-16: {error}"));
    text.parse::<u32>()
        .unwrap_or_else(|error| panic!("CurrentBuildNumber {text:?} is not a build number: {error}"))
}

#[test]
fn hdr_needs_windows_11_24h2() {
    use yaw_windows::capability::for_build;

    let table = [
        (0, false),
        (19_045, false),
        (20_348, false),
        (22_000, false),
        (22_621, false),
        (22_631, false),
        (26_099, false),
        (26_100, true),
        (26_200, true),
        (u32::MAX, true),
    ];
    for (build, expected_hdr) in table {
        assert_eq!(
            for_build(build),
            Capabilities {
                hdr: expected_hdr,
                ..Capabilities::default()
            },
            "capabilities of Windows build {build}"
        );
    }
}

#[test]
fn build_is_the_real_windows_build() {
    use yaw_windows::capability::build;

    let oracle_build = registry_build();
    assert_eq!(
        build(),
        Ok(oracle_build),
        "the manifest-independent Windows build, as the registry records it"
    );
}

#[test]
fn report_is_derived_from_this_pc_build() {
    use yaw_windows::capability::{build, for_build, report};

    let actual_build = build().unwrap();
    assert_eq!(
        report().map(|capabilities| capabilities.hdr),
        Ok(for_build(actual_build).hdr),
        "the report of this PC's Windows build {actual_build}"
    );
}
