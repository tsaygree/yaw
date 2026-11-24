#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! Copy details (F11, DESIGN.md §4.5) and the displays' own settings (§6.7): every remembered
//! picture and folder of a display's own background is replaced by its placeholder, like the shared
//! ones, including inactive choices; names, keys and every other value stay, and the snapshot is
//! not changed.
//!
//! The version 2 settings and the native module are imported inside the test. All data is
//! synthetic: placeholder paths that are never touched, made-up display keys and names.

#[macro_use]
mod engine_support;

use std::path::PathBuf;

use engine_support::*;
use yaw_core::appearance::{Fit, Theme};
use yaw_core::config::{Background, Config, Interval, Mode, Source};

const SHARED_PICTURE: &str = "C:/Synthetic/SharedPictures/sun.jpg";
const SHARED_FOLDER: &str = "C:/Synthetic/SharedSlides";
const A_LIGHT_PICTURE: &str = "C:/Synthetic/DisplayALight/inactive.jpg";
const A_LIGHT_FOLDER: &str = "C:/Synthetic/DisplayALightSlides";
const B_DARK_PICTURE: &str = "C:/Synthetic/DisplayBDark/active.png";
const B_LIGHT_FOLDER: &str = "C:/Synthetic/DisplayBLightSlides";

/// A display's own background: `source`/`mode` active, with the given remembered paths.
fn own(theme: Theme, source: Source, mode: Mode, picture: Option<&str>, folder: Option<&str>) -> Background {
    let mut background = Background::defaults(theme);
    background.source = source;
    background.mode = mode;
    background.picture.path = picture.map(PathBuf::from);
    background.picture.fit = Fit::Tile;
    background.picture_slideshow.folder = folder.map(PathBuf::from);
    background.picture_slideshow.interval_minutes = Interval::new(11).unwrap();
    background.picture_slideshow.include_subfolders = true;
    background
}

/// Shared paths in Light, two displays with own themes, paths active and inactive, and nulls.
fn remembering() -> Config {
    use std::collections::BTreeMap;
    use yaw_core::config::{DisplaySettings, DisplayTheme, SlideshowSpread, Spread};

    let mut config = config();
    config.start_with_windows = false;
    config.recent_colors = vec![C_NEW];
    config.light.background.picture.path = Some(PathBuf::from(SHARED_PICTURE));
    config.light.background.picture_slideshow.folder = Some(PathBuf::from(SHARED_FOLDER));
    config.dark.spread = SlideshowSpread {
        picture_slideshow: Spread::Same,
        color_slideshow: Spread::Different,
    };
    config.displays = BTreeMap::from([
        (
            key("2a1dd6d28adb6963"),
            DisplaySettings {
                name: Some("Synthetic 27\u{2033}".to_string()),
                // A color is shown; the picture and the folder are inactive.
                light: Some(DisplayTheme {
                    background: own(
                        Theme::Light,
                        Source::Color,
                        Mode::Single,
                        Some(A_LIGHT_PICTURE),
                        Some(A_LIGHT_FOLDER),
                    ),
                }),
                dark: None,
            },
        ),
        (
            key("4836e6590b867877"),
            DisplaySettings {
                name: None,
                // Only a folder; the picture stays null.
                light: Some(DisplayTheme {
                    background: own(
                        Theme::Light,
                        Source::Picture,
                        Mode::Slideshow,
                        None,
                        Some(B_LIGHT_FOLDER),
                    ),
                }),
                // Only a picture; the folder stays null.
                dark: Some(DisplayTheme {
                    background: own(
                        Theme::Dark,
                        Source::Picture,
                        Mode::Single,
                        Some(B_DARK_PICTURE),
                        None,
                    ),
                }),
            },
        ),
    ]);
    config
}

