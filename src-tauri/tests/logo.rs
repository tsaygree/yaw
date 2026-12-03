#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(windows)]

//! The logo that follows the theme (DESIGN.md §9.4): the app embeds a sun logo for Light and a moon
//! logo for Dark as ICO files with one 32-bit DIB per size; it picks the size closest above the one
//! Windows wants and decodes it to top-down RGBA, refusing malformed files without panicking. The
//! logo's theme is the "On now" badge's (`status.theme`), and Stopped keeps the logo as it is. The
//! tray and the settings window are wired to it: their order is read from the sources, because the
//! tray needs a real `tauri::App` and creates a real tray icon.
//!
//! The logo module is imported inside each test, so that this file stands alone. Expected colours,
//! pixels and sizes are literals written here; ICO files for the reader are synthetic and built here.
//! Snapshots start from an engine snapshot on the core's fakes. No tray, window, notification or
//! registry is used.

use std::fs;
use std::path::Path;

use yaw_core::appearance::Theme;
use yaw_core::config::{Config, TimeOfDay};
use yaw_core::contract::{Current, Snapshot, Status, ThemeView};
use yaw_core::engine::Capabilities;

/// Every size of the embedded logos, smallest first.
const RUNTIME_SIZES: [u32; 8] = [16, 20, 24, 32, 40, 48, 64, 128];

const WHITE: [u8; 4] = [255, 255, 255, 255];
const YELLOW: [u8; 4] = [255, 200, 61, 255];
const GLYPH: [u8; 4] = [228, 231, 238, 255];
const BLUE: [u8; 4] = [30, 58, 138, 255];
/// A moon pixel 63/64 crescent and 1/64 circle, colours averaged.
const BOUNDARY: [u8; 4] = [225, 228, 236, 255];

/// The RGBA pixel at (x, y) of a top-down, row-major RGBA buffer of width `size`.
fn pixel(rgba: &[u8], size: u32, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * size + x) * 4) as usize;
    rgba[i..i + 4].try_into().unwrap()
}

// ---- Synthetic ICO files ----

/// A 32-bit DIB icon image of a `size` px top-down RGBA picture: the 40-byte header (height twice
/// the size), BGRA rows bottom-up, then an all-zero AND mask of DWORD-aligned rows.
fn dib(size: u32, rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&i32::try_from(size).unwrap().to_le_bytes());
    out.extend_from_slice(&i32::try_from(2 * size).unwrap().to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&[0u8; 24]); // compression 0 and the rest of the header
    for y in (0..size).rev() {
        for x in 0..size {
            let [r, g, b, a] = pixel(rgba, size, x, y);
            out.extend_from_slice(&[b, g, r, a]);
        }
    }
    let mask_row = size.div_ceil(32) * 4;
    out.resize(out.len() + (mask_row * size) as usize, 0);
    out
}

