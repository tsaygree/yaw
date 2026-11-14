#![cfg(windows)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! In-memory PNG thumbnails through WIC (DESIGN.md §4.6 Picture files): the first frame, fitted
//! into a box keeping its aspect ratio and never enlarged, returned as PNG bytes without writing
//! any file. Every returned PNG is decoded again by the test's own WIC code.
//!
//! Every picture is generated in the test (see picture_check.rs for the fixture kinds).

mod common;
#[path = "common/wic.rs"]
mod wic;

use std::sync::Arc;

use common::{TempDir, snapshot};

fn lasting(cause: yaw_core::interfaces::FailureCause) -> yaw_core::interfaces::Failure {
    yaw_core::interfaces::Failure::lasting(cause)
}

#[test]
fn thumbnail_png_fits_box_preserves_color_and_never_upscales() {
    use yaw_windows::picture::thumbnail;

    let temp = TempDir::new();
    let color = [0x30, 0x80, 0xc0, 0xff];
    // (source width, height), (box width, height), expected thumbnail size.
    let cases = [
        ((400, 200), (96, 56), (96, 48)),
        ((200, 400), (96, 56), (28, 56)),
        ((4, 2), (96, 56), (4, 2)),
        ((1000, 1), (96, 56), (96, 1)),
        ((1, 1000), (56, 96), (1, 96)),
        ((3, 2), (2, 2), (2, 1)),
        ((2, 3), (2, 2), (1, 2)),
        ((4, 3), (2, 2), (2, 2)),
        ((3, 4), (2, 2), (2, 2)),
    ];
    for ((width, height), (box_width, box_height), expected) in cases {
        let source = temp.join(format!("solid-{width}x{height}.png"));
        wic::png(&source, width, height, color);
        let bytes = thumbnail(&source, box_width, box_height).unwrap();
        let decoded = wic::decode_png(&bytes);
        assert_eq!(
            (decoded.width, decoded.height),
            expected,
            "{width}x{height} into {box_width}x{box_height}"
        );
        assert!(
            decoded.is_solid(color),
            "{width}x{height}: the solid color is kept"
        );
    }
}

#[test]
fn thumbnail_selects_first_tiff_frame() {
    use windows::Win32::Graphics::Imaging::GUID_ContainerFormatTiff;
    use yaw_windows::picture::thumbnail;

    let temp = TempDir::new();
    let first = [0x00, 0x00, 0xff, 0xff];
    let second = [0x00, 0xff, 0x00, 0xff];
    let tiff = temp.join("two-frames.tif");
    wic::tiff(&tiff, &[(4, 2, first), (8, 6, second)]);
    let info = wic::inspect(&tiff);
    assert_eq!(info.container, GUID_ContainerFormatTiff);
    assert_eq!(info.frames, 2, "the fixture has two frames");

    let decoded = wic::decode_png(&thumbnail(&tiff, 16, 16).unwrap());
    assert_eq!((decoded.width, decoded.height), (4, 2), "the first frame's size");
    assert!(decoded.is_solid(first), "the first frame's color");

    let gif = temp.file("tiny.gif", &wic::GIF_1X1_RED);
    let decoded = wic::decode_png(&thumbnail(&gif, 16, 16).unwrap());
    assert_eq!((decoded.width, decoded.height), (1, 1));
    assert!(decoded.is_solid(wic::GIF_RED_BGRA));
}

#[test]
fn generated_hdr_jpeg_xr_has_an_in_memory_png_thumbnail() {
    use windows::Win32::Graphics::Imaging::GUID_WICPixelFormat128bppRGBAFloat;
    use yaw_windows::picture::thumbnail;

    let temp = TempDir::new();
    let jxr = temp.join("hdr.jxr");
    wic::jpeg_xr(&jxr, 8, 4);
    assert_eq!(
        wic::inspect(&jxr).pixel_format,
        GUID_WICPixelFormat128bppRGBAFloat
    );
    let before = snapshot(temp.path());

    let decoded = wic::decode_png(&thumbnail(&jxr, 4, 4).unwrap());
    assert_eq!((decoded.width, decoded.height), (4, 2));
    assert_eq!(decoded.bgra.len(), 4 * 2 * 4, "a decodable SDR picture");
    assert_eq!(
        snapshot(temp.path()),
        before,
        "the source is unchanged and no file was written"
    );
}

