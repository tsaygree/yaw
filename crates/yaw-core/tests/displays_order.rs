#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! How YAW numbers displays (DESIGN.md §6.7, D1): connected displays first, the one at the desktop's
//! origin first, then by left edge, top edge and key; then displays that aren't connected but have
//! own settings, by key. Entries without own settings that aren't connected aren't listed.
//!
//! The new module is imported inside each test. All keys are synthetic.

use std::collections::BTreeMap;

use yaw_core::appearance::Theme;
use yaw_core::config::{Background, DisplaySettings, DisplayTheme};
use yaw_core::state::DisplayKey;

fn key(name: &str) -> DisplayKey {
    DisplayKey(name.to_string())
}

fn place(name: &str, left: i32, top: i32, width: u32, height: u32) -> yaw_core::interfaces::DisplayPlace {
    yaw_core::interfaces::DisplayPlace {
        key: key(name),
        name: None,
        left,
        top,
        width,
        height,
    }
}

/// An entry with own settings for the given themes (and no name).
fn own(light: bool, dark: bool) -> DisplaySettings {
    let theme = |on: bool, theme: Theme| {
        on.then(|| DisplayTheme {
            background: Background::defaults(theme),
        })
    };
    DisplaySettings {
        name: None,
        light: theme(light, Theme::Light),
        dark: theme(dark, Theme::Dark),
    }
}

fn name_only(name: &str) -> DisplaySettings {
    DisplaySettings {
        name: Some(name.to_string()),
        light: None,
        dark: None,
    }
}

/// (number, key, connected) of each listed display.
fn numbers(listed: &[yaw_core::displays::Listed]) -> Vec<(u32, String, bool)> {
    listed
        .iter()
        .map(|entry| (entry.number, entry.key.0.clone(), entry.place.is_some()))
        .collect()
}

fn connected(pairs: &[(u32, &str)]) -> Vec<(u32, String, bool)> {
    pairs
        .iter()
        .map(|(number, name)| (*number, (*name).to_string(), true))
        .collect()
}

#[test]
fn the_main_display_comes_first_then_left_to_right() {
    use yaw_core::displays::list;

    let layout = [
        place("C", 3840, 0, 1920, 1080),
        place("A", 0, 0, 1920, 1080),
        place("B", -1920, 0, 1920, 1080),
    ];
    let listed = list(&layout, &BTreeMap::new());
    assert_eq!(numbers(&listed), connected(&[(1, "A"), (2, "B"), (3, "C")]));
    assert_eq!(listed[0].place, Some(layout[1].clone()));
    assert_eq!(listed[1].place, Some(layout[2].clone()));
    assert_eq!(listed[2].place, Some(layout[0].clone()));
}

#[test]
fn equal_left_edges_go_top_to_bottom_then_by_key() {
    use yaw_core::displays::list;

    let layout = [
        place("A", 0, 0, 1920, 1080),
        place("D", 1920, 0, 1920, 1080),
        place("C", 1920, 0, 1920, 1080),
        place("B", 1920, -1080, 1920, 1080),
    ];
    assert_eq!(
        numbers(&list(&layout, &BTreeMap::new())),
        connected(&[(1, "A"), (2, "B"), (3, "C"), (4, "D")])
    );
}

#[test]
fn mirrored_displays_are_numbered_by_key() {
    use yaw_core::displays::list;

    let layout = [place("B", 0, 0, 1920, 1080), place("A", 0, 0, 1920, 1080)];
    assert_eq!(
        numbers(&list(&layout, &BTreeMap::new())),
        connected(&[(1, "A"), (2, "B")])
    );
}

#[test]
fn without_a_display_at_the_origin_all_go_left_to_right() {
    use yaw_core::displays::list;

    let layout = [place("A", 100, 100, 1920, 1080), place("B", -3840, 0, 1920, 1080)];
    assert_eq!(
        numbers(&list(&layout, &BTreeMap::new())),
        connected(&[(1, "B"), (2, "A")])
    );
}

#[test]
fn not_connected_displays_with_own_settings_follow_by_key() {
    use yaw_core::displays::list;

    let layout = [place("G", 0, 0, 1920, 1080)];
    let entries = BTreeMap::from([
        (key("D"), own(true, false)),
        (key("E"), own(false, true)),
        (key("F"), name_only("Stored F")),
        (key("G"), own(true, false)),
    ]);
    let listed = list(&layout, &entries);
    assert_eq!(
        numbers(&listed),
        vec![
            (1, "G".to_string(), true),
            (2, "D".to_string(), false),
            (3, "E".to_string(), false),
        ]
    );
    assert_eq!(listed[0].place, Some(layout[0].clone()));
    assert_eq!(listed[1].place, None);
    assert_eq!(listed[2].place, None);
}

#[test]
fn an_empty_layout_lists_only_displays_with_own_settings() {
    use yaw_core::displays::list;

    let entries = BTreeMap::from([(key("D"), own(true, false)), (key("F"), name_only("Stored F"))]);
    assert_eq!(numbers(&list(&[], &entries)), vec![(1, "D".to_string(), false)]);
}

#[test]
fn a_repeated_key_keeps_its_first_place() {
    use yaw_core::displays::list;

    let layout = [place("A", 0, 0, 1920, 1080), place("A", 5000, 0, 1920, 1080)];
    let listed = list(&layout, &BTreeMap::new());
    assert_eq!(numbers(&listed), connected(&[(1, "A")]));
    assert_eq!(listed[0].place.as_ref().map(|place| place.left), Some(0));
    assert_eq!(listed[0].place, Some(layout[0].clone()));
}

#[test]
fn a_display_directly_above_the_main_display_comes_after_it() {
    use yaw_core::displays::list;

    // B touches the origin only with its bottom edge, as Windows reports a display stacked above the
    // main one: A holds the origin.
    let listed = list(
        &[place("A", 0, 0, 1920, 1080), place("B", 0, -1080, 1920, 1080)],
        &BTreeMap::new(),
    );
    assert_eq!(numbers(&listed), connected(&[(1, "A"), (2, "B")]));
}