/// An ICO file of 32-bit DIB images, one per `(size, rgba)`, in this order.
fn ico(images: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let count = u16::try_from(images.len()).unwrap();
    let mut out = Vec::new();
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    let bodies: Vec<Vec<u8>> = images.iter().map(|(size, rgba)| dib(*size, rgba)).collect();
    let mut offset = 6 + 16 * images.len();
    for ((size, _), body) in images.iter().zip(&bodies) {
        let side = u8::try_from(*size).unwrap();
        out.extend_from_slice(&[side, side, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(&u32::try_from(body.len()).unwrap().to_le_bytes());
        out.extend_from_slice(&u32::try_from(offset).unwrap().to_le_bytes());
        offset += body.len();
    }
    for body in &bodies {
        out.extend_from_slice(body);
    }
    out
}

/// 2 px: distinct top and bottom rows, red unlike blue, alpha 0, 17 and 255; a transparent pixel
/// keeps its colour.
fn two() -> Vec<u8> {
    [
        [10, 20, 30, 255],
        [40, 50, 60, 17],
        [70, 80, 90, 0],
        [200, 1, 100, 255],
    ]
    .concat()
}

/// 3 px: every pixel different, alpha 0, 17 and 255.
fn three() -> Vec<u8> {
    (0u8..9)
        .flat_map(|i| {
            let (x, y) = (i % 3, i / 3);
            [
                i * 20 + 1,
                100 + y,
                250 - x * 7,
                [0, 17, 255][usize::from((x + y) % 3)],
            ]
        })
        .collect()
}

/// The valid two-entry ICO the reader tests start from: 2 px, then 3 px.
fn valid() -> Vec<u8> {
    ico(&[(2, two()), (3, three())])
}

/// Byte offsets in `valid()`.
const ENTRY_0: usize = 6; // directory entry of the 2 px image
const ENTRY_1: usize = 6 + 16; // directory entry of the 3 px image

fn read_u32(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

fn write_u16(bytes: &mut [u8], at: usize, value: u16) {
    bytes[at..at + 2].copy_from_slice(&value.to_le_bytes());
}

fn write_u32(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

fn write_i32(bytes: &mut [u8], at: usize, value: i32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

#[test]
fn embedded_logos_have_dedicated_sizes_and_expected_pixels() {
    use yaw_shell::logo::{data, ico_sizes, picture};

    for theme in [Theme::Light, Theme::Dark] {
        assert_eq!(
            ico_sizes(data(theme)),
            Some(RUNTIME_SIZES.to_vec()),
            "{theme:?}: every runtime size"
        );
    }

    let sun = picture(Theme::Light, 16).expect("the 16 px sun");
    assert_eq!(sun.size, 16);
    assert_eq!(sun.rgba.len(), 1024);
    for (x, y) in [(7, 7), (8, 7), (7, 8), (8, 8)] {
        assert_eq!(pixel(&sun.rgba, 16, x, y), WHITE, "sun 16: centre ({x}, {y})");
    }
    for (x, y) in [(7, 2), (8, 2), (13, 7), (8, 13), (2, 8)] {
        assert_eq!(pixel(&sun.rgba, 16, x, y), WHITE, "sun 16: ray ({x}, {y})");
    }
    for (x, y) in [(4, 4), (11, 4), (4, 11), (11, 11)] {
        assert_eq!(
            pixel(&sun.rgba, 16, x, y),
            WHITE,
            "sun 16: diagonal ray ({x}, {y})"
        );
    }
    for (x, y) in [(7, 4), (8, 4), (4, 5)] {
        assert_eq!(pixel(&sun.rgba, 16, x, y), YELLOW, "sun 16: circle ({x}, {y})");
    }
    assert_eq!(pixel(&sun.rgba, 16, 0, 0)[3], 0, "sun 16: corner");

    let moon = picture(Theme::Dark, 16).expect("the 16 px moon");
    assert_eq!(moon.size, 16);
    assert_eq!(moon.rgba.len(), 1024);
    for (x, y) in [(6, 5), (5, 6)] {
        assert_eq!(
            pixel(&moon.rgba, 16, x, y),
            BOUNDARY,
            "moon 16: antialiased crescent boundary ({x}, {y})"
        );
    }
    for (x, y) in [(6, 6), (5, 7), (6, 7), (5, 9), (7, 9)] {
        assert_eq!(pixel(&moon.rgba, 16, x, y), GLYPH, "moon 16: crescent ({x}, {y})");
    }
    for (x, y) in [(8, 6), (9, 5), (3, 3)] {
        assert_eq!(pixel(&moon.rgba, 16, x, y), BLUE, "moon 16: circle ({x}, {y})");
    }
    assert_eq!(pixel(&moon.rgba, 16, 15, 15)[3], 0, "moon 16: corner");

    for theme in [Theme::Light, Theme::Dark] {
        for (wanted, size) in [(17, 20), (28, 32), (36, 40), (56, 64), (96, 128), (300, 128)] {
            let picked = picture(theme, wanted).expect("a picture");
            assert_eq!(picked.size, size, "{theme:?}: {wanted} px wanted");
            assert_eq!(
                picked.rgba.len(),
                (size * size * 4) as usize,
                "{theme:?}: {wanted} px wanted"
            );
        }
    }
}

#[test]
fn size_selection_is_order_independent() {
    use yaw_shell::logo::pick;

    let expected = [
        (0, 16),
        (16, 16),
        (17, 20),
        (28, 32),
        (36, 40),
        (56, 64),
        (96, 128),
        (300, 128),
    ];
    let sorted = RUNTIME_SIZES.to_vec();
    let mut reversed = sorted.clone();
    reversed.reverse();
    let unsorted = vec![48, 16, 128, 24, 64, 20, 40, 32];
    for sizes in [&sorted, &reversed, &unsorted] {
        for (wanted, size) in expected {
            assert_eq!(pick(sizes, wanted), Some(size), "{sizes:?}: {wanted} px wanted");
        }
    }
    assert_eq!(pick(&[], 16), None, "no sizes");
    assert_eq!(pick(&[24], 1), Some(24), "the only size, from below");
    assert_eq!(pick(&[24], 100), Some(24), "the only size, from above");
}

#[test]
fn ico_reader_decodes_bottom_up_bgra_and_preserves_alpha() {
    use yaw_shell::logo::{ico_rgba, ico_sizes};

    let bytes = valid();
    assert_eq!(ico_sizes(&bytes), Some(vec![2, 3]));
    assert_eq!(ico_rgba(&bytes, 2), Some(two()), "2 px, top-down RGBA");
    assert_eq!(ico_rgba(&bytes, 3), Some(three()), "3 px, top-down RGBA");
    assert_eq!(ico_rgba(&bytes, 4), None, "no 4 px entry");
}

#[test]
fn ico_reader_rejects_malformed_containers_without_panics() {
    use yaw_shell::logo::{ico_rgba, ico_sizes};

    let base = valid();
    let dib_0 = read_u32(&base, ENTRY_0 + 12) as usize; // the 2 px image
    let dib_1 = read_u32(&base, ENTRY_1 + 12) as usize; // the 3 px image, last in the file

    /// `base` changed by `change`.
    fn changed(base: &[u8], change: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
        let mut bytes = base.to_vec();
        change(&mut bytes);
        bytes
    }
    /// The 3 px image cut to `length` bytes, with the directory saying so.
    fn last_cut_to(base: &[u8], dib_1: usize, length: usize) -> Vec<u8> {
        changed(base, |b| {
            b.truncate(dib_1 + length);
            write_u32(b, ENTRY_1 + 8, u32::try_from(length).unwrap());
        })
    }

    let colour_1 = 3 * 3 * 4;
    let mask_1 = 4 * 3;
    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("empty", Vec::new()),
        ("short header", base[..4].to_vec()),
        ("reserved not 0", changed(&base, |b| write_u16(b, 0, 1))),
        ("type not 1", changed(&base, |b| write_u16(b, 2, 2))),
        ("zero count", changed(&base, |b| write_u16(b, 4, 0))),
        ("incomplete directory", base[..ENTRY_1 + 8].to_vec()),
        (
            "offset u32::MAX",
            changed(&base, |b| write_u32(b, ENTRY_0 + 12, u32::MAX)),
        ),
        (
            "length u32::MAX",
            changed(&base, |b| write_u32(b, ENTRY_0 + 8, u32::MAX)),
        ),
        (
            "entry past the bytes",
            changed(&base, |b| b.truncate(b.len() - 1)),
        ),
        ("short DIB", changed(&base, |b| write_u32(b, ENTRY_0 + 8, 20))),
        (
            "header not 40 bytes",
            changed(&base, |b| write_u32(b, dib_0, 108)),
        ),
        (
            "PNG payload",
            changed(&base, |b| {
                b[dib_0..dib_0 + 8].copy_from_slice(&[0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
            }),
        ),
        (
            "DIB width mismatch",
            changed(&base, |b| write_i32(b, dib_0 + 4, 3)),
        ),
        (
            "DIB height mismatch",
            changed(&base, |b| write_i32(b, dib_0 + 8, 2)),
        ),
        (
            "negative DIB height",
            changed(&base, |b| write_i32(b, dib_0 + 8, -4)),
        ),
        ("non-square directory", changed(&base, |b| b[ENTRY_0 + 1] = 3)),
        (
            "directory planes",
            changed(&base, |b| write_u16(b, ENTRY_0 + 4, 2)),
        ),
        (
            "directory bits",
            changed(&base, |b| write_u16(b, ENTRY_0 + 6, 24)),
        ),
        ("DIB planes", changed(&base, |b| write_u16(b, dib_0 + 12, 2))),
        ("DIB bits", changed(&base, |b| write_u16(b, dib_0 + 14, 24))),
        (
            "compression not 0",
            changed(&base, |b| write_u32(b, dib_0 + 16, 3)),
        ),
        ("truncated colour", last_cut_to(&base, dib_1, 40 + colour_1 - 1)),
        (
            "truncated mask",
            last_cut_to(&base, dib_1, 40 + colour_1 + mask_1 - 1),
        ),
    ];
    for (what, bytes) in cases {
        assert_eq!(ico_sizes(&bytes), None, "{what}: no sizes");
        for size in [2, 3] {
            assert_eq!(ico_rgba(&bytes, size), None, "{what}: no {size} px picture");
        }
    }
}

/// A snapshot read from an engine on the core's fakes (an empty desktop, a zero random generator,
/// default capabilities, 2026-11-14 12:00 UTC): the starting point of the snapshots here, so they
/// hold every field a snapshot has.
fn engine_snapshot() -> Snapshot {
    use std::collections::BTreeMap;

    use yaw_core::appearance::{Color, Fit};
    use yaw_core::engine::{Engine, Platform};
    use yaw_core::fakes::{
        CallLog, FakeAutostart, FakePictureFolder, FakeStore, FakeSystemTheme, FakeWallpaper,
    };
    use yaw_core::slideshow::Random;
    use yaw_core::state::OwnBackground;

    struct Zero;

    impl Random for Zero {
        fn next_u64(&mut self) -> u64 {
            0
        }
    }

    let log = CallLog::new();
    let desktop = OwnBackground {
        pictures: BTreeMap::new(),
        fit: Fit::Fill,
        color: Color::BLACK,
        rotation: None,
    };
    let now = "2026-11-14T12:00:00Z"
        .parse::<jiff::Timestamp>()
        .unwrap()
        .to_zoned_datetime(jiff::tz::TimeZone::UTC);
    let engine = Engine::start(
        Platform {
            theme: FakeSystemTheme::new(&log),
            wallpaper: FakeWallpaper::new(&log, desktop),
            folder: FakePictureFolder::new(&log),
            store: FakeStore::new(&log),
            autostart: Box::new(FakeAutostart::new()),
        },
        Zero,
        Capabilities::default(),
        &now,
    );
    engine.snapshot(&now)
}

/// A snapshot whose "On now" badge shows `theme`, with the given flags, configuration and time,
/// starting from an engine snapshot.
fn snapshot(theme: Theme, manual: bool, paused: bool, config: Config, time: TimeOfDay) -> Snapshot {
    let mut snapshot = engine_snapshot();
    snapshot.version = String::new();
    snapshot.time = time;
    snapshot.config = config;
    snapshot.status = Status {
        theme,
        manual,
        paused,
        text: String::new(),
        tray: String::new(),
    };
    snapshot.light = ThemeView {
        current: Current::Nothing,
        pictures: None,
    };
    snapshot.dark = ThemeView {
        current: Current::Nothing,
        pictures: None,
    };
    snapshot.problems = Vec::new();
    snapshot.capabilities = Capabilities::default();
    snapshot.revision = 0;
    snapshot
}

#[test]
fn logo_theme_is_the_reported_badge_theme() {
    use yaw_shell::logo::theme;
    use yaw_shell::runner::Update;

    let noon = TimeOfDay::new(12, 0).unwrap();
    // A schedule that says Light at noon.
    let mut daytime = Config::default();
    daytime.schedule.light_start = TimeOfDay::new(6, 0).unwrap();
    daytime.schedule.dark_start = TimeOfDay::new(18, 0).unwrap();
    // A schedule that says Dark at noon.
    let mut nighttime = Config::default();
    nighttime.schedule.light_start = TimeOfDay::new(18, 0).unwrap();
    nighttime.schedule.dark_start = TimeOfDay::new(6, 0).unwrap();

    let cases = [
        (
            "Light",
            snapshot(Theme::Light, false, false, daytime.clone(), noon),
            Theme::Light,
        ),
        (
            "Dark",
            snapshot(Theme::Dark, false, false, nighttime.clone(), noon),
            Theme::Dark,
        ),
        (
            "paused in Dark",
            snapshot(Theme::Dark, false, true, nighttime.clone(), noon),
            Theme::Dark,
        ),
        (
            "switched to Light",
            snapshot(Theme::Light, true, false, nighttime.clone(), noon),
            Theme::Light,
        ),
        (
            "schedule says Light, badge Dark",
            snapshot(Theme::Dark, true, false, daytime, noon),
            Theme::Dark,
        ),
        (
            "schedule says Dark, badge Light",
            snapshot(Theme::Light, false, true, nighttime, noon),
            Theme::Light,
        ),
    ];
    for (what, snapshot, expected) in cases {
        assert_eq!(theme(&Update::Snapshot(snapshot)), Some(expected), "{what}");
    }
    assert_eq!(theme(&Update::Stopped), None, "Stopped keeps the logo");
}

// ---- Wiring, read from the sources ----

/// A source file's text with all whitespace removed.
fn compact_source(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(name);
    let text = fs::read_to_string(&path).unwrap_or_else(|_| panic!("{name} is readable"));
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

/// The text after the first `marker` in `text` (and after `after`, when given) up to its first `{`,
/// that is the signature, and the block that `{` opens, braces inside string literals skipped.
fn item<'a>(file: &str, text: &'a str, after: Option<&str>, marker: &str) -> (&'a str, &'a str) {
    let from = after.map_or(0, |after| {
        text.find(after)
            .unwrap_or_else(|| panic!("{file}: `{after}` is missing"))
    });
    let start = from
        + text[from..]
            .find(marker)
            .unwrap_or_else(|| panic!("{file}: `{marker}` is missing"));
    let open = start
        + text[start..]
            .find('{')
            .unwrap_or_else(|| panic!("{file}: `{marker}` has no body"));
    let (mut depth, mut in_string, mut escaped) = (0usize, false, false);
    for (at, c) in text[open..].char_indices() {
        if in_string {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => in_string = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => in_string = true,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return (&text[start..open], &text[open..=open + at]);
                }
            }
            _ => {}
        }
    }
    panic!("{file}: the body of `{marker}` is not closed");
}

/// Where `piece` first occurs in `text`.
fn at(what: &str, text: &str, piece: &str) -> usize {
    text.find(piece)
        .unwrap_or_else(|| panic!("{what}: `{piece}` is missing"))
}

/// Asserts that `wanted` occur in `text` in this order, each after the end of the one before.
fn assert_in_order(what: &str, text: &str, wanted: &[&str]) {
    let mut from = 0;
    for piece in wanted {
        match text[from..].find(piece) {
            Some(at) => from += at + piece.len(),
            None => panic!("{what}: `{piece}` is missing, or not after the strings before it in {wanted:?}"),
        }
    }
}

#[test]
fn tray_and_window_logo_wiring_precedes_the_unchanged_view_return() {
    // main: the tray (and with it the logo state) exists before the engine starts.
    let main = compact_source("main.rs");
    assert_in_order("main.rs", &main, &["tray::create(", "yaw_shell::start("]);

    let tray = compact_source("tray.rs");

    // tray::create: starts from the app theme, manages the logo state before the tray is built and
    // returned, and takes both logos and their dotted copies from the logo module.
    let (_, create) = item("tray.rs", &tray, None, "pubfncreate(");
    let what = "tray.rs `create`";
    let start_theme = at(what, create, "bridge::app_theme()");
    let logos = at(what, create, "Logos::new(");
    assert!(
        start_theme < logos,
        "{what}: the start theme is read before the logo state is made"
    );
    assert!(
        logos < at(what, create, ".build(app)"),
        "{what}: the logo state is managed before the tray is built"
    );
    assert!(
        logos < at(what, create, "Ok(Tray{"),
        "{what}: the logo state is managed before `create` returns"
    );
    for piece in [
        "logo::picture(",
        "Theme::Light",
        "Theme::Dark",
        "with_warning_dot(",
    ] {
        at(what, create, piece);
    }
    assert!(
        !create.contains("default_window_icon"),
        "{what}: the tray no longer uses the default window icon"
    );

    // Reporter::update: the logo theme is taken from the update before the update is consumed, and
    // posted with the view to the main-thread `apply`.
    let (_, update) = item("tray.rs", &tray, Some("ReportforReporter{"), "fnupdate(");
    let what = "tray.rs `Reporter::update`";
    assert!(
        at(what, update, "logo::theme(&update)") < at(what, update, "matchupdate{"),
        "{what}: the logo theme is read before the update is consumed"
    );
    assert_in_order(
        what,
        update,
        &["logo::theme(&update)", "run_on_main_thread(", "apply(&app,"],
    );

    // apply: the logo theme and the warning are shown before the early return for an unchanged view.
    let (signature, apply) = item("tray.rs", &tray, None, "fnapply(");
    let what = "tray.rs `apply`";
    at(
        &format!("{what}'s signature"),
        signature,
        "next_theme:Option<Theme>",
    );
    let unchanged = at(what, apply, "ifnext==shown.view{return;}");
    let resolved = at(what, apply, "next_theme.unwrap_or(shown.logo_theme)");
    assert!(
        resolved < unchanged,
        "{what}: the logo theme is resolved before the early return"
    );
    for piece in [
        "!=shown.logo_theme",
        "next.warning!=shown.view.warning",
        "set_icon(",
        "logo::show(",
        "shown.logo_theme=",
    ] {
        let found = at(what, apply, piece);
        assert!(
            resolved < found && found < unchanged,
            "{what}: `{piece}` is after the logo theme is resolved and before the early return"
        );
    }
    assert!(
        !apply[unchanged..].contains("set_icon("),
        "{what}: no icon change after the early return"
    );

    // bridge::open: the builder gets the logo before it is built; the built window gets both icons
    // before its backdrop.
    let bridge = compact_source("bridge.rs");
    let (_, open) = item("bridge.rs", &bridge, None, "pubfnopen<");
    let what = "bridge.rs `open`";
    at(what, open, "window(app,");
    assert_in_order(
        what,
        open,
        &[
            "logo::prepare(app,",
            ".build()",
            "logo::attach(&window)",
            "apply_backdrop(",
        ],
    );
}