#[test]
fn webp_thumbnail_follows_independent_decoder_capability() {
    use yaw_core::interfaces::FailureCause::Unsupported;
    use yaw_windows::picture::thumbnail;

    let temp = TempDir::new();
    let webp = temp.file("tiny.webp", &wic::WEBP_1X1);

    let result = thumbnail(&webp, 16, 16);
    match wic::webp_decoder_state() {
        wic::WebpDecoder::Present => {
            let decoded = wic::decode_png(&result.unwrap());
            assert_eq!((decoded.width, decoded.height), (1, 1));
        }
        wic::WebpDecoder::Absent | wic::WebpDecoder::FailsToStart => {
            assert_eq!(
                result,
                Err(lasting(Unsupported)),
                "no bytes without a working WebP decoder"
            );
        }
    }
}

#[test]
fn unsupported_containers_svg_and_zero_boxes_are_rejected() {
    use yaw_core::interfaces::FailureCause::{NotFound, Unsupported};
    use yaw_windows::picture::thumbnail;

    let temp = TempDir::new();
    let png = temp.join("valid.png");
    wic::png(&png, 4, 4, [0x40, 0x50, 0x60, 0xff]);
    let ico = temp.file(
        "icon.ico",
        &wic::ico_wrapping(&std::fs::read(&png).unwrap(), 4, 4),
    );
    let svg = temp.file("drawing.svg", wic::SVG);
    let bad = temp.file("bad-header.jpg", wic::BAD_JPEG);

    assert_eq!(thumbnail(&ico, 16, 16), Err(lasting(Unsupported)), "ICO is Other");
    assert_eq!(thumbnail(&svg, 16, 16), Err(lasting(Unsupported)));
    for (width, height) in [(0, 1), (1, 0), (0, 0)] {
        assert_eq!(
            thumbnail(&png, width, height),
            Err(lasting(Unsupported)),
            "box {width}x{height}"
        );
    }
    assert_eq!(
        thumbnail(&temp.join("missing.png"), 16, 16),
        Err(lasting(NotFound))
    );
    assert_eq!(thumbnail(&bad, 16, 16), Err(lasting(Unsupported)));
}

#[test]
fn thumbnails_leave_source_and_directory_unchanged() {
    use yaw_core::interfaces::FailureCause::Unsupported;
    use yaw_windows::picture::thumbnail;

    let temp = TempDir::new();
    let png = temp.join("pictures").join("wide.png");
    std::fs::create_dir_all(png.parent().unwrap()).unwrap();
    wic::png(&png, 40, 20, [0x01, 0x02, 0x03, 0xff]);
    let tiff = temp.join("pictures").join("frames.tif");
    wic::tiff(
        &tiff,
        &[(6, 6, [0x09, 0x08, 0x07, 0xff]), (2, 2, [0x00, 0x00, 0x00, 0xff])],
    );
    let bad = temp.file("pictures/bad.jpg", wic::BAD_JPEG);
    let before = snapshot(temp.path());

    for (width, height) in [(10, 10), (40, 20), (96, 56)] {
        let decoded = wic::decode_png(&thumbnail(&png, width, height).unwrap());
        assert!(decoded.width <= width && decoded.height <= height);
        wic::decode_png(&thumbnail(&tiff, width, height).unwrap());
    }
    assert_eq!(thumbnail(&bad, 10, 10), Err(lasting(Unsupported)));
    assert_eq!(thumbnail(&png, 0, 10), Err(lasting(Unsupported)));

    assert_eq!(snapshot(temp.path()), before, "same files, same bytes");
}

#[test]
fn thumbnail_preserves_com_in_all_caller_apartments() {
    use yaw_core::interfaces::FailureCause::NotFound;
    use yaw_windows::picture::thumbnail;

    let temp = TempDir::new();
    let png = temp.join("picture.png");
    wic::png(&png, 8, 4, [0x11, 0x22, 0x33, 0xff]);
    let missing = temp.join("missing.png");

    wic::assert_com_kept_in_every_apartment(
        Arc::new(move || {
            let bytes = thumbnail(&png, 4, 4).unwrap();
            assert!(bytes.starts_with(&wic::PNG_SIGNATURE));
            assert!(bytes.len() > wic::PNG_SIGNATURE.len());
        }),
        Arc::new(move || assert_eq!(thumbnail(&missing, 4, 4), Err(lasting(NotFound)))),
    );
}
