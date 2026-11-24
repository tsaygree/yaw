#![cfg(windows)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Identify displays (DESIGN.md §9.1): where each display's number label goes, without showing a
//! window. A label sits at the bottom left inside its display and scales with the display's
//! shorter side; displays without a place get no label.
//!
//! All inputs are synthetic display keys and rectangles.

use yaw_core::interfaces::DisplayPlace;
use yaw_core::state::DisplayKey;

fn key(text: &str) -> DisplayKey {
    DisplayKey(text.to_string())
}

fn place(name: &str, left: i32, top: i32, width: u32, height: u32) -> DisplayPlace {
    DisplayPlace {
        key: key(name),
        name: None,
        left,
        top,
        width,
        height,
    }
}

#[test]
fn labels_pair_numbers_with_display_rectangles() {
    use yaw_windows::identify::{Label, labels};

    let places = [place("A", 0, 0, 1920, 1080), place("B", 1920, 0, 3840, 2160)];
    let numbers = [(key("B"), 2), (key("A"), 1), (key("Z"), 3)];
    assert_eq!(
        labels(&numbers, &places),
        vec![
            Label {
                number: 2,
                left: 2040,
                top: 1680,
                size: 360,
            },
            Label {
                number: 1,
                left: 60,
                top: 840,
                size: 180,
            },
        ]
    );
}

#[test]
fn the_label_sits_bottom_left_inside_its_display_and_scales_with_it() {
    use yaw_windows::identify::label_box;

    for (display, expected) in [
        (place("A", 0, 0, 1920, 1080), (60, 840, 180)),
        (place("B", 1920, 0, 3840, 2160), (2040, 1680, 360)),
        (place("C", -1080, -420, 1080, 1920), (-1020, 1260, 180)),
        (place("D", 0, 0, 5, 3), (0, 2, 1)),
    ] {
        let (left, top, size) = label_box(&display);
        assert_eq!((left, top, size), expected, "{display:?}");
        let size = i64::from(size);
        let (left, top) = (i64::from(left), i64::from(top));
        assert!(left >= i64::from(display.left), "{display:?}");
        assert!(top >= i64::from(display.top), "{display:?}");
        assert!(
            left + size <= i64::from(display.left) + i64::from(display.width),
            "{display:?}"
        );
        assert!(
            top + size <= i64::from(display.top) + i64::from(display.height),
            "{display:?}"
        );
    }
}
