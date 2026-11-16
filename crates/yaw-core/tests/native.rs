#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! The core's part of the native requests (DESIGN.md §4.3, §4.5): what a picture or folder dialog
//! shows (title, file filter, start folder), and the Copy details text (version, Windows build,
//! problems, settings with every remembered path replaced by a placeholder). Both are pure: they
//! read the configuration or a snapshot and change nothing.
//!
//! The native module is imported inside each test, so this file stands alone while it does not
//! exist. All data is synthetic: forward-slash placeholder paths that are never touched.

#[macro_use]
mod engine_support;

use std::path::PathBuf;

use engine_support::*;
use yaw_core::appearance::{Color, Fit, Theme};
use yaw_core::config::{Config, Interval, Mode, Source};
use yaw_core::slideshow::{HDR_EXTENSION, PICTURE_EXTENSIONS};

const LIGHT_PICTURE: &str = "C:/Synthetic/LightPictures/sun.jpg";
const LIGHT_FOLDER: &str = "C:/Synthetic/LightSlides";
const DARK_PICTURE: &str = "C:/Synthetic/DarkPictures/moon.png";
const DARK_FOLDER: &str = "C:/Synthetic/DarkSlides";

const PATTERNS: &str = "*.jpg;*.jpeg;*.jfif;*.png;*.bmp;*.gif;*.tif;*.tiff;*.webp;*.jxr";

/// Every remembered path set in both themes, including inactive ones: Light shows a color (its
/// picture and folder are inactive), Dark a picture slideshow (its single picture is inactive).
/// Other fields are not the defaults.
fn remembering() -> Config {
    let mut config = config();
    config.start_with_windows = false;
    config.recent_colors = vec![C_NEW, C_OTHER];
    let light = &mut config.light.background;
    light.source = Source::Color;
    light.mode = Mode::Single;
    light.color.value = C_LIGHT;
    light.picture.path = Some(PathBuf::from(LIGHT_PICTURE));
    light.picture.fit = Fit::Tile;
    light.picture_slideshow.folder = Some(PathBuf::from(LIGHT_FOLDER));
    light.picture_slideshow.include_subfolders = true;
    let dark = &mut config.dark.background;
    dark.source = Source::Picture;
    dark.mode = Mode::Slideshow;
    dark.picture.path = Some(PathBuf::from(DARK_PICTURE));
    dark.picture_slideshow.folder = Some(PathBuf::from(DARK_FOLDER));
    dark.picture_slideshow.interval_minutes = Interval::new(7).unwrap();
    dark.picture_slideshow.shuffle = true;
    dark.picture_slideshow.fill = Color::rgb(0x01, 0x02, 0x03);
    config
}

#[test]
fn dialog_titles_filters_and_start_folders() {
    use yaw_core::native::{Dialog, DialogSpec, dialog};

    let filter = || Some(("Pictures".to_string(), PATTERNS.to_string()));
    // The pattern list is the slideshow's: every picture extension, then HDR.
    let assembled: Vec<String> = PICTURE_EXTENSIONS
        .iter()
        .chain([HDR_EXTENSION].iter())
        .map(|extension| format!("*.{extension}"))
        .collect();
    assert_eq!(assembled.join(";"), PATTERNS);

    let config = remembering();
    let before = config.clone();
    let cases = [
        (
            Theme::Light,
            Dialog::Picture,
            "Choose a picture for Light",
            filter(),
            Some(PathBuf::from("C:/Synthetic/LightPictures")),
        ),
        (
            Theme::Dark,
            Dialog::Picture,
            "Choose a picture for Dark",
            filter(),
            Some(PathBuf::from("C:/Synthetic/DarkPictures")),
        ),
        (
            Theme::Light,
            Dialog::Folder,
            "Choose a folder for the Light slideshow",
            None,
            Some(PathBuf::from(LIGHT_FOLDER)),
        ),
        (
            Theme::Dark,
            Dialog::Folder,
            "Choose a folder for the Dark slideshow",
            None,
            Some(PathBuf::from(DARK_FOLDER)),
        ),
    ];
    for (theme, kind, title, filter, start) in cases.clone() {
        assert_eq!(
            dialog(&config, theme, kind),
            DialogSpec {
                title: title.to_string(),
                filter,
                start,
            },
            "{title}"
        );
    }
    assert_eq!(config, before, "the configuration is unchanged");

    // Nothing remembered: Windows chooses the start folder.
    let unset = Config::default();
    for (theme, kind, title, filter, _) in cases.clone() {
        assert_eq!(
            dialog(&unset, theme, kind),
            DialogSpec {
                title: title.to_string(),
                filter,
                start: None,
            },
            "unset: {title}"
        );
    }

    // A remembered picture without a parent folder has no start folder either.
    let mut rootless = Config::default();
    rootless.light.background.picture.path = Some(PathBuf::from("/"));
    rootless.dark.background.picture.path = Some(PathBuf::from("/"));
    for theme in [Theme::Light, Theme::Dark] {
        assert_eq!(dialog(&rootless, theme, Dialog::Picture).start, None, "{theme:?}");
    }
}

