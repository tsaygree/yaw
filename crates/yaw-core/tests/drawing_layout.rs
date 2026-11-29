#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Geometry of a drawn picture (DESIGN.md §5.3): where each fit puts the picture on a display, how a
//! clip of the shown picture maps back to its stored pixels under an EXIF orientation, and which
//! looks Windows shows the same. Pure functions; all sizes are synthetic.

use yaw_core::appearance::{Color, Fit};
use yaw_core::drawing::{Layout, Look, Rect, Size, layout, looks_match, stored};

const RED: Color = Color::rgb(0xFF, 0, 0);
const BLUE: Color = Color::rgb(0, 0, 0xFF);

fn r(x: u32, y: u32, width: u32, height: u32) -> Rect {
    Rect { x, y, width, height }
}

fn s(width: u32, height: u32) -> Size {
    Size { width, height }
}

fn look(fit: Fit, color: Color) -> Look {
    Look { fit, color }
}

/// At least 256 cases (more if PROPTEST_CASES asks for it); no failure files.
fn runner() -> proptest::test_runner::TestRunner {
    use proptest::test_runner::{Config, TestRunner};
    let defaults = Config::default();
    let cases = defaults.cases.max(256);
    TestRunner::new(Config {
        cases,
        failure_persistence: None,
        ..defaults
    })
}

#[test]
fn fill_crops_the_center_to_the_display_aspect() {
    assert_eq!(
        layout(Fit::Fill, s(400, 100), s(200, 200)),
        Some(Layout {
            source: r(150, 0, 100, 100),
            target: r(0, 0, 200, 200),
            tile: false,
        })
    );
    assert_eq!(
        layout(Fit::Fill, s(100, 400), s(300, 100)),
        Some(Layout {
            source: r(0, 183, 100, 33),
            target: r(0, 0, 300, 100),
            tile: false,
        })
    );
    assert_eq!(
        layout(Fit::Fill, s(1920, 1080), s(3840, 2160)),
        Some(Layout {
            source: r(0, 0, 1920, 1080),
            target: r(0, 0, 3840, 2160),
            tile: false,
        })
    );
}

#[test]
fn fit_letterboxes_with_the_picture_aspect() {
    assert_eq!(
        layout(Fit::Fit, s(400, 100), s(200, 200)),
        Some(Layout {
            source: r(0, 0, 400, 100),
            target: r(0, 75, 200, 50),
            tile: false,
        })
    );
    assert_eq!(
        layout(Fit::Fit, s(100, 400), s(300, 100)),
        Some(Layout {
            source: r(0, 0, 100, 400),
            target: r(137, 0, 25, 100),
            tile: false,
        })
    );
    assert_eq!(
        layout(Fit::Fit, s(10, 5), s(200, 200)),
        Some(Layout {
            source: r(0, 0, 10, 5),
            target: r(0, 50, 200, 100),
            tile: false,
        }),
        "Fit scales up too"
    );
}

#[test]
fn stretch_uses_the_whole_picture_and_display() {
    assert_eq!(
        layout(Fit::Stretch, s(400, 100), s(200, 200)),
        Some(Layout {
            source: r(0, 0, 400, 100),
            target: r(0, 0, 200, 200),
            tile: false,
        })
    );
}

#[test]
fn center_crops_or_centers_without_scaling() {
    assert_eq!(
        layout(Fit::Center, s(400, 100), s(200, 200)),
        Some(Layout {
            source: r(100, 0, 200, 100),
            target: r(0, 50, 200, 100),
            tile: false,
        })
    );
    assert_eq!(
        layout(Fit::Center, s(5, 5), s(8, 8)),
        Some(Layout {
            source: r(0, 0, 5, 5),
            target: r(1, 1, 5, 5),
            tile: false,
        })
    );
}

#[test]
fn tile_repeats_from_the_top_left_without_scaling() {
    assert_eq!(
        layout(Fit::Tile, s(30, 20), s(100, 50)),
        Some(Layout {
            source: r(0, 0, 30, 20),
            target: r(0, 0, 30, 20),
            tile: true,
        })
    );
    assert_eq!(
        layout(Fit::Tile, s(300, 200), s(100, 50)),
        Some(Layout {
            source: r(0, 0, 100, 50),
            target: r(0, 0, 100, 50),
            tile: true,
        })
    );
}

#[test]
fn span_and_empty_sizes_are_never_drawn() {
    assert_eq!(layout(Fit::Span, s(10, 10), s(10, 10)), None);
    assert_eq!(layout(Fit::Fill, s(0, 10), s(10, 10)), None);
    assert_eq!(layout(Fit::Fit, s(10, 10), s(10, 0)), None);
}

fn inside(inner: Rect, width: u32, height: u32) -> bool {
    u64::from(inner.x) + u64::from(inner.width) <= u64::from(width)
        && u64::from(inner.y) + u64::from(inner.height) <= u64::from(height)
}

