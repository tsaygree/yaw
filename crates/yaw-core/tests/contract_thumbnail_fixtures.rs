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
mod fixture_support;

use std::path::{Path, PathBuf};

use engine_support::*;
use fixture_support::*;
use serde_json::Value;
use yaw_core::appearance::Theme;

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
