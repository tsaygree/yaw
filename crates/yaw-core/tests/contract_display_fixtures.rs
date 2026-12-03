#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! The Displays list fixtures of the window's browser mode (DESIGN.md §4.3, §9.5): snapshots of real
//! engines on the normal world with two or three displays, written to
//! `ui/src/contract/fixtures/<name>.json`, with their `thumbnails` and `preview` events in the
//! `thumbnails/` and `previews/` subfolders. The previews are built by the core's own functions with
//! tiny valid 1 x 1 PNGs. Every `cargo test` rewrites the files, so the clean-tree check fails when a
//! committed fixture is stale.
//!
//! Fixed date, UTC, forward-slash placeholder paths, synthetic display names. The engine and the
//! thumbnails module are imported inside the test.

#[macro_use]
mod engine_support;
#[macro_use]
mod display_support;
mod fixture_support;

use std::path::{Path, PathBuf};

use display_support::*;
use engine_support::*;
use fixture_support::*;
use serde_json::Value;
use yaw_core::appearance::{Color, Fit, Theme};
use yaw_core::config::{Background, Config, Mode, Source, Spread};
use yaw_core::contract::{Current, PictureCount, Snapshot};
use yaw_core::interfaces::StoreFile;
use yaw_core::state::{OwnBackground, State};

/// Every string under `value`.
fn strings(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::Object(object) => object.values().for_each(|inner| strings(inner, out)),
        Value::Array(items) => items.iter().for_each(|inner| strings(inner, out)),
        Value::String(text) => out.push(text.clone()),
        _ => {}
    }
}

fn light_picture(picture: PathBuf) -> Current {
    Current::Picture {
        path: picture,
        fit: Fit::Fill,
        fill: Color::WHITE,
    }
}

fn hdr_files() -> Vec<PathBuf> {
    vec![hdr("aurora.jxr"), hdr("bloom.jxr"), hdr("city.jpg")]
}

/// The normal Light background on HDR: B's own Light.
fn own_hdr() -> Background {
    let mut background = normal_config().light.background;
    background.picture_slideshow.folder = Some(path(HDR));
    background
}

/// The normal world with `config`, `state` and `desktop`, both extra folders, the three displays'
/// places and names.
fn fixture_world(config: &Config, state: &State, desktop: OwnBackground) -> World {
    let world = normal_world();
    world.put_config(config);
    world
        .store
        .fake
        .put(StoreFile::State, &state_bytes(state))
        .unwrap();
    world.set_desktop(desktop);
    add_folders(&world);
    place(&world, &a(), 0, 0, 2560, 1440);
    place(&world, &b(), 2560, 0, 2560, 1440);
    place(&world, &c(), 5120, 0, 1080, 1920);
    names(&world, &[(a(), IPS), (b(), OLED), (c(), PORTRAIT)]);
    world
}

/// B named OLED with its own Light on HDR.
fn b_own() -> Config {
    set_name(
        set_own(normal_config(), &b(), Theme::Light, Some(own_hdr())),
        &b(),
        OLED,
    )
}

fn row(number: u32, name: &str, label: &str) -> (u32, String, Option<String>, bool, Option<(u32, u32)>) {
    (
        number,
        name.to_string(),
        Some(label.to_string()),
        true,
        Some((2560, 1440)),
    )
}

fn assert_b_own(snapshot: &Snapshot) {
    use yaw_core::contract::DisplayThemeView;

    assert_eq!(
        view(snapshot, &b()).light,
        DisplayThemeView {
            current: light_picture(hdr("aurora.jxr")),
            pictures: Some(PictureCount { pictures: 3, hdr: 2 }),
        }
    );
}

