#![cfg(windows)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Thumbnails follow the EXIF orientation as the desktop does (DESIGN.md §11 item 5): all eight
//! values, fitted on the displayed size and never enlarged; no tag, or a value outside 1..=8, keeps
//! the picture as stored. The fixture is a generated JPEG of four colored quadrants, so every turn
//! and mirror shows in its corners. The orientation tag is written into the file as bytes (an EXIF
//! APP1 segment, in both byte orders), so the test doesn't depend on WIC's metadata writer.
//!
//! Every picture is generated in the test, in a temporary folder.

mod common;
#[path = "common/wic.rs"]
mod wic;

use std::path::Path;

use common::TempDir;
use windows::Win32::Graphics::Imaging::{GUID_ContainerFormatJpeg, GUID_WICPixelFormat24bppBGR};

const WIDTH: u32 = 64;
const HEIGHT: u32 = 32;

/// The quadrants' colors (BGR): top-left red, top-right green, bottom-left blue, bottom-right white.
const RED: [u8; 3] = [0x00, 0x00, 0xFF];
const GREEN: [u8; 3] = [0x00, 0xFF, 0x00];
const BLUE: [u8; 3] = [0xFF, 0x00, 0x00];
const WHITE: [u8; 3] = [0xFF, 0xFF, 0xFF];