#[test]
fn details_redacts_all_remembered_paths_and_preserves_snapshot() {
    use yaw_core::contract::{ProblemKind, ProblemPlace, ProblemView};
    use yaw_core::native::{FOLDER_PLACEHOLDER, PICTURE_PLACEHOLDER, details};

    assert_eq!(PICTURE_PLACEHOLDER, "<picture>");
    assert_eq!(FOLDER_PLACEHOLDER, "<folder>");

    let config = remembering();
    let world = World::with(&config);
    let now = at("12:00");
    let engine = start!(world, now);
    let mut snapshot = engine.snapshot(&now);
    assert_eq!(snapshot.config, config);
    snapshot.version = "0.1.0".to_string();
    let problem = |kind, text: &str, at| ProblemView {
        kind,
        text: text.to_string(),
        at,
        action: None,
    };
    snapshot.problems = vec![
        problem(
            ProblemKind::SameStartTimes,
            "Schedule text.",
            ProblemPlace::Schedule,
        ),
        problem(
            ProblemKind::FolderMissing,
            "Light text.",
            ProblemPlace::Background {
                theme: Theme::Light,
                display: None,
            },
        ),
        problem(
            ProblemKind::WallpaperNotApplied,
            "Light display text.",
            ProblemPlace::Background {
                theme: Theme::Light,
                display: Some("DISPLAY-A".to_string()),
            },
        ),
        problem(
            ProblemKind::PictureMissing,
            "Dark display text.",
            ProblemPlace::Background {
                theme: Theme::Dark,
                display: Some("DISPLAY-B".to_string()),
            },
        ),
        problem(
            ProblemKind::FolderEmpty,
            "Dark text.",
            ProblemPlace::Background {
                theme: Theme::Dark,
                display: None,
            },
        ),
        problem(
            ProblemKind::StartWithWindowsFailed,
            "Start text.",
            ProblemPlace::StartWithWindows,
        ),
        problem(
            ProblemKind::InternalErrorRecovered,
            "Notice text.",
            ProblemPlace::Window,
        ),
    ];
    let before = snapshot.clone();

    let text = details(&snapshot, Some(26300));

    let mut redacted = config.clone();
    for background in [&mut redacted.light.background, &mut redacted.dark.background] {
        background.picture.path = Some(PathBuf::from("<picture>"));
        background.picture_slideshow.folder = Some(PathBuf::from("<folder>"));
    }
    let settings = redacted.to_json().unwrap();
    let expected = format!(
        "YAW 0.1.0\n\
         Windows build 26300\n\
         \n\
         Problems:\n\
         - Schedule: Schedule text.\n\
         - Light background: Light text.\n\
         - Light background, display DISPLAY-A: Light display text.\n\
         - Dark background, display DISPLAY-B: Dark display text.\n\
         - Dark background: Dark text.\n\
         - Start with Windows: Start text.\n\
         - Notice: Notice text.\n\
         \n\
         Settings:\n\
         {settings}"
    );
    assert_eq!(text, expected);

    // The settings part is the redacted configuration file, with its version.
    let (_, json) = text.split_once("Settings:\n").expect("a settings part");
    let parsed: serde_json::Value = serde_json::from_str(json).unwrap();
    let wanted: serde_json::Value = serde_json::from_str(&settings).unwrap();
    assert_eq!(parsed, wanted);
    assert_eq!(parsed["version"], serde_json::json!(1));
    assert_eq!(
        parsed["light"]["background"]["picture"]["path"],
        serde_json::json!("<picture>")
    );
    assert_eq!(
        parsed["dark"]["background"]["pictureSlideshow"]["folder"],
        serde_json::json!("<folder>")
    );
    for path in [
        LIGHT_PICTURE,
        LIGHT_FOLDER,
        DARK_PICTURE,
        DARK_FOLDER,
        "Synthetic",
    ] {
        assert!(!text.contains(path), "{path} is not in the details");
    }
    assert!(!text.contains('\r'), "LF line ends");
    assert!(text.ends_with("}\n") && !text.ends_with("\n\n"), "one final LF");
    assert_eq!(snapshot, before, "the snapshot is unchanged");
    assert_eq!(snapshot.config, config, "its configuration keeps the paths");
}

#[test]
fn details_without_problems_preserves_unset_paths() {
    use yaw_core::native::details;

    let config = Config::default();
    let world = World::with(&config);
    let now = at("12:00");
    let engine = start!(world, now);
    let mut snapshot = engine.snapshot(&now);
    snapshot.problems.clear();
    let before = snapshot.clone();

    let text = details(&snapshot, None);

    let expected = format!(
        "YAW {}\nWindows build unknown\n\nProblems: none\n\nSettings:\n{}",
        snapshot.version,
        config.to_json().unwrap()
    );
    assert_eq!(text, expected);
    let (_, json) = text.split_once("Settings:\n").expect("a settings part");
    let parsed: serde_json::Value = serde_json::from_str(json).unwrap();
    for theme in ["light", "dark"] {
        let background = &parsed[theme]["background"];
        assert_eq!(background["picture"]["path"], serde_json::Value::Null, "{theme}");
        assert_eq!(
            background["pictureSlideshow"]["folder"],
            serde_json::Value::Null,
            "{theme}"
        );
    }
    assert!(text.ends_with("}\n") && !text.ends_with("\n\n"), "one final LF");
    assert_eq!(snapshot, before, "the snapshot is unchanged");
}
