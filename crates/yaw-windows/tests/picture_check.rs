#![cfg(windows)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! The WIC picture check (DESIGN.md §4.1, §4.6 Picture files): the container is found from the
//! file's content, whatever its name, by reading the header and the first frame's size only.
//!
//! Every picture is generated in the test: Windows' own encoders for JPEG, PNG, BMP, TIFF and JPEG
//! XR, tiny documented byte arrays for GIF and WebP, and an ICO that wraps a generated PNG.

mod common;
#[path = "common/wic.rs"]
mod wic;

use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use common::{TempDir, snapshot};

fn lasting(cause: yaw_core::interfaces::FailureCause) -> yaw_core::interfaces::Failure {
    yaw_core::interfaces::Failure::lasting(cause)
}

fn short_lived(cause: yaw_core::interfaces::FailureCause) -> yaw_core::interfaces::Failure {
    yaw_core::interfaces::Failure::short_lived(cause)
}

/// `path` with a NUL and a suffix appended, as UTF-16.
fn with_nul(path: &Path, suffix: &str) -> PathBuf {
    let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    wide.push(0);
    wide.extend(suffix.encode_utf16());
    PathBuf::from(OsString::from_wide(&wide))
}

/// The seven containers YAW lists as pictures.
fn listed_formats() -> [yaw_core::interfaces::PictureFormat; 7] {
    use yaw_core::interfaces::PictureFormat;
    [
        PictureFormat::Jpeg,
        PictureFormat::Png,
        PictureFormat::Bmp,
        PictureFormat::Gif,
        PictureFormat::Tiff,
        PictureFormat::Webp,
        PictureFormat::JpegXr,
    ]
}

#[test]
fn detects_baseline_containers_by_content() {
    use yaw_core::interfaces::{PictureFolder, PictureFormat};
    use yaw_windows::folder::WindowsPictureFolder;
    use yaw_windows::picture::format;

    let temp = TempDir::new();
    let jpeg = temp.join("photo.jpg");
    wic::jpeg(&jpeg, 6, 4);
    let png = temp.join("picture.png");
    wic::png(&png, 3, 2, [0x10, 0x20, 0x30, 0xff]);
    let bmp = temp.join("bitmap.bmp");
    wic::bmp(&bmp, 5, 3);
    let gif = temp.file("animation.gif", &wic::GIF_1X1_RED);
    let tiff = temp.join("scan.tif");
    wic::tiff(&tiff, &[(4, 4, [0x00, 0xff, 0x00, 0xff])]);

    assert_eq!(format(&jpeg), Ok(PictureFormat::Jpeg));
    assert_eq!(format(&png), Ok(PictureFormat::Png));
    assert_eq!(format(&bmp), Ok(PictureFormat::Bmp));
    assert_eq!(format(&gif), Ok(PictureFormat::Gif));
    assert_eq!(format(&tiff), Ok(PictureFormat::Tiff));

    let png_bytes = std::fs::read(&png).unwrap();
    let png_named_jpeg = temp.file("really-png.jpg", &png_bytes);
    let png_without_suffix = temp.file("really-png", &png_bytes);
    assert_eq!(
        format(&png_named_jpeg),
        Ok(PictureFormat::Png),
        "content decides, not the name"
    );
    assert_eq!(format(&png_without_suffix), Ok(PictureFormat::Png));

    let mut windows = common::by_default::<WindowsPictureFolder>();
    let folder: &mut dyn PictureFolder = &mut windows;
    assert_eq!(folder.check(&png_named_jpeg), format(&png_named_jpeg));
    assert_eq!(folder.check(&png_named_jpeg), Ok(PictureFormat::Png));
}

#[test]
fn detects_generated_float_jpeg_xr_container() {
    use windows::Win32::Graphics::Imaging::{GUID_ContainerFormatWmp, GUID_WICPixelFormat128bppRGBAFloat};
    use yaw_core::interfaces::PictureFormat;
    use yaw_windows::picture::format;

    let temp = TempDir::new();
    let jxr = temp.join("hdr.jxr");
    wic::jpeg_xr(&jxr, 8, 4);
    let info = wic::inspect(&jxr);
    assert_eq!(info.container, GUID_ContainerFormatWmp);
    assert_eq!(
        info.pixel_format, GUID_WICPixelFormat128bppRGBAFloat,
        "a float scRGB fixture"
    );
    assert_eq!((info.width, info.height), (8, 4));

    assert_eq!(format(&jxr), Ok(PictureFormat::JpegXr));
    let renamed = temp.file("hdr-named.png", &std::fs::read(&jxr).unwrap());
    assert_eq!(
        format(&renamed),
        Ok(PictureFormat::JpegXr),
        "content decides, not the name"
    );
}

#[test]
fn webp_check_follows_independent_decoder_capability() {
    use yaw_core::interfaces::FailureCause::Unsupported;
    use yaw_core::interfaces::{PictureFolder, PictureFormat};
    use yaw_windows::folder::WindowsPictureFolder;
    use yaw_windows::picture::format;

    let temp = TempDir::new();
    let webp = temp.file("tiny.webp", &wic::WEBP_1X1);
    let mut windows = common::by_default::<WindowsPictureFolder>();

    let expected = match wic::webp_decoder_state() {
        wic::WebpDecoder::Present => Ok(PictureFormat::Webp),
        wic::WebpDecoder::Absent | wic::WebpDecoder::FailsToStart => Err(lasting(Unsupported)),
    };
    let formatted = format(&webp);
    let checked = windows.check(&webp);
    assert_eq!((formatted, checked), (expected, expected));
}