/// A 64 x 32 24bppBGR frame of four 32 x 16 quadrants, edges on 16-pixel boundaries.
fn quadrants() -> wic::Frame {
    let stride = WIDTH * 3;
    let mut pixels = Vec::with_capacity((stride * HEIGHT) as usize);
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let color = match (x < WIDTH / 2, y < HEIGHT / 2) {
                (true, true) => RED,
                (false, true) => GREEN,
                (true, false) => BLUE,
                (false, false) => WHITE,
            };
            pixels.extend_from_slice(&color);
        }
    }
    wic::Frame {
        width: WIDTH,
        height: HEIGHT,
        format: GUID_WICPixelFormat24bppBGR,
        stride,
        pixels,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Endian {
    Little,
    Big,
}

/// An EXIF APP1 segment whose IFD0 holds only the Orientation tag (0x0112, SHORT, count 1).
fn app1(value: u16, endian: Endian) -> Vec<u8> {
    let mut segment = vec![0xFF, 0xE1, 0x00, 0x22, b'E', b'x', b'i', b'f', 0x00, 0x00];
    let [hi, lo] = value.to_be_bytes();
    match endian {
        Endian::Little => {
            segment.extend_from_slice(&[b'I', b'I', 0x2A, 0x00, 0x08, 0x00, 0x00, 0x00]);
            segment.extend_from_slice(&[0x01, 0x00]);
            segment.extend_from_slice(&[0x12, 0x01, 0x03, 0x00, 0x01, 0x00, 0x00, 0x00, lo, hi, 0x00, 0x00]);
        }
        Endian::Big => {
            segment.extend_from_slice(&[b'M', b'M', 0x00, 0x2A, 0x00, 0x00, 0x00, 0x08]);
            segment.extend_from_slice(&[0x00, 0x01]);
            segment.extend_from_slice(&[0x01, 0x12, 0x00, 0x03, 0x00, 0x00, 0x00, 0x01, hi, lo, 0x00, 0x00]);
        }
    }
    segment.extend_from_slice(&[0x00, 0x00, 0x00, 0x00]);
    assert_eq!(segment.len(), 36, "the APP1 segment's size");
    segment
}

/// Write the quadrants as a JPEG at `path`, with an orientation tag when `tag` is given.
fn jpeg(path: &Path, tag: Option<(u16, Endian)>) {
    wic::encode(path, GUID_ContainerFormatJpeg, &[quadrants()]);
    if let Some((value, endian)) = tag {
        let mut bytes = std::fs::read(path).unwrap();
        assert!(bytes.starts_with(&[0xFF, 0xD8]), "a JPEG starts with SOI");
        let at = if bytes[2..4] == [0xFF, 0xE0] {
            4 + usize::from(u16::from_be_bytes([bytes[4], bytes[5]]))
        } else {
            2
        };
        bytes.splice(at..at, app1(value, endian));
        std::fs::write(path, &bytes).unwrap();
    }
    let info = wic::inspect(path);
    assert_eq!(
        info.container,
        GUID_ContainerFormatJpeg,
        "{}: a JPEG",
        path.display()
    );
    assert_eq!(
        (info.width, info.height),
        (WIDTH, HEIGHT),
        "{}: the stored size",
        path.display()
    );
}

/// The BGR of the pixels `inset` from each corner: top-left, top-right, bottom-left, bottom-right.
fn corners(decoded: &wic::Decoded, inset: u32) -> [[u8; 3]; 4] {
    let (w, h) = (decoded.width, decoded.height);
    let at = |x: u32, y: u32| {
        let i = ((y * w + x) * 4) as usize;
        [decoded.bgra[i], decoded.bgra[i + 1], decoded.bgra[i + 2]]
    };
    [
        at(inset, inset),
        at(w - 1 - inset, inset),
        at(inset, h - 1 - inset),
        at(w - 1 - inset, h - 1 - inset),
    ]
}

/// A corner's color as its letter (R, G, B or W); `?` when no channel set is within 40 of one.
fn letter(color: [u8; 3]) -> char {
    let near = |want: [u8; 3]| color.iter().zip(want).all(|(got, want)| got.abs_diff(want) <= 40);
    [('R', RED), ('G', GREEN), ('B', BLUE), ('W', WHITE)]
        .into_iter()
        .find(|(_, want)| near(*want))
        .map_or('?', |(name, _)| name)
}

fn letters(corners: [[u8; 3]; 4]) -> String {
    corners.into_iter().map(letter).collect()
}

/// What a value shows: its corners (TL, TR, BL, BR) and its sizes in the 128 x 128, 32 x 32,
/// 64 x 16 and 16 x 64 boxes.
struct Expected {
    corners: &'static str,
    sizes: [(u32, u32); 4],
}

const STORED: [(u32, u32); 4] = [(64, 32), (32, 16), (32, 16), (16, 8)];
const TURNED: [(u32, u32); 4] = [(32, 64), (16, 32), (8, 16), (16, 32)];
const BOXES: [(u32, u32); 4] = [(128, 128), (32, 32), (64, 16), (16, 64)];

fn expected(value: u16) -> Expected {
    let (corners, sizes) = match value {
        2 => ("GRWB", STORED),
        3 => ("WBGR", STORED),
        4 => ("BWRG", STORED),
        5 => ("RBGW", TURNED),
        6 => ("BRWG", TURNED),
        7 => ("WGBR", TURNED),
        8 => ("GWRB", TURNED),
        _ => ("RGBW", STORED),
    };
    Expected { corners, sizes }
}

/// The mismatches of `file` against `want`, each a line naming `label` and the box.
fn mismatches(file: &Path, label: &str, want: &Expected) -> Vec<String> {
    use yaw_windows::picture::thumbnail;

    let mut wrong = Vec::new();
    for (index, (box_width, box_height)) in BOXES.into_iter().enumerate() {
        let decoded = wic::decode_png(&thumbnail(file, box_width, box_height).unwrap());
        let size = (decoded.width, decoded.height);
        let want_size = want.sizes[index];
        // The corners in the boxes that keep 128 x 128 (inset 2) and 32 x 32 (inset 1).
        let inset = match index {
            0 => Some(2),
            1 => Some(1),
            _ => None,
        };
        let got_corners = inset.map(|inset| letters(corners(&decoded, inset)));
        let corners_wrong = inset.is_some() && got_corners.as_deref() != Some(want.corners);
        if size != want_size || corners_wrong {
            wrong.push(format!(
                "{label} {box_width}x{box_height}: got {}x{} {}, want {}x{} {}",
                size.0,
                size.1,
                got_corners.unwrap_or_default(),
                want_size.0,
                want_size.1,
                if inset.is_some() { want.corners } else { "" },
            ));
        }
    }
    wrong
}

#[test]
fn thumbnail_follows_every_exif_orientation() {
    let temp = TempDir::new();
    let mut cases: Vec<(u16, Endian)> = (1..=8).map(|value| (value, Endian::Little)).collect();
    cases.push((6, Endian::Big));

    let mut wrong = Vec::new();
    for (value, endian) in cases {
        let file = temp.join(format!("orientation-{value}-{endian:?}.jpg"));
        jpeg(&file, Some((value, endian)));
        let label = format!(
            "{value} {}",
            if endian == Endian::Little {
                "little-endian"
            } else {
                "big-endian"
            }
        );
        wrong.extend(mismatches(&file, &label, &expected(value)));
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn thumbnail_without_a_valid_orientation_keeps_the_stored_picture() {
    let temp = TempDir::new();
    let stored = expected(1);

    let mut wrong = Vec::new();
    let untagged = temp.join("untagged.jpg");
    jpeg(&untagged, None);
    wrong.extend(mismatches(&untagged, "none", &stored));
    for value in [0, 9] {
        let file = temp.join(format!("orientation-{value}.jpg"));
        jpeg(&file, Some((value, Endian::Little)));
        wrong.extend(mismatches(&file, &format!("{value} little-endian"), &stored));
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
