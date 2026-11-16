#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! The core's part of the folder previews (DESIGN.md §4.3 Thumbnails): which themes want a preview
//! (a picture slideshow with a folder) and what identifies it, which pictures it shows (the first
//! six in the engine's play order, filtered like the engine), the `thumbnails` payload, and the PNG
//! data URL. All of it is pure: no file is read and no picture decoded.
//!
//! The thumbnails module is imported inside each test, so this file stands alone while it does not
//! exist. All data is synthetic: forward-slash placeholder paths, made-up bytes.

#[macro_use]
mod engine_support;

use std::path::PathBuf;

use engine_support::*;
use yaw_core::appearance::{Color, Fit, Theme};
use yaw_core::config::{Background, Interval, Mode, Source, TimeOfDay};
use yaw_core::contract::{Current, PictureCount, Snapshot};
use yaw_core::engine::Capabilities;
use yaw_core::interfaces::WebpDecoder;

const PREVIEW_FOLDER: &str = "C:/Synthetic/Preview";

fn synthetic(name: &str) -> PathBuf {
    PathBuf::from(format!("{PREVIEW_FOLDER}/{name}"))
}

/// A snapshot of the engine on Light's and Dark's color backgrounds.
fn base_snapshot() -> Snapshot {
    let world = World::with(&colors_config());
    let now = at("12:00");
    let engine = start!(world, now);
    engine.snapshot(&now)
}

fn background_mut(snapshot: &mut Snapshot, theme: Theme) -> &mut Background {
    match theme {
        Theme::Light => &mut snapshot.config.light.background,
        Theme::Dark => &mut snapshot.config.dark.background,
    }
}

/// `snapshot` with `theme` on `source`/`mode` and its slideshow folder set to `folder`.
fn with(snapshot: &Snapshot, theme: Theme, source: Source, mode: Mode, folder: Option<&str>) -> Snapshot {
    let mut changed = snapshot.clone();
    let background = background_mut(&mut changed, theme);
    background.source = source;
    background.mode = mode;
    background.picture_slideshow.folder = folder.map(PathBuf::from);
    changed
}

