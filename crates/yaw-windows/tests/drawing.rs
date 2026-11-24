#![cfg(windows)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Drawing a display's background in memory (DESIGN.md §5.3): a color fills the canvas; a picture is
//! placed by its fit (Fill, Fit, Stretch, Center, Tile) over the empty-space color, turned by its
//! EXIF orientation as the desktop turns it; JPEG XR is never drawn; a missing source is a picture
//! failure, Span and an empty canvas are output failures. The drawn files alternate per display and
//! are recognised by their folder; without a folder nothing is drawn.
//!
//! Every picture is generated in the test, in a temporary folder; the output is decoded with the
//! test's own WIC factory. The live test reads the real monitors (it changes nothing) and runs only
//! at the release gate.

mod common;
#[path = "common/wic.rs"]
mod wic;

use std::path::{Path, PathBuf};

use common::TempDir;
use windows::Win32::Graphics::Imaging::{
    GUID_ContainerFormatJpeg, GUID_ContainerFormatPng, GUID_WICPixelFormat24bppBGR,
    GUID_WICPixelFormat32bppBGRA,
};
use yaw_core::appearance::{Color, Fit};
use yaw_core::interfaces::{DrawFailure, Drawing, Drawn, Failure, FailureCause, Wallpaper};
use yaw_core::state::DisplayKey;
use yaw_windows::folder::{WindowsPictureFolder, drawn_file};
use yaw_windows::picture::draw;
use yaw_windows::wallpaper::monitor_size;

const RED: [u8; 4] = [0, 0, 255, 255];
const BLUE: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];

const RED_COLOR: Color = Color::rgb(0xFF, 0, 0);
const BLUE_COLOR: Color = Color::rgb(0, 0, 0xFF);
const GREEN_COLOR: Color = Color::rgb(0, 0xFF, 0);

fn picture(path: &Path, fit: Fit, fill: Color) -> Drawn {
    Drawn::Picture {
        path: path.to_path_buf(),
        fit,
        fill,
    }
}

fn pixel(decoded: &wic::Decoded, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * decoded.width + x) * 4) as usize;
    [
        decoded.bgra[i],
        decoded.bgra[i + 1],
        decoded.bgra[i + 2],
        decoded.bgra[i + 3],
    ]
}

/// Every channel within 2.
fn near(got: [u8; 4], want: [u8; 4]) -> bool {
    got.iter().zip(want).all(|(got, want)| got.abs_diff(want) <= 2)
}

fn drawn(drawing: &Drawn, canvas: (u32, u32)) -> wic::Decoded {
    let decoded = wic::decode_png(&draw(drawing, canvas).unwrap());
    assert_eq!((decoded.width, decoded.height), canvas, "the canvas size");
    decoded
}

#[test]
fn color_fills_the_canvas() {
    let decoded = drawn(&Drawn::Color(Color::rgb(0x12, 0x34, 0x56)), (8, 4));
    assert!(decoded.is_solid([0x56, 0x34, 0x12, 0xFF]), "{:?}", decoded.bgra);
}

#[test]
fn fill_covers_the_display() {
    let temp = TempDir::new();
    let file = temp.join("red.png");
    wic::png(&file, 4, 4, RED);
    let decoded = drawn(&picture(&file, Fit::Fill, BLUE_COLOR), (8, 4));
    for y in 0..4 {
        for x in 0..8 {
            assert!(
                near(pixel(&decoded, x, y), RED),
                "({x}, {y}): {:?}",
                pixel(&decoded, x, y)
            );
        }
    }
}

#[test]
fn fit_leaves_the_empty_space_color() {
    let temp = TempDir::new();
    let file = temp.join("red.png");
    wic::png(&file, 2, 1, RED);
    let decoded = drawn(&picture(&file, Fit::Fit, BLUE_COLOR), (4, 4));
    for x in 0..4 {
        for y in [1, 2] {
            assert!(
                near(pixel(&decoded, x, y), RED),
                "({x}, {y}): {:?}",
                pixel(&decoded, x, y)
            );
        }
        for y in [0, 3] {
            assert_eq!(pixel(&decoded, x, y), BLUE, "({x}, {y})");
        }
    }
}

#[test]
fn center_keeps_the_picture_size() {
    let temp = TempDir::new();
    let file = temp.join("green.png");
    wic::png(&file, 2, 2, GREEN);
    let decoded = drawn(&picture(&file, Fit::Center, BLUE_COLOR), (6, 4));
    for y in 0..4 {
        for x in 0..6 {
            let inside = (2..=3).contains(&x) && (1..=2).contains(&y);
            let want = if inside { GREEN } else { BLUE };
            assert_eq!(pixel(&decoded, x, y), want, "({x}, {y})");
        }
    }
}

