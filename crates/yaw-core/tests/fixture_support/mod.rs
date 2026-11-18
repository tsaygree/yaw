//! The normal browser-mode world of the fixture writers and a tiny PNG encoder; only existing APIs.

#![allow(dead_code)]

use std::path::PathBuf;

use super::engine_support::*;
use yaw_core::appearance::{Color, Theme};
use yaw_core::config::{Background, Config, Interval, Mode, Source};
use yaw_core::interfaces::PictureFormat;
use yaw_core::state::{Shown, SlideshowState, State};

/// The Dark color slideshow of DESIGN.md §7 (as in contract_fixtures.rs).
pub const DARK_COLORS: [Color; 4] = [
    Color::rgb(0x1E, 0x3A, 0x8A),
    Color::rgb(0x4C, 0x4A, 0x48),
    Color::BLACK,
    Color::rgb(0x5C, 0x40, 0x33),
];

/// The normal fixture's configuration (contract_fixtures.rs): Light a picture slideshow of Day,
/// Dark a color slideshow.
pub fn normal_config() -> Config {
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

pub fn normal_state() -> State {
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
pub fn day_files() -> Vec<PathBuf> {
    vec![day("a.jpg"), day("b.jpg"), day("c.jxr")]
}

/// The normal world: HDR supported, Day holds a.jpg, b.jpg and an HDR c.jxr.
pub fn normal_world() -> World {
    let mut world = World::seeded(&normal_config(), &normal_state(), original_desktop());
    world.hdr = true;
    world.folder.put(&path(DAY), day_files());
    world.set_check(&day("c.jxr"), Ok(PictureFormat::JpegXr));
    world
}

// ---------------------------------------------------------------------------------------------
// A tiny PNG encoder: one RGB pixel, stored (uncompressed) zlib data
// ---------------------------------------------------------------------------------------------

pub fn crc32(bytes: &[u8]) -> u32 {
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

pub fn adler32(bytes: &[u8]) -> u32 {
    let (mut a, mut b) = (1_u32, 0_u32);
    for byte in bytes {
        a = (a + u32::from(*byte)) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

pub fn chunk(png: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    png.extend_from_slice(&u32::try_from(data.len()).unwrap().to_be_bytes());
    let mut typed = kind.to_vec();
    typed.extend_from_slice(data);
    png.extend_from_slice(&typed);
    png.extend_from_slice(&crc32(&typed).to_be_bytes());
}

/// A valid 1 x 1 8-bit RGB PNG of `color`.
pub fn png(color: [u8; 3]) -> Vec<u8> {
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