fn check_layout(fit: Fit, pw: u32, ph: u32, dw: u32, dh: u32) -> Result<(), String> {
    let found = layout(fit, s(pw, ph), s(dw, dh)).ok_or("None")?;
    let Layout { source, target, tile } = found;
    if !inside(source, pw, ph) {
        return Err(format!("source {source:?} outside the picture"));
    }
    if !inside(target, dw, dh) {
        return Err(format!("target {target:?} outside the display"));
    }
    if [source.width, source.height, target.width, target.height].contains(&0) {
        return Err(format!("an empty side: {found:?}"));
    }
    if tile != (fit == Fit::Tile) {
        return Err(format!("tile {tile} for {fit:?}"));
    }
    let (pw64, ph64, dw64, dh64) = (u64::from(pw), u64::from(ph), u64::from(dw), u64::from(dh));
    let (sw, sh) = (u64::from(source.width), u64::from(source.height));
    let (tw, th) = (u64::from(target.width), u64::from(target.height));
    match fit {
        Fit::Fill => {
            if target != r(0, 0, dw, dh) {
                return Err(format!("Fill target {target:?}"));
            }
            if (sw * dh64).abs_diff(sh * dw64) > dw64.max(dh64) {
                return Err(format!("Fill source aspect {source:?}"));
            }
        }
        Fit::Stretch => {
            if source != r(0, 0, pw, ph) || target != r(0, 0, dw, dh) {
                return Err(format!("Stretch {found:?}"));
            }
        }
        Fit::Center | Fit::Tile => {
            if (target.width, target.height) != (pw.min(dw), ph.min(dh)) {
                return Err(format!("{fit:?} target {target:?}"));
            }
        }
        Fit::Fit => {
            if source != r(0, 0, pw, ph) {
                return Err(format!("Fit source {source:?}"));
            }
            if tw != dw64 && th != dh64 {
                return Err(format!("Fit target touches no edge: {target:?}"));
            }
            if (tw * ph64).abs_diff(th * pw64) > pw64.max(ph64) {
                return Err(format!("Fit target aspect {target:?}"));
            }
        }
        Fit::Span => return Err("Span drawn".to_string()),
    }
    Ok(())
}

#[test]
fn layouts_stay_inside_and_keep_the_aspect() {
    use proptest::prelude::*;
    let strategy = (
        proptest::sample::select(vec![Fit::Fill, Fit::Fit, Fit::Stretch, Fit::Center, Fit::Tile]),
        1..=5000u32,
        1..=5000u32,
        1..=5000u32,
        1..=5000u32,
    );
    runner()
        .run(&strategy, |(fit, pw, ph, dw, dh)| {
            check_layout(fit, pw, ph, dw, dh)
                .map_err(|e| TestCaseError::fail(format!("{fit:?} picture {pw}x{ph} display {dw}x{dh}: {e}")))
        })
        .unwrap();
}

/// The shown position of stored pixel (x, y) of a W x H file under `orientation`.
fn forward(orientation: u16, x: u32, y: u32, width: u32, height: u32) -> (u32, u32) {
    match orientation {
        2 => (width - 1 - x, y),
        3 => (width - 1 - x, height - 1 - y),
        4 => (x, height - 1 - y),
        5 => (y, x),
        6 => (height - 1 - y, x),
        7 => (height - 1 - y, width - 1 - x),
        8 => (y, width - 1 - x),
        _ => (x, y),
    }
}

/// The bounding box of the stored pixels whose shown position lies in `rect`.
fn expected_stored(rect: Rect, orientation: u16, width: u32, height: u32) -> Option<Rect> {
    let mut bounds: Option<(u32, u32, u32, u32)> = None;
    for y in 0..height {
        for x in 0..width {
            let (sx, sy) = forward(orientation, x, y, width, height);
            let hit = sx >= rect.x && sx < rect.x + rect.width && sy >= rect.y && sy < rect.y + rect.height;
            if hit {
                bounds = Some(match bounds {
                    None => (x, y, x, y),
                    Some((x0, y0, x1, y1)) => (x0.min(x), y0.min(y), x1.max(x), y1.max(y)),
                });
            }
        }
    }
    bounds.map(|(x0, y0, x1, y1)| r(x0, y0, x1 - x0 + 1, y1 - y0 + 1))
}

#[test]
fn stored_matches_the_exif_orientation_model() {
    for width in 1..=5u32 {
        for height in 1..=5u32 {
            for orientation in 0..=9u16 {
                let shown = if (5..=8).contains(&orientation) {
                    s(height, width)
                } else {
                    s(width, height)
                };
                for x in 0..shown.width {
                    for y in 0..shown.height {
                        for w in 1..=shown.width - x {
                            for h in 1..=shown.height - y {
                                let rect = r(x, y, w, h);
                                let expected = expected_stored(rect, orientation, width, height)
                                    .expect("a rectangle inside the shown size has pixels");
                                assert_eq!(
                                    stored(rect, shown, orientation),
                                    expected,
                                    "stored {width}x{height}, orientation {orientation}, {rect:?}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn looks_match_ignores_the_color_except_for_fit_and_center() {
    assert!(looks_match(look(Fit::Fill, RED), look(Fit::Fill, BLUE)));
    assert!(!looks_match(look(Fit::Fit, RED), look(Fit::Fit, BLUE)));
    assert!(!looks_match(look(Fit::Center, RED), look(Fit::Center, BLUE)));
    for fit in [Fit::Tile, Fit::Stretch, Fit::Span] {
        assert!(looks_match(look(fit, RED), look(fit, BLUE)), "{fit:?}");
    }
    assert!(!looks_match(look(Fit::Fill, RED), look(Fit::Fit, RED)));
    assert!(looks_match(look(Fit::Fit, RED), look(Fit::Fit, RED)));
}

#[test]
fn layout_rounds_a_half_up() {
    // Real sizes whose exact value has a remainder of a half or more: a picture 607.5 wide, and a
    // crop 2248.9 rows high.
    assert_eq!(
        layout(Fit::Fit, s(1080, 1920), s(1920, 1080)).unwrap().target,
        r(656, 0, 608, 1080)
    );
    assert_eq!(
        layout(Fit::Fill, s(4000, 3000), s(1366, 768)).unwrap().source,
        r(0, 375, 4000, 2249)
    );
}