#[test]
fn tile_repeats_from_the_top_left() {
    let temp = TempDir::new();
    let file = temp.join("tile.png");
    wic::encode(
        &file,
        GUID_ContainerFormatPng,
        &[wic::Frame {
            width: 2,
            height: 1,
            format: GUID_WICPixelFormat32bppBGRA,
            stride: 8,
            pixels: [RED, BLUE].concat(),
        }],
    );
    let decoded = drawn(&picture(&file, Fit::Tile, GREEN_COLOR), (5, 2));
    for y in 0..2 {
        for (x, want) in [RED, BLUE, RED, BLUE, RED].into_iter().enumerate() {
            let x = u32::try_from(x).unwrap();
            assert_eq!(pixel(&decoded, x, y), want, "({x}, {y})");
        }
    }
}

#[test]
fn stretch_uses_the_whole_picture() {
    let temp = TempDir::new();
    let file = temp.join("green.png");
    wic::png(&file, 1, 1, GREEN);
    let decoded = drawn(&picture(&file, Fit::Stretch, BLUE_COLOR), (3, 2));
    for y in 0..2 {
        for x in 0..3 {
            assert!(
                near(pixel(&decoded, x, y), GREEN),
                "({x}, {y}): {:?}",
                pixel(&decoded, x, y)
            );
        }
    }
}

#[test]
fn transparent_pixels_show_the_color() {
    let temp = TempDir::new();
    let file = temp.join("clear.png");
    wic::png(&file, 1, 1, [0, 0, 0, 0]);
    let decoded = drawn(&picture(&file, Fit::Center, RED_COLOR), (3, 3));
    assert!(decoded.is_solid(RED), "{:?}", decoded.bgra);
}

// ---------------------------------------------------------------------------------------------
// The orientation fixture (copied from thumbnail_orientation.rs)
// ---------------------------------------------------------------------------------------------

const WIDTH: u32 = 64;
const HEIGHT: u32 = 32;

/// The quadrants' colors (BGR): top-left red, top-right green, bottom-left blue, bottom-right white.
const Q_RED: [u8; 3] = [0x00, 0x00, 0xFF];
const Q_GREEN: [u8; 3] = [0x00, 0xFF, 0x00];
const Q_BLUE: [u8; 3] = [0xFF, 0x00, 0x00];
const Q_WHITE: [u8; 3] = [0xFF, 0xFF, 0xFF];