#[test]
fn details_redacts_every_own_display_path_without_mutating_snapshot() {
    use yaw_core::native::{FOLDER_PLACEHOLDER, PICTURE_PLACEHOLDER, details};

    let config = remembering();
    let world = World::with(&Config::default());
    let now = at("12:00");
    let engine = start!(world, now);
    let mut snapshot = engine.snapshot(&now);
    snapshot.config = config.clone();
    let before = snapshot.clone();

    // Expected: an independent copy with every remembered path replaced.
    let mut redacted = config.clone();
    let picture = Some(PathBuf::from(PICTURE_PLACEHOLDER));
    let folder = Some(PathBuf::from(FOLDER_PLACEHOLDER));
    redacted.light.background.picture.path = picture.clone();
    redacted.light.background.picture_slideshow.folder = folder.clone();
    let a = redacted.displays.get_mut(&key("2a1dd6d28adb6963")).unwrap();
    let a_light = &mut a.light.as_mut().unwrap().background;
    a_light.picture.path = picture.clone();
    a_light.picture_slideshow.folder = folder.clone();
    let b = redacted.displays.get_mut(&key("4836e6590b867877")).unwrap();
    b.light.as_mut().unwrap().background.picture_slideshow.folder = folder.clone();
    b.dark.as_mut().unwrap().background.picture.path = picture.clone();
    let wanted: serde_json::Value = serde_json::from_str(&redacted.to_json().unwrap()).unwrap();

    for build in [None, Some(26300)] {
        let text = details(&snapshot, build);
        let (_, json) = text.split_once("Settings:\n").expect("a settings part");
        let parsed: serde_json::Value = serde_json::from_str(json).unwrap();
        assert_eq!(parsed, wanted, "{build:?}");
        assert_eq!(parsed["version"], serde_json::json!(2), "{build:?}");

        let displays = &parsed["displays"];
        let a = &displays["2a1dd6d28adb6963"];
        let b = &displays["4836e6590b867877"];
        assert_eq!(a["name"], serde_json::json!("Synthetic 27\u{2033}"));
        assert_eq!(
            a["light"]["background"]["picture"]["path"],
            serde_json::json!("<picture>")
        );
        assert_eq!(
            a["light"]["background"]["pictureSlideshow"]["folder"],
            serde_json::json!("<folder>")
        );
        assert_eq!(a["light"]["background"]["source"], serde_json::json!("color"));
        assert_eq!(a["dark"], serde_json::Value::Null);
        assert_eq!(b["name"], serde_json::Value::Null);
        assert_eq!(
            b["light"]["background"]["picture"]["path"],
            serde_json::Value::Null
        );
        assert_eq!(
            b["light"]["background"]["pictureSlideshow"]["folder"],
            serde_json::json!("<folder>")
        );
        assert_eq!(
            b["dark"]["background"]["picture"]["path"],
            serde_json::json!("<picture>")
        );
        assert_eq!(
            b["dark"]["background"]["pictureSlideshow"]["folder"],
            serde_json::Value::Null
        );
        assert_eq!(
            b["dark"]["background"]["pictureSlideshow"]["intervalMinutes"],
            serde_json::json!(11)
        );
        assert_eq!(
            parsed["dark"]["spread"]["pictureSlideshow"],
            serde_json::json!("same")
        );
        assert_eq!(
            parsed["dark"]["background"]["picture"]["path"],
            serde_json::Value::Null
        );

        for path in [
            SHARED_PICTURE,
            SHARED_FOLDER,
            A_LIGHT_PICTURE,
            A_LIGHT_FOLDER,
            B_DARK_PICTURE,
            B_LIGHT_FOLDER,
            "Synthetic/",
        ] {
            assert!(!text.contains(path), "{path} is not in the details");
        }
        assert!(text.ends_with("}\n") && !text.ends_with("\n\n"), "one final LF");
    }
    assert_eq!(snapshot, before, "the snapshot is unchanged");
    assert_eq!(snapshot.config, config, "its configuration keeps the paths");
}
