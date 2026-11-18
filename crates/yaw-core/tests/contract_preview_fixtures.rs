#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! The preview fixture of the window's browser mode (DESIGN.md §4.3): the `preview` events that
//! belong to the `normal` snapshot fixture, written to
//! `ui/src/contract/fixtures/previews/normal.json` (a subfolder, so the snapshot fixtures' globs
//! don't see it). The world is the one of contract_fixtures.rs (fixture_support); the current
//! pictures are chosen and the payload is built by the core's own functions, with a tiny valid
//! 1 x 1 PNG instead of a decoded picture. Every `cargo test` rewrites the file, so the clean-tree
//! check fails when the committed fixture is stale.
//!
//! Fixed date, UTC, forward-slash placeholder paths. The contract's preview type and the
//! thumbnails module are imported inside the test.

#[macro_use]
mod engine_support;
mod fixture_support;

use std::path::Path;

use engine_support::*;
use fixture_support::*;
use serde_json::Value;
use yaw_core::appearance::Theme;

#[test]
#[allow(clippy::disallowed_methods)]
fn write_normal_preview_fixture() {
    use yaw_core::contract::PreviewImage;
    use yaw_core::thumbnails::{current_pictures, data_url, preview_image};

    let now = at("13:45");
    let world = normal_world();
    let engine = start!(world, now);
    let snapshot = engine.snapshot(&now);
    assert_eq!(snapshot.config, normal_config(), "the normal fixture's world");

    // The same color as a.jpg in the thumbnails fixture.
    let color = [0xE8, 0x9F, 0x4C];
    let events: Vec<PreviewImage> = current_pictures(&snapshot)
        .into_iter()
        .flatten()
        .map(|current| preview_image(&current, Some(png(color))))
        .collect();

    // Exactly Light's current picture: a.jpg, the slideshow's first.
    assert_eq!(events.len(), 1, "one event: Dark shows colors");
    let light = &events[0];
    assert_eq!(light.theme, Theme::Light);
    assert_eq!(light.path, day("a.jpg"));
    assert_eq!(light.image, Some(data_url(&png(color))));

    // Write it: a pretty JSON array with one trailing LF.
    let out = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("ui")
        .join("src")
        .join("contract")
        .join("fixtures")
        .join("previews");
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