#[test]
fn wanted_tracks_only_picture_slideshow_preview_identity() {
    use yaw_core::thumbnails::{Preview, wanted};

    let base = base_snapshot();
    let light_folder = "C:/Synthetic/LightSlides";
    let dark_folder = "C:/Synthetic/DarkSlides";

    // Every source, mode and folder combination, in both themes; only a picture slideshow with a
    // folder wants a preview. The other theme is a picture slideshow, which stays wanted.
    for theme in [Theme::Light, Theme::Dark] {
        let (own, other, other_folder) = match theme {
            Theme::Light => (light_folder, Theme::Dark, dark_folder),
            Theme::Dark => (dark_folder, Theme::Light, light_folder),
        };
        let index = |theme: Theme| match theme {
            Theme::Light => 0,
            Theme::Dark => 1,
        };
        let paired = with(&base, other, Source::Picture, Mode::Slideshow, Some(other_folder));
        for source in [Source::None, Source::Picture, Source::Color] {
            for mode in [Mode::Single, Mode::Slideshow] {
                for folder in [None, Some(own)] {
                    let snapshot = with(&paired, theme, source, mode, folder);
                    let found = wanted(&snapshot);
                    let what = format!("{theme:?} {source:?} {mode:?} {folder:?}");
                    let expected = (source == Source::Picture && mode == Mode::Slideshow && folder.is_some())
                        .then(|| Preview {
                            theme,
                            folder: PathBuf::from(own),
                            include_subfolders: false,
                            capabilities: snapshot.capabilities,
                            count: None,
                        });
                    assert_eq!(found[index(theme)], expected, "{what}");
                    assert_eq!(
                        found[index(other)],
                        Some(Preview {
                            theme: other,
                            folder: PathBuf::from(other_folder),
                            include_subfolders: false,
                            capabilities: snapshot.capabilities,
                            count: None,
                        }),
                        "{what}: the other theme"
                    );
                }
            }
        }
    }

    // Light then Dark.
    let both = with(
        &with(
            &base,
            Theme::Light,
            Source::Picture,
            Mode::Slideshow,
            Some(light_folder),
        ),
        Theme::Dark,
        Source::Picture,
        Mode::Slideshow,
        Some(dark_folder),
    );
    let found = wanted(&both);
    assert_eq!(found[0].as_ref().map(|preview| preview.theme), Some(Theme::Light));
    assert_eq!(found[1].as_ref().map(|preview| preview.theme), Some(Theme::Dark));

    // What identifies a preview: the folder, subfolders, the count (None included) and the
    // capabilities.
    let reference = wanted(&both);
    let mut identity: Vec<(&str, Snapshot)> = Vec::new();
    let mut changed = both.clone();
    changed.config.light.background.picture_slideshow.folder = Some(PathBuf::from("C:/Synthetic/Elsewhere"));
    identity.push(("folder", changed));
    let mut changed = both.clone();
    changed
        .config
        .light
        .background
        .picture_slideshow
        .include_subfolders = true;
    identity.push(("subfolders", changed));
    let mut changed = both.clone();
    changed.light.pictures = Some(PictureCount { pictures: 3, hdr: 1 });
    identity.push(("a count where there was none", changed));
    let mut counted = both.clone();
    counted.light.pictures = Some(PictureCount { pictures: 3, hdr: 1 });
    let mut recounted = counted.clone();
    recounted.light.pictures = Some(PictureCount { pictures: 4, hdr: 1 });
    assert_ne!(wanted(&recounted)[0], wanted(&counted)[0], "another count");
    identity.push(("another count", recounted));
    let mut changed = both.clone();
    changed.capabilities.hdr = !changed.capabilities.hdr;
    identity.push(("HDR", changed));
    let mut changed = both.clone();
    changed.capabilities.webp = WebpDecoder::Missing;
    identity.push(("WebP", changed));
    for (what, snapshot) in &identity {
        let found = wanted(snapshot);
        assert_ne!(found[0], reference[0], "{what} changes Light's preview");
        assert_eq!(
            found[1].as_ref().map(|p| &p.folder),
            reference[1].as_ref().map(|p| &p.folder)
        );
    }
    let found = wanted(&counted);
    assert_eq!(
        found[0].as_ref().and_then(|preview| preview.count),
        Some(PictureCount { pictures: 3, hdr: 1 }),
        "the count is the theme's"
    );
    assert_eq!(found[1].as_ref().and_then(|preview| preview.count), None);
    let found = wanted(&identity[4].1);
    assert_eq!(
        found[0].as_ref().map(|preview| preview.capabilities),
        Some(identity[4].1.capabilities),
        "the capabilities are the snapshot's"
    );

    // What doesn't: the revision, the time, the current picture and how the slideshow plays.
    let mut presentation: Vec<(&str, Snapshot)> = Vec::new();
    let mut changed = both.clone();
    changed.revision = 41;
    presentation.push(("revision", changed));
    let mut changed = both.clone();
    changed.time = TimeOfDay::new(23, 59).unwrap();
    changed.status.text = "Another status.".to_string();
    presentation.push(("time and status", changed));
    let mut changed = both.clone();
    changed.light.current = Current::Picture {
        path: PathBuf::from("C:/Synthetic/LightSlides/a.jpg"),
        fit: Fit::Fill,
        fill: Color::WHITE,
    };
    presentation.push(("current picture", changed));
    let mut changed = both.clone();
    let slideshow = &mut changed.config.light.background.picture_slideshow;
    slideshow.interval_minutes = Interval::new(30).unwrap();
    slideshow.shuffle = !slideshow.shuffle;
    slideshow.fit = Fit::Tile;
    slideshow.fill = Color::rgb(0x01, 0x02, 0x03);
    changed.config.light.background.picture.path = Some(PathBuf::from("C:/Synthetic/single.jpg"));
    changed.config.light.background.color.value = C_NEW;
    presentation.push(("interval, shuffle, fit, fill and other settings", changed));
    for (what, snapshot) in &presentation {
        assert_eq!(wanted(snapshot), reference, "{what} changes no preview");
    }
}

#[test]
fn pictures_reuses_engine_filter_order_and_six_item_limit() {
    use yaw_core::slideshow;
    use yaw_core::thumbnails::{COUNT, SIZE, pictures};

    assert_eq!(COUNT, 6);
    assert_eq!(SIZE, 128);

    // Shuffled, with natural-number names, a duplicate, uppercase extensions, unsupported files,
    // a WebP and a JXR picture.
    let files: Vec<PathBuf> = [
        "p10.jpg",
        "p2.JPG",
        "notes.txt",
        "p1.png",
        "p12.tiff",
        "p3.webp",
        "p2.JPG",
        "p5.jxr",
        "p11.gif",
        "noextension",
        "p4.BMP",
        "p0.jfif",
    ]
    .iter()
    .map(|name| synthetic(name))
    .collect();
    let names = |found: Vec<PathBuf>| -> Vec<String> {
        found
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect()
    };
    let cases = [
        (
            true,
            WebpDecoder::Works,
            ["p0.jfif", "p1.png", "p2.JPG", "p3.webp", "p4.BMP", "p5.jxr"],
        ),
        (
            false,
            WebpDecoder::Works,
            ["p0.jfif", "p1.png", "p2.JPG", "p3.webp", "p4.BMP", "p10.jpg"],
        ),
        (
            true,
            WebpDecoder::Missing,
            ["p0.jfif", "p1.png", "p2.JPG", "p4.BMP", "p5.jxr", "p10.jpg"],
        ),
        (
            true,
            WebpDecoder::FailsToStart,
            ["p0.jfif", "p1.png", "p2.JPG", "p4.BMP", "p5.jxr", "p10.jpg"],
        ),
        (
            false,
            WebpDecoder::Missing,
            ["p0.jfif", "p1.png", "p2.JPG", "p4.BMP", "p10.jpg", "p11.gif"],
        ),
    ];
    for (hdr, webp, expected) in cases {
        let capabilities = Capabilities { hdr, webp };
        let found = pictures(files.clone(), capabilities);
        assert_eq!(names(found.clone()), expected, "hdr {hdr}, {webp:?}");
        // The engine's own filter and play order, cut to six.
        let mut engine = slideshow::pictures(files.clone(), hdr);
        if webp != WebpDecoder::Works {
            engine = engine.without_webp();
        }
        let engine: Vec<PathBuf> = engine.items.into_iter().take(COUNT).collect();
        assert_eq!(found, engine, "hdr {hdr}, {webp:?}: the engine's order");
    }

    // Fewer than six: all of them, in order.
    let few = vec![synthetic("b.jpg"), synthetic("a.jpg"), synthetic("c.txt")];
    assert_eq!(
        pictures(few, Capabilities::default()),
        vec![synthetic("a.jpg"), synthetic("b.jpg")]
    );
    assert_eq!(
        pictures(Vec::new(), Capabilities::default()),
        Vec::<PathBuf>::new()
    );
}

