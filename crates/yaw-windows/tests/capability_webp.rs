#![cfg(windows)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! The WebP part of the capability report (DESIGN.md §4.3): whether WIC's WebP decoder works, is
//! missing, or is installed but fails to start. The independent oracle is the tests' own WIC probe
//! (`common/wic.rs`). The "missing" state exists on no machine here, so it is covered by the mapping
//! table of WIC answers. Nothing here opens a picture or writes anything, and no test assumes which
//! state this PC has.

mod common;
#[path = "common/wic.rs"]
mod wic;

use std::sync::Arc;

/// The state the tests' own WIC probe finds, as the core's `WebpDecoder`. A macro, so that the new
/// type is named inside each test.
macro_rules! expected {
    () => {{
        use yaw_core::interfaces::WebpDecoder;
        match wic::webp_decoder_state() {
            wic::WebpDecoder::Present => WebpDecoder::Works,
            wic::WebpDecoder::Absent => WebpDecoder::Missing,
            wic::WebpDecoder::FailsToStart => WebpDecoder::FailsToStart,
        }
    }};
}

#[test]
fn webp_states_follow_wic_answers() {
    use windows::Win32::Foundation::{
        E_ACCESSDENIED, E_FAIL, E_OUTOFMEMORY, RPC_E_CHANGED_MODE, S_FALSE, S_OK, WINCODEC_ERR_BADHEADER,
        WINCODEC_ERR_COMPONENTINITIALIZEFAILURE, WINCODEC_ERR_COMPONENTNOTFOUND,
    };
    use windows::core::HRESULT;
    use yaw_core::interfaces::WebpDecoder;
    use yaw_windows::capability::webp_from_hresult;
    use yaw_windows::failure::from_hresult;

    assert_eq!(
        WINCODEC_ERR_COMPONENTINITIALIZEFAILURE,
        HRESULT(0x8898_2F8B_u32 as i32)
    );
    let table = [
        (S_OK, WebpDecoder::Works),
        (S_FALSE, WebpDecoder::Works),
        (WINCODEC_ERR_COMPONENTNOTFOUND, WebpDecoder::Missing),
        (WINCODEC_ERR_COMPONENTINITIALIZEFAILURE, WebpDecoder::FailsToStart),
    ];
    for (code, state) in table {
        assert_eq!(webp_from_hresult(code), Ok(state), "{code:?}");
    }
    for code in [
        E_FAIL,
        E_OUTOFMEMORY,
        E_ACCESSDENIED,
        WINCODEC_ERR_BADHEADER,
        RPC_E_CHANGED_MODE,
    ] {
        assert_eq!(webp_from_hresult(code), Err(from_hresult(code)), "{code:?}");
    }
}

#[test]
fn webp_probe_matches_the_independent_probe() {
    use yaw_core::interfaces::PictureFolder;
    use yaw_windows::capability::{build, for_build, report, webp_decoder};
    use yaw_windows::folder::WindowsPictureFolder;

    let expected = expected!();
    assert_eq!(webp_decoder(), Ok(expected), "the capability probe");

    let mut adapter = common::by_default::<WindowsPictureFolder>();
    let folder: &mut dyn PictureFolder = &mut adapter;
    assert_eq!(folder.webp_decoder(), Ok(expected), "the folder adapter");

    assert_eq!(
        report().map(|capabilities| capabilities.webp),
        Ok(expected),
        "the report's WebP state"
    );
    assert_eq!(
        report().map(|capabilities| capabilities.hdr),
        build().map(|build| for_build(build).hdr),
        "the report's HDR part is unchanged"
    );
}

#[test]
fn webp_probe_keeps_the_callers_com_state() {
    use yaw_windows::capability::webp_decoder;

    let expected = expected!();
    // The probe has no failing input: both runs check that COM is left exactly as each caller
    // apartment had it.
    wic::assert_com_kept_in_every_apartment(
        Arc::new(move || assert_eq!(webp_decoder(), Ok(expected))),
        Arc::new(move || assert_eq!(webp_decoder(), Ok(expected))),
    );
}