/// A 64 x 32 24bppBGR frame of four 32 x 16 quadrants, edges on 16-pixel boundaries.
fn quadrants() -> wic::Frame {
    let stride = WIDTH * 3;
    let mut pixels = Vec::with_capacity((stride * HEIGHT) as usize);
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let color = match (x < WIDTH / 2, y < HEIGHT / 2) {
                (true, true) => Q_RED,
                (false, true) => Q_GREEN,
                (true, false) => Q_BLUE,
                (false, false) => Q_WHITE,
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
#[allow(dead_code)]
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

/// A color's letter (R, G, B or W); `?` when no channel set is within 40 of one.
fn letter(decoded: &wic::Decoded, x: u32, y: u32) -> char {
    let [b, g, r, _] = pixel(decoded, x, y);
    let color = [b, g, r];
    let near = |want: [u8; 3]| color.iter().zip(want).all(|(got, want)| got.abs_diff(want) <= 40);
    [('R', Q_RED), ('G', Q_GREEN), ('B', Q_BLUE), ('W', Q_WHITE)]
        .into_iter()
        .find(|(_, want)| near(*want))
        .map_or('?', |(name, _)| name)
}

#[test]
fn orientation_turns_like_the_desktop() {
    let temp = TempDir::new();
    let file = temp.join("orientation-6.jpg");
    jpeg(&file, Some((6, Endian::Little)));

    let stretched = drawn(&picture(&file, Fit::Stretch, BLUE_COLOR), (32, 64));
    let corners: String = [(4, 4), (27, 4), (4, 59), (27, 59)]
        .into_iter()
        .map(|(x, y)| letter(&stretched, x, y))
        .collect();
    assert_eq!(
        corners, "BRWG",
        "Stretch: top-left, top-right, bottom-left, bottom-right"
    );

    let filled = drawn(&picture(&file, Fit::Fill, BLUE_COLOR), (32, 32));
    let corners: String = [(4, 4), (27, 4), (4, 27), (27, 27)]
        .into_iter()
        .map(|(x, y)| letter(&filled, x, y))
        .collect();
    assert_eq!(
        corners, "BRWG",
        "Fill: top-left, top-right, bottom-left, bottom-right"
    );
}

#[test]
fn jpeg_xr_is_never_drawn() {
    let temp = TempDir::new();
    let file = temp.join("bright.jxr");
    wic::jpeg_xr(&file, 4, 4);
    assert_eq!(
        draw(&picture(&file, Fit::Fill, BLUE_COLOR), (8, 4)),
        Err(DrawFailure::Picture(Failure::lasting(FailureCause::Unsupported)))
    );
}

#[test]
fn missing_source_is_a_picture_failure() {
    let temp = TempDir::new();
    let file = temp.join("gone.png");
    assert_eq!(
        draw(&picture(&file, Fit::Fill, BLUE_COLOR), (8, 4)),
        Err(DrawFailure::Picture(Failure::lasting(FailureCause::NotFound)))
    );
}

#[test]
fn span_and_empty_canvas_are_output_failures() {
    let temp = TempDir::new();
    let file = temp.join("red.png");
    wic::png(&file, 4, 4, RED);
    let unsupported = Err(DrawFailure::Output(Failure::lasting(FailureCause::Unsupported)));
    assert_eq!(draw(&picture(&file, Fit::Span, BLUE_COLOR), (8, 4)), unsupported);
    assert_eq!(draw(&Drawn::Color(RED_COLOR), (0, 4)), unsupported);
}

#[test]
fn drawn_files_alternate() {
    let temp = TempDir::new();
    let dir = temp.path();
    let key = DisplayKey("k1".into());
    let first = dir.join("k1-a.png");
    let second = dir.join("k1-b.png");
    assert_eq!(drawn_file(dir, &key, None), first);
    assert_eq!(drawn_file(dir, &key, Some(&first)), second);
    assert_eq!(drawn_file(dir, &key, Some(&second)), first);
    assert_eq!(drawn_file(dir, &key, Some(&dir.join("mine.jpg"))), first);
    assert_eq!(
        drawn_file(dir, &key, Some(&dir.join("K1-A.PNG"))),
        second,
        "compared without regard to ASCII case"
    );
}

#[test]
fn default_folder_draws_nothing() {
    let temp = TempDir::new();
    let dir = temp.path().to_path_buf();
    let key = DisplayKey("k1".into());
    let mut folder = WindowsPictureFolder::default();
    assert_eq!(
        folder.draw(&key, &Drawn::Color(RED_COLOR), None),
        Err(DrawFailure::Output(Failure::lasting(FailureCause::Unsupported)))
    );
    assert!(!folder.is_drawn(&dir.join("x-a.png")));

    let folder = WindowsPictureFolder::drawing_into(dir.clone());
    assert!(folder.is_drawn(&dir.join("x-a.png")));
    assert!(!folder.is_drawn(&dir.join("sub").join("x.png")));
    assert!(!folder.is_drawn(&temp.join("other").join("x-a.png")));
}

#[test]
#[ignore = "reads the real monitors (changes nothing); release gate"]
fn live_draw_uses_the_monitor_size() {
    use yaw_windows::wallpaper::WindowsWallpaper;

    let temp = TempDir::new();
    let mut wallpaper = WindowsWallpaper;
    let key = wallpaper
        .displays()
        .unwrap()
        .into_iter()
        .next()
        .expect("a display");
    let rendered: PathBuf = temp.join("Rendered");
    let mut folder = WindowsPictureFolder::drawing_into(rendered.clone());

    let first = folder.draw(&key, &Drawn::Color(RED_COLOR), None).unwrap();
    assert_eq!(first, rendered.join(format!("{}-a.png", key.0)));
    assert!(first.is_file(), "{}", first.display());
    let decoded = wic::decode_png(&std::fs::read(&first).unwrap());
    assert_eq!(
        Ok((decoded.width, decoded.height)),
        monitor_size(&key),
        "drawn at the monitor's size"
    );

    let second = folder.draw(&key, &Drawn::Color(RED_COLOR), Some(&first)).unwrap();
    assert_eq!(second, rendered.join(format!("{}-b.png", key.0)));

    assert_eq!(
        folder.draw(
            &DisplayKey("0000000000000000".to_owned()),
            &Drawn::Color(RED_COLOR),
            None
        ),
        Err(DrawFailure::Output(Failure::lasting(FailureCause::NotFound)))
    );
}
