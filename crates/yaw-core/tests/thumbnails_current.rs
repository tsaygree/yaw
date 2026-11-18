#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! The core's part of the current-picture preview images (DESIGN.md §4.3 Thumbnails, §9.2): which
//! themes want a preview image (a theme whose current background is a picture of a listed format,
//! single or at any slideshow position), what identifies it (theme and path only), and the
//! `preview` payload. All of it is pure: no file is read and no picture decoded.
//!
//! The new thumbnails API is imported inside each test, so this file stands alone while it does
//! not exist. All data is synthetic: forward-slash placeholder paths, made-up bytes.

#[macro_use]
mod engine_support;

use std::path::PathBuf;

use engine_support::*;
use yaw_core::appearance::{Color, Fit, Theme};
use yaw_core::config::{Interval, Mode, Source};
use yaw_core::contract::{Current, PictureCount, Snapshot};
use yaw_core::engine::Capabilities;
use yaw_core::interfaces::WebpDecoder;

/// A snapshot of the engine on Light's and Dark's color backgrounds.
fn base() -> Snapshot {
    let world = World::with(&colors_config());
    let now = at("12:00");
    let engine = start!(world, now);
    engine.snapshot(&now)
}

/// `snapshot` with `theme`'s current background replaced.
fn with_current(snapshot: &Snapshot, theme: Theme, current: Current) -> Snapshot {
    let mut changed = snapshot.clone();
    match theme {
        Theme::Light => changed.light.current = current,
        Theme::Dark => changed.dark.current = current,
    }
    changed
}

/// A current picture at `path`.
fn pic(path: &str) -> Current {
    Current::Picture {
        path: PathBuf::from(path),
        fit: Fit::Fill,
        fill: Color::BLACK,
    }
}

fn index(theme: Theme) -> usize {
    match theme {
        Theme::Light => 0,
        Theme::Dark => 1,
    }
}

fn other(theme: Theme) -> Theme {
    match theme {
        Theme::Light => Theme::Dark,
        Theme::Dark => Theme::Light,
    }
}

#[test]
fn current_pictures_follow_each_themes_current_picture() {
    use yaw_core::thumbnails::{CurrentPicture, current_pictures, wanted};

    // A real engine on a single picture: Light shows it, Dark shows a color.
    let world = World::with(&set_bg(colors_config(), Theme::Light, picture_bg(P)));
    let now = at("12:00");
    let engine = start!(world, now);
    let snapshot = engine.snapshot(&now);
    let found = current_pictures(&snapshot);
    assert_eq!(
        found[0],
        Some(CurrentPicture {
            theme: Theme::Light,
            path: PathBuf::from(P),
        }),
        "a single picture"
    );
    assert_eq!(found[1], None, "Dark shows a color");

    // Every kind of current, in both themes; the other theme shows a picture, which stays wanted.
    let other_path = "C:/Synthetic/Other/x.png";
    let sun = "C:/Synthetic/Single/sun.jpg";
    for theme in [Theme::Light, Theme::Dark] {
        let paired = with_current(&base(), other(theme), pic(other_path));
        let cases = [
            ("own", Current::Own, None),
            ("color", Current::Color { value: C_NEW }, None),
            ("nothing", Current::Nothing, None),
            (
                "picture",
                pic(sun),
                Some(CurrentPicture {
                    theme,
                    path: PathBuf::from(sun),
                }),
            ),
        ];
        for (what, current, expected) in cases {
            let found = current_pictures(&with_current(&paired, theme, current));
            assert_eq!(found[index(theme)], expected, "{theme:?} {what}");
            assert_eq!(
                found[index(other(theme))],
                Some(CurrentPicture {
                    theme: other(theme),
                    path: PathBuf::from(other_path),
                }),
                "{theme:?} {what}: the other theme"
            );
        }
    }

    // A slideshow picture past the first six: both kinds of preview are wanted.
    let slides = "C:/Synthetic/Slides";
    let eighth = "C:/Synthetic/Slides/p8.jpg";
    let mut slideshow = with_current(&base(), Theme::Light, pic(eighth));
    let background = &mut slideshow.config.light.background;
    background.source = Source::Picture;
    background.mode = Mode::Slideshow;
    background.picture_slideshow.folder = Some(PathBuf::from(slides));
    slideshow.light.pictures = Some(PictureCount { pictures: 8, hdr: 0 });
    assert_eq!(
        current_pictures(&slideshow)[0],
        Some(CurrentPicture {
            theme: Theme::Light,
            path: PathBuf::from(eighth),
        }),
        "the eighth picture of a slideshow"
    );
    assert!(wanted(&slideshow)[0].is_some(), "the folder preview too");

    // Light then Dark.
    let both = with_current(
        &with_current(&base(), Theme::Light, pic("C:/Synthetic/A/one.jpg")),
        Theme::Dark,
        pic("C:/Synthetic/B/two.png"),
    );
    let found = current_pictures(&both);
    assert_eq!(found[0].as_ref().map(|current| current.theme), Some(Theme::Light));
    assert_eq!(found[1].as_ref().map(|current| current.theme), Some(Theme::Dark));

    // Only the current counts: a Light config on Color with a current picture still wants one.
    let color_config = with_current(&base(), Theme::Light, pic(sun));
    assert_eq!(color_config.config.light.background.source, Source::Color);
    assert_eq!(
        current_pictures(&color_config)[0],
        Some(CurrentPicture {
            theme: Theme::Light,
            path: PathBuf::from(sun),
        }),
        "the config's source plays no part"
    );
}