#[test]
fn other_containers_and_svg_are_not_supported_pictures() {
    use yaw_core::interfaces::FailureCause::Unsupported;
    use yaw_core::interfaces::PictureFormat;
    use yaw_windows::picture::format;

    let temp = TempDir::new();
    let png = temp.join("inner.png");
    wic::png(&png, 4, 4, [0x40, 0x50, 0x60, 0xff]);
    let ico = temp.file(
        "icon.ico",
        &wic::ico_wrapping(&std::fs::read(&png).unwrap(), 4, 4),
    );
    let svg = temp.file("drawing.svg", wic::SVG);

    assert_eq!(format(&ico), Ok(PictureFormat::Other));

    let svg_result = format(&svg);
    assert!(
        svg_result == Ok(PictureFormat::Other) || svg_result == Err(lasting(Unsupported)),
        "SVG is Other with an SVG codec, otherwise unsupported: {svg_result:?}"
    );
    for listed in listed_formats() {
        assert_ne!(svg_result, Ok(listed), "SVG is never a listed picture");
    }
}

#[test]
fn invalid_headers_missing_and_locked_files_have_expected_failures() {
    use std::os::windows::fs::OpenOptionsExt;
    use yaw_core::interfaces::FailureCause::{NotFound, NotReady, Unsupported};
    use yaw_core::interfaces::PictureFormat;
    use yaw_windows::picture::format;

    let temp = TempDir::new();
    let empty = temp.file("empty.png", b"");
    let text = temp.file("text.jpg", b"plain text, not a picture\n");
    let bad_jpeg = temp.file("bad-header.jpg", wic::BAD_JPEG);
    assert_eq!(format(&empty), Err(lasting(Unsupported)));
    assert_eq!(format(&text), Err(lasting(Unsupported)));
    assert_eq!(format(&bad_jpeg), Err(lasting(Unsupported)));
    assert_eq!(format(&temp.join("missing.png")), Err(lasting(NotFound)));
    assert_eq!(
        format(&temp.join("missing-folder").join("missing.png")),
        Err(lasting(NotFound))
    );

    let locked = temp.join("locked.png");
    wic::png(&locked, 2, 2, [0x01, 0x02, 0x03, 0xff]);
    let holder = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&locked)
        .unwrap();
    assert_eq!(
        format(&locked),
        Err(short_lived(NotReady)),
        "a file another handle holds exclusively"
    );
    drop(holder);
    assert_eq!(
        format(&locked),
        Ok(PictureFormat::Png),
        "the same file once it is released"
    );
}

#[test]
fn wic_paths_preserve_utf16_and_never_open_nul_prefix() {
    use yaw_core::interfaces::FailureCause::NotFound;
    use yaw_core::interfaces::{PictureFolder, PictureFormat};
    use yaw_windows::folder::WindowsPictureFolder;
    use yaw_windows::picture::{format, thumbnail};

    let temp = TempDir::new();
    // A non-ASCII folder, and a file name with non-ASCII letters, an astral character (a surrogate
    // pair) and a lone high surrogate.
    let folder = temp.dir("folder-\u{e9}\u{4e2d}");
    let mut name: Vec<u16> = "picture-\u{f1}-\u{1f304}-".encode_utf16().collect();
    name.push(0xd800);
    name.extend(".png".encode_utf16());
    let png = folder.join(OsString::from_wide(&name));
    assert!(png.to_str().is_none(), "the path is not valid Unicode");
    let color = [0x20, 0x40, 0x80, 0xff];
    wic::png(&png, 3, 2, color);
    let mut windows = common::by_default::<WindowsPictureFolder>();

    assert_eq!(format(&png), Ok(PictureFormat::Png));
    assert_eq!(windows.check(&png), Ok(PictureFormat::Png));
    let decoded = wic::decode_png(&thumbnail(&png, 96, 56).unwrap());
    assert_eq!((decoded.width, decoded.height), (3, 2), "never enlarged");
    assert!(decoded.is_solid(color));

    let before = snapshot(temp.path());
    let nul = with_nul(&png, ".jpg");
    assert_eq!(format(&nul), Err(lasting(NotFound)));
    assert_eq!(windows.check(&nul), Err(lasting(NotFound)));
    assert_eq!(thumbnail(&nul, 96, 56), Err(lasting(NotFound)));
    assert_eq!(snapshot(temp.path()), before, "the real prefix file is unchanged");
}

#[test]
fn format_preserves_com_in_all_caller_apartments() {
    use yaw_core::interfaces::FailureCause::NotFound;
    use yaw_core::interfaces::PictureFormat;
    use yaw_windows::picture::format;

    let temp = TempDir::new();
    let png = temp.join("picture.png");
    wic::png(&png, 2, 2, [0x11, 0x22, 0x33, 0xff]);
    let missing = temp.join("missing.png");

    wic::assert_com_kept_in_every_apartment(
        Arc::new(move || assert_eq!(format(&png), Ok(PictureFormat::Png))),
        Arc::new(move || assert_eq!(format(&missing), Err(lasting(NotFound)))),
    );
}