#[test]
#[allow(clippy::disallowed_methods)]
fn write_display_fixtures_from_real_engines() {
    use yaw_core::contract::{PreviewImage, Thumbnails};
    use yaw_core::engine::Message;
    use yaw_core::thumbnails::{current_picture_lists, payload, pictures, preview_image, wanted_lists};

    let now = at("13:45");
    let mut fixtures: Vec<(&str, Snapshot, Vec<PathBuf>, Vec<PathBuf>)> = Vec::new();

    // displays-two: A follows, B has its own Light.
    let world = fixture_world(&b_own(), &normal_state(), two_displays());
    let mut engine = start_raw!(world, now);
    let snapshot = engine.snapshot(&now);
    assert_eq!(listed(&snapshot), vec![row(1, "A", IPS), row(2, "B", OLED)]);
    assert_eq!(view(&snapshot, &a()).light.current, light_picture(day("a.jpg")));
    assert_eq!(snapshot.light.current, light_picture(day("a.jpg")));
    assert_b_own(&snapshot);
    assert_eq!(view(&snapshot, &a()).dark.current, snapshot.dark.current);
    assert_eq!(view(&snapshot, &b()).dark.current, snapshot.dark.current);
    fixtures.push((
        "displays-two",
        snapshot,
        vec![path(DAY), path(HDR)],
        vec![day("a.jpg"), hdr("aurora.jxr")],
    ));

    // displays-two-shared: the same world after B uses the settings above again.
    engine.handle(Message::UseSharedSettings(b(), Theme::Light), &now);
    let snapshot = engine.snapshot(&now);
    assert!(snapshot.config.displays.is_empty());
    assert_eq!(listed(&snapshot), vec![row(1, "A", IPS), row(2, "B", OLED)]);
    assert_eq!(view(&snapshot, &a()).light.current, light_picture(day("a.jpg")));
    assert_eq!(view(&snapshot, &b()).light.current, light_picture(day("b.jpg")));
    assert_eq!(snapshot.light.current, light_picture(day("b.jpg")));
    fixtures.push((
        "displays-two-shared",
        snapshot,
        vec![path(DAY)],
        vec![day("b.jpg"), day("a.jpg")],
    ));
    drop(engine);

    // displays-three: A and C follow (Different), B has its own Light.
    let world = fixture_world(&b_own(), &normal_state(), three_displays());
    let engine = start_raw!(world, now);
    let snapshot = engine.snapshot(&now);
    assert_eq!(
        listed(&snapshot),
        vec![
            row(1, "A", IPS),
            row(2, "B", OLED),
            (
                3,
                "C".to_string(),
                Some(PORTRAIT.to_string()),
                true,
                Some((1080, 1920))
            ),
        ]
    );
    assert_eq!(view(&snapshot, &a()).light.current, light_picture(day("a.jpg")));
    assert_eq!(view(&snapshot, &c()).light.current, light_picture(day("b.jpg")));
    assert_eq!(snapshot.light.current, light_picture(day("b.jpg")));
    assert_b_own(&snapshot);
    fixtures.push((
        "displays-three",
        snapshot,
        vec![path(DAY), path(HDR)],
        vec![day("b.jpg"), day("a.jpg"), hdr("aurora.jxr")],
    ));
    drop(engine);

    // displays-disconnected: B has its own Light and isn't connected.
    let mut state = normal_state();
    state.slideshows.displays.entry(b()).or_default().light.picture =
        shown_since(hdr("aurora.jxr"), &at("13:40"));
    let world = fixture_world(&b_own(), &state, original_desktop());
    let engine = start_raw!(world, now);
    let snapshot = engine.snapshot(&now);
    assert_eq!(
        listed(&snapshot),
        vec![
            row(1, "A", IPS),
            (2, "B".to_string(), Some(OLED.to_string()), false, None),
        ]
    );
    {
        use yaw_core::contract::DisplayThemeView;
        assert_eq!(
            view(&snapshot, &b()).light,
            DisplayThemeView {
                current: light_picture(hdr("aurora.jxr")),
                pictures: None,
            }
        );
    }
    fixtures.push((
        "displays-disconnected",
        snapshot,
        vec![path(DAY), path(HDR)],
        vec![day("a.jpg"), hdr("aurora.jxr")],
    ));
    drop(engine);

    // displays-single-own: the only display has its own Dark.
    let mut own_dark = Background::defaults(Theme::Dark);
    own_dark.source = Source::Color;
    own_dark.mode = Mode::Single;
    own_dark.color.value = DARK_COLORS[0];
    let cfg = set_own(normal_config(), &a(), Theme::Dark, Some(own_dark));
    let world = fixture_world(&cfg, &normal_state(), original_desktop());
    let engine = start_raw!(world, now);
    let snapshot = engine.snapshot(&now);
    assert_eq!(listed(&snapshot), vec![row(1, "A", IPS)]);
    assert_eq!(
        snapshot
            .config
            .displays
            .get(&a())
            .and_then(|entry| entry.name.clone()),
        Some(IPS.to_string())
    );
    assert_eq!(
        view(&snapshot, &a()).dark.current,
        Current::Color {
            value: DARK_COLORS[0]
        }
    );
    assert_eq!(view(&snapshot, &a()).light.current, snapshot.light.current);
    fixtures.push((
        "displays-single-own",
        snapshot,
        vec![path(DAY)],
        vec![day("a.jpg")],
    ));
    drop(engine);

    // displays-all-own: A and B both have their own Light, so no connected display uses the shared Light.
    let mut own_light = Background::defaults(Theme::Light);
    own_light.source = Source::Color;
    own_light.mode = Mode::Single;
    own_light.color.value = C_LIGHT;
    let cfg = set_own(b_own(), &a(), Theme::Light, Some(own_light));
    let world = fixture_world(&cfg, &normal_state(), two_displays());
    let engine = start_raw!(world, now);
    let snapshot = engine.snapshot(&now);
    assert_eq!(listed(&snapshot), vec![row(1, "A", IPS), row(2, "B", OLED)]);
    assert_eq!(
        view(&snapshot, &a()).light.current,
        Current::Color { value: C_LIGHT }
    );
    assert_b_own(&snapshot);
    assert_eq!(view(&snapshot, &a()).dark.current, snapshot.dark.current);
    assert_eq!(view(&snapshot, &b()).dark.current, snapshot.dark.current);
    fixtures.push((
        "displays-all-own",
        snapshot,
        vec![path(DAY), path(HDR)],
        vec![hdr("aurora.jxr")],
    ));
    drop(engine);

    // displays-span-spread: the shared Light on Span on both displays. Span works, so both followers show one
    // picture although the saved spread is Different (the window grays the spread line out).
    // displays-span: then B customized: its own copy has Fill, the shared settings keep Span (shown as Fill
    // with a note while B has its own settings).
    let mut span = normal_config();
    span.light.background.picture_slideshow.fit = Fit::Span;
    span.light.background.picture.fit = Fit::Span;
    let world = fixture_world(&span, &normal_state(), two_displays());
    let mut engine = start_raw!(world, now);
    let spanned = Current::Picture {
        path: day("a.jpg"),
        fit: Fit::Span,
        fill: Color::WHITE,
    };
    let snapshot = engine.snapshot(&now);
    assert_eq!(listed(&snapshot), vec![row(1, "A", IPS), row(2, "B", OLED)]);
    assert_eq!(view(&snapshot, &a()).light.current, spanned);
    assert_eq!(view(&snapshot, &b()).light.current, spanned);
    assert_eq!(
        snapshot.config.light.spread.picture_slideshow,
        Spread::Different,
        "displays-span-spread: saved spread"
    );
    fixtures.push((
        "displays-span-spread",
        snapshot,
        vec![path(DAY)],
        vec![day("a.jpg")],
    ));
    engine.handle(Message::CustomizeDisplay(b(), Theme::Light), &now);
    let snapshot = engine.snapshot(&now);
    let own = snapshot
        .config
        .displays
        .get(&b())
        .and_then(|entry| entry.light.as_ref())
        .map(|theme| theme.background.clone())
        .unwrap();
    assert_eq!(
        (own.picture_slideshow.fit, own.picture.fit),
        (Fit::Fill, Fit::Fill),
        "displays-span: B's own fits"
    );
    let mut filled = span.light.background.clone();
    filled.picture_slideshow.fit = Fit::Fill;
    filled.picture.fit = Fit::Fill;
    assert_eq!(own, filled, "displays-span: B's own copy");
    assert_eq!(
        snapshot.config.light, span.light,
        "displays-span: shared Light keeps Span"
    );
    assert_eq!(listed(&snapshot), vec![row(1, "A", IPS), row(2, "B", OLED)]);
    assert_eq!(view(&snapshot, &a()).light.current, spanned);
    assert_eq!(snapshot.light.current, spanned);
    {
        use yaw_core::contract::DisplayThemeView;
        assert_eq!(
            view(&snapshot, &b()).light,
            DisplayThemeView {
                current: light_picture(day("a.jpg")),
                pictures: Some(PictureCount { pictures: 3, hdr: 1 }),
            }
        );
    }
    fixtures.push(("displays-span", snapshot, vec![path(DAY)], vec![day("a.jpg")]));
    drop(engine);

    // Write them: pretty JSON with one trailing LF.
    let out = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("ui")
        .join("src")
        .join("contract")
        .join("fixtures");
    std::fs::create_dir_all(out.join("thumbnails")).unwrap();
    std::fs::create_dir_all(out.join("previews")).unwrap();
    let colors = [
        [0xE8, 0x9F, 0x4C],
        [0x4C, 0x8F, 0xE8],
        [0x7A, 0x5C, 0xC8],
        [0x3C, 0xB3, 0x71],
        [0xC8, 0x5C, 0x7A],
        [0x9F, 0xE8, 0x4C],
    ];
    let write = |file: &Path, text: String| {
        let mut text = text;
        text.push('\n');
        std::fs::write(file, &text).unwrap();
        let read = std::fs::read_to_string(file).unwrap();
        assert!(
            (read.ends_with("}\n") || read.ends_with("]\n")) && !read.ends_with("\n\n"),
            "{file:?} ends with one LF"
        );
        assert!(!read.contains('\r'), "{file:?} has LF line endings only");
        serde_json::from_str::<Value>(&read).unwrap()
    };

    for (name, snapshot, folders, previews) in &fixtures {
        let wire = serde_json::to_value(snapshot).unwrap();
        let mut texts = Vec::new();
        for part in ["config", "light", "dark", "displays"] {
            strings(&wire[part], &mut texts);
        }
        for text in &texts {
            assert!(!text.contains('\\'), "{name}: {text} uses forward slashes");
        }
        let read = write(
            &out.join(format!("{name}.json")),
            serde_json::to_string_pretty(snapshot).unwrap(),
        );
        assert_eq!(read, wire, "{name}");

        // Folder previews: Light then Dark, flattened.
        let [light, dark] = wanted_lists(snapshot);
        let mut events: Vec<Thumbnails> = Vec::new();
        for preview in light.into_iter().chain(dark) {
            let files = if preview.folder == path(HDR) {
                hdr_files()
            } else {
                day_files()
            };
            let made = pictures(files, preview.capabilities)
                .into_iter()
                .zip(colors)
                .map(|(picture, color)| (picture, Some(png(color))))
                .collect();
            events.push(payload(&preview, made));
        }
        let shown: Vec<PathBuf> = events.iter().map(|event| event.folder.clone()).collect();
        assert_eq!(&shown, folders, "{name}: thumbnail folders");
        let read = write(
            &out.join("thumbnails").join(format!("{name}.json")),
            serde_json::to_string_pretty(&events).unwrap(),
        );
        assert!(!read.to_string().contains("\\\\"), "{name}: forward-slash paths");
        assert_eq!(read, serde_json::to_value(&events).unwrap(), "{name}");

        // Current-picture previews: Light then Dark, flattened.
        let [light, dark] = current_picture_lists(snapshot);
        let events: Vec<PreviewImage> = light
            .into_iter()
            .chain(dark)
            .zip(colors)
            .map(|(current, color)| preview_image(&current, Some(png(color))))
            .collect();
        let shown: Vec<PathBuf> = events.iter().map(|event| event.path.clone()).collect();
        assert_eq!(&shown, previews, "{name}: preview paths");
        let read = write(
            &out.join("previews").join(format!("{name}.json")),
            serde_json::to_string_pretty(&events).unwrap(),
        );
        assert!(!read.to_string().contains("\\\\"), "{name}: forward-slash paths");
        assert_eq!(read, serde_json::to_value(&events).unwrap(), "{name}");
    }
}