#[test]
fn current_pictures_skip_unlisted_and_unsupported_formats() {
    use yaw_core::thumbnails::current_pictures;

    let check = |name: &str, hdr: bool, webp: WebpDecoder, wanted: bool| {
        let path = format!("C:/Synthetic/F/{name}");
        let mut snapshot = with_current(&base(), Theme::Light, pic(&path));
        snapshot.capabilities = Capabilities { hdr, webp };
        let found = current_pictures(&snapshot)[0].clone();
        let what = format!("{name} hdr {hdr} webp {webp:?}");
        if wanted {
            assert_eq!(
                found.map(|current| current.path),
                Some(PathBuf::from(&path)),
                "{what}: wanted"
            );
        } else {
            assert_eq!(found, None, "{what}: not wanted");
        }
    };

    for name in [
        "a.jpg", "b.JPG", "c.jpeg", "d.jfif", "e.png", "f.bmp", "g.gif", "h.tif", "i.tiff",
    ] {
        check(name, false, WebpDecoder::Works, true);
    }
    check("j.webp", false, WebpDecoder::Works, true);

    for name in ["drawing.svg", "notes.txt", "noextension"] {
        check(name, false, WebpDecoder::Works, false);
    }
    check("k.jxr", false, WebpDecoder::Works, false);
    for webp in [WebpDecoder::Missing, WebpDecoder::FailsToStart] {
        check("j.webp", false, webp, false);
        check("J.WEBP", false, webp, false);
    }

    check("k.jxr", true, WebpDecoder::Works, true);
    check("K.JXR", true, WebpDecoder::Works, true);
}

#[test]
fn current_picture_identity_is_theme_and_path() {
    use yaw_core::thumbnails::current_pictures;

    let one = "C:/Synthetic/A/one.jpg";
    let two = "C:/Synthetic/B/two.png";
    let reference_snapshot = with_current(
        &with_current(&base(), Theme::Light, pic(one)),
        Theme::Dark,
        pic(two),
    );
    let reference = current_pictures(&reference_snapshot);
    assert!(reference[0].is_some() && reference[1].is_some(), "both wanted");

    let mut changes: Vec<(&str, Snapshot)> = Vec::new();

    let mut revision = reference_snapshot.clone();
    revision.revision = 41;
    changes.push(("revision", revision));

    let mut time = reference_snapshot.clone();
    time.time = yaw_core::config::TimeOfDay::new(23, 59).unwrap();
    time.status.text = String::from("Another status text");
    changes.push(("time and status", time));

    changes.push((
        "fit and fill",
        with_current(
            &reference_snapshot,
            Theme::Light,
            Current::Picture {
                path: PathBuf::from(one),
                fit: Fit::Tile,
                fill: Color::rgb(1, 2, 3),
            },
        ),
    ));

    let mut slideshow = reference_snapshot.clone();
    let settings = &mut slideshow.config.light.background.picture_slideshow;
    settings.interval_minutes = Interval::new(7).unwrap();
    settings.shuffle = !settings.shuffle;
    settings.folder = Some(PathBuf::from("C:/Synthetic/Elsewhere"));
    settings.include_subfolders = !settings.include_subfolders;
    changes.push(("slideshow settings", slideshow));

    let mut single = reference_snapshot.clone();
    single.config.light.background.picture.path = Some(PathBuf::from("C:/Synthetic/Else/three.jpg"));
    changes.push(("single picture path", single));

    let mut counted = reference_snapshot.clone();
    counted.light.pictures = Some(PictureCount { pictures: 12, hdr: 0 });
    changes.push(("picture count", counted));

    let mut hdr = reference_snapshot.clone();
    hdr.capabilities.hdr = !hdr.capabilities.hdr;
    changes.push(("hdr", hdr));

    for (what, changed) in changes {
        assert_eq!(current_pictures(&changed), reference, "{what} changes nothing");
    }

    // Another path is another identity, for that theme only.
    let moved = current_pictures(&with_current(
        &reference_snapshot,
        Theme::Light,
        pic("C:/Synthetic/A/two.jpg"),
    ));
    assert_ne!(moved[0], reference[0], "another Light path");
    assert_eq!(moved[1], reference[1], "Dark unchanged");
}

#[test]
fn preview_image_carries_theme_display_path_and_png_data_url() {
    use yaw_core::contract::PreviewImage;
    use yaw_core::thumbnails::{CurrentPicture, PREVIEW_SIZE, preview_image};

    assert_eq!(PREVIEW_SIZE, 416);

    let path = "C:/Synthetic/Night/n.jpg";
    let current = CurrentPicture {
        theme: Theme::Dark,
        path: PathBuf::from(path),
    };
    let made = preview_image(&current, Some(vec![1, 2, 3]));
    assert_eq!(
        made,
        PreviewImage {
            theme: Theme::Dark,
            path: PathBuf::from(path),
            image: Some(String::from("data:image/png;base64,AQID")),
        }
    );
    let failed = preview_image(&current, None);
    assert_eq!(failed.image, None, "missing bytes give no image");

    // On the wire.
    assert_eq!(
        serde_json::to_value(&made).unwrap(),
        serde_json::json!({
            "theme": "dark",
            "path": "C:/Synthetic/Night/n.jpg",
            "image": "data:image/png;base64,AQID",
        })
    );
    assert_eq!(
        serde_json::to_value(&failed).unwrap(),
        serde_json::json!({
            "theme": "dark",
            "path": "C:/Synthetic/Night/n.jpg",
            "image": null,
        })
    );
}
