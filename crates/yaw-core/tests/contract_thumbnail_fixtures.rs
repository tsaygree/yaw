#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! The thumbnails fixture of the window's browser mode (DESIGN.md §4.3): the `thumbnails` events
//! that belong to the `normal` snapshot fixture, written to
//! `ui/src/contract/fixtures/thumbnails/normal.json` (a subfolder, so the snapshot fixtures' globs
//! don't see it). The world is the one of contract_fixtures.rs; the pictures are chosen and the
//! payload is built by the core's own functions, with tiny valid 1 x 1 PNGs made here instead of
//! decoded pictures. Every `cargo test` rewrites the file, so the clean-tree check fails when the
//! committed fixture is stale.
//!
//! Fixed date, UTC, forward-slash placeholder paths. The contract's thumbnail types and the
//! thumbnails module are imported inside the test.

#[macro_use]
mod engine_support;

use std::path::{Path, PathBuf};

use engine_support::*;
use serde_json::Value;
use yaw_core::appearance::{Color, Theme};
use yaw_core::config::{Background, Config, Interval, Mode, Source};
use yaw_core::interfaces::PictureFormat;
use yaw_core::state::{Shown, SlideshowState, State};

/// The Dark color slideshow of DESIGN.md §7 (as in contract_fixtures.rs).
const DARK_COLORS: [Color; 4] = [
    Color::rgb(0x1E, 0x3A, 0x8A),
    Color::rgb(0x4C, 0x4A, 0x48),
    Color::BLACK,
    Color::rgb(0x5C, 0x40, 0x33),
];

/// The normal fixture's configuration (contract_fixtures.rs): Light a picture slideshow of Day,
/// Dark a color slideshow.
fn normal_config() -> Config {
    let mut light = Background::defaults(Theme::Light);
    light.source = Source::Picture;
    light.mode = Mode::Slideshow;
    light.picture_slideshow.folder = Some(path(DAY));
    light.picture_slideshow.include_subfolders = false;
    light.picture_slideshow.interval_minutes = Interval::new(1).unwrap();
    light.picture_slideshow.shuffle = false;
    let mut dark = Background::defaults(Theme::Dark);
    dark.source = Source::Color;
    dark.mode = Mode::Slideshow;
    dark.color_slideshow.colors = DARK_COLORS.to_vec();
    dark.color_slideshow.interval_minutes = Interval::new(2).unwrap();
    dark.color_slideshow.shuffle = false;
    set_bg(set_bg(config(), Theme::Light, light), Theme::Dark, dark)
}

fn normal_state() -> State {
    let mut state = State::default();
    state.slideshows.shared.dark.color = SlideshowState {
        current: Some(Shown {
            item: DARK_COLORS[0],
            at: at("13:45").timestamp(),
        }),
        bag: Vec::new(),
    };
    state
}

/// The files of Day in the normal world.
fn day_files() -> Vec<PathBuf> {
    vec![day("a.jpg"), day("b.jpg"), day("c.jxr")]
}

/// The normal world: HDR supported, Day holds a.jpg, b.jpg and an HDR c.jxr.
fn normal_world() -> World {
    let mut world = World::seeded(&normal_config(), &normal_state(), original_desktop());
    world.hdr = true;
    world.folder.put(&path(DAY), day_files());
    world.set_check(&day("c.jxr"), Ok(PictureFormat::JpegXr));
    world
}