#[test]
fn payload_preserves_identity_order_hdr_and_missing_images() {
    use yaw_core::contract::{Thumbnail, Thumbnails};
    use yaw_core::thumbnails::{Preview, data_url, payload};

    let preview = Preview {
        theme: Theme::Dark,
        folder: PathBuf::from(PREVIEW_FOLDER),
        include_subfolders: true,
        capabilities: Capabilities {
            hdr: true,
            webp: WebpDecoder::Works,
        },
        count: Some(PictureCount { pictures: 2, hdr: 1 }),
    };
    // Not in play order on purpose: the payload keeps the order it is given.
    let made = vec![
        (synthetic("z.JXR"), Some(vec![1_u8, 2, 3])),
        (synthetic("a.jpg"), None),
        (synthetic("m.jxr.png"), Some(vec![0xFF_u8])),
    ];

    let found = payload(&preview, made);

    let expected = Thumbnails {
        theme: Theme::Dark,
        folder: PathBuf::from(PREVIEW_FOLDER),
        include_subfolders: true,
        pictures: vec![
            Thumbnail {
                path: synthetic("z.JXR"),
                hdr: true,
                image: Some("data:image/png;base64,AQID".to_string()),
            },
            Thumbnail {
                path: synthetic("a.jpg"),
                hdr: false,
                image: None,
            },
            Thumbnail {
                path: synthetic("m.jxr.png"),
                hdr: false,
                image: Some(data_url(&[0xFF])),
            },
        ],
    };
    assert_eq!(found, expected);

    // On the wire: camelCase, display paths, null for a missing image.
    let wire = serde_json::to_value(&found).unwrap();
    assert_eq!(
        wire,
        serde_json::json!({
            "theme": "dark",
            "folder": PREVIEW_FOLDER,
            "includeSubfolders": true,
            "pictures": [
                { "path": format!("{PREVIEW_FOLDER}/z.JXR"), "hdr": true, "image": "data:image/png;base64,AQID" },
                { "path": format!("{PREVIEW_FOLDER}/a.jpg"), "hdr": false, "image": null },
                { "path": format!("{PREVIEW_FOLDER}/m.jxr.png"), "hdr": false, "image": "data:image/png;base64,/w==" },
            ],
        })
    );

    // No pictures: the preview's identity with an empty list.
    let empty = payload(&preview, Vec::new());
    assert_eq!(
        empty,
        Thumbnails {
            theme: Theme::Dark,
            folder: PathBuf::from(PREVIEW_FOLDER),
            include_subfolders: true,
            pictures: Vec::new(),
        }
    );
    assert_eq!(
        serde_json::to_value(&empty).unwrap()["pictures"],
        serde_json::json!([])
    );
}

#[test]
fn png_data_url_uses_rfc4648_alphabet_and_padding() {
    use yaw_core::thumbnails::data_url;

    const PREFIX: &str = "data:image/png;base64,";
    // RFC 4648 §10 test vectors.
    let vectors: [(&[u8], &str); 7] = [
        (b"", ""),
        (b"f", "Zg=="),
        (b"fo", "Zm8="),
        (b"foo", "Zm9v"),
        (b"foob", "Zm9vYg=="),
        (b"fooba", "Zm9vYmE="),
        (b"foobar", "Zm9vYmFy"),
    ];
    for (bytes, encoded) in vectors {
        assert_eq!(data_url(bytes), format!("{PREFIX}{encoded}"), "{bytes:?}");
    }
    // The standard alphabet's last two characters, not the URL-safe ones.
    assert_eq!(data_url(&[0xFB, 0xEF, 0xBE]), format!("{PREFIX}++++"));
    assert_eq!(data_url(&[0xFF, 0xFF, 0xFF]), format!("{PREFIX}////"));
    assert_eq!(data_url(&[0xFB, 0xFF]), format!("{PREFIX}+/8="));
    assert_eq!(data_url(&[0x00, 0x10, 0x83]), format!("{PREFIX}ABCD"));
}