// ---------------------------------------------------------------------------------------------
// A tiny PNG encoder: one RGB pixel, stored (uncompressed) zlib data
// ---------------------------------------------------------------------------------------------

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFF_u32;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn adler32(bytes: &[u8]) -> u32 {
    let (mut a, mut b) = (1_u32, 0_u32);
    for byte in bytes {
        a = (a + u32::from(*byte)) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

fn chunk(png: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    png.extend_from_slice(&u32::try_from(data.len()).unwrap().to_be_bytes());
    let mut typed = kind.to_vec();
    typed.extend_from_slice(data);
    png.extend_from_slice(&typed);
    png.extend_from_slice(&crc32(&typed).to_be_bytes());
}

/// A valid 1 x 1 8-bit RGB PNG of `color`.
fn png(color: [u8; 3]) -> Vec<u8> {
    let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    // Width 1, height 1, bit depth 8, color type 2 (RGB), compression, filter, interlace 0.
    chunk(&mut png, b"IHDR", &[0, 0, 0, 1, 0, 0, 0, 1, 8, 2, 0, 0, 0]);
    // One scanline: filter type 0, then the pixel.
    let raw = [0, color[0], color[1], color[2]];
    let mut zlib = vec![0x78, 0x01, 0x01, 0x04, 0x00, 0xFB, 0xFF];
    zlib.extend_from_slice(&raw);
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());
    chunk(&mut png, b"IDAT", &zlib);
    chunk(&mut png, b"IEND", &[]);
    png
}

#[test]
#[allow(clippy::disallowed_methods)]
fn write_normal_thumbnail_fixture() {
    use yaw_core::contract::Thumbnails;
    use yaw_core::thumbnails::{data_url, payload, pictures, wanted};

    // The encoder against a published 1 x 1 PNG's checksums: CRC-32 of "IEND" and Adler-32 of
    // "Wikipedia".
    assert_eq!(crc32(b"IEND"), 0xAE42_6082);
    assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);

    let now = at("13:45");
    let world = normal_world();
    let engine = start!(world, now);
    let snapshot = engine.snapshot(&now);
    assert_eq!(snapshot.config, normal_config(), "the normal fixture's world");

    let colors = [[0xE8, 0x9F, 0x4C], [0x4C, 0x8F, 0xE8], [0x7A, 0x5C, 0xC8]];
    let mut events: Vec<Thumbnails> = Vec::new();
    for preview in wanted(&snapshot).into_iter().flatten() {
        let chosen = pictures(day_files(), preview.capabilities);
        let made = chosen
            .into_iter()
            .zip(colors)
            .map(|(picture, color)| (picture, Some(png(color))))
            .collect();
        events.push(payload(&preview, made));
    }

    // Exactly Light's preview: Day's three pictures in play order, c.jxr marked HDR.
    assert_eq!(events.len(), 1, "one event: Dark shows colors");
    let light = &events[0];
    assert_eq!(light.theme, Theme::Light);
    assert_eq!(light.folder, path(DAY));
    assert!(!light.include_subfolders);
    let entries: Vec<(PathBuf, bool)> = light
        .pictures
        .iter()
        .map(|thumbnail| (thumbnail.path.clone(), thumbnail.hdr))
        .collect();
    assert_eq!(
        entries,
        vec![(day("a.jpg"), false), (day("b.jpg"), false), (day("c.jxr"), true)]
    );
    for (thumbnail, color) in light.pictures.iter().zip(colors) {
        assert_eq!(thumbnail.image, Some(data_url(&png(color))));
    }

    // Write it: a pretty JSON array with one trailing LF.
    let out = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("ui")
        .join("src")
        .join("contract")
        .join("fixtures")
        .join("thumbnails");
    std::fs::create_dir_all(&out).unwrap();
    let file = out.join("normal.json");
    let mut text = serde_json::to_string_pretty(&events).unwrap();
    text.push('\n');
    std::fs::write(&file, &text).unwrap();

    // Read it back: LF only, exactly one final line break, forward-slash paths, the same events.
    let read = std::fs::read_to_string(&file).unwrap();
    assert!(read.ends_with("]\n") && !read.ends_with("\n\n"), "one final LF");
    assert!(!read.contains('\r'), "LF line endings only");
    assert!(!read.contains('\\'), "forward-slash paths");
    let value: Value = serde_json::from_str(&read).unwrap();
    assert_eq!(value, serde_json::to_value(&events).unwrap());
    assert!(value.is_array(), "an array of events");
}
