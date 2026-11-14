#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Windows' own rotation in the saved background (DESIGN.md §5.4, §7): a slideshow of one item
//! (normally a folder) keeps its old form, and a slideshow of pictures chosen one by one is saved,
//! loaded and restored with every picture in Windows' order.
//!
//! The API under test is imported inside each test and helper, so that this file stands alone.
//! All data is synthetic: paths use the `C:\Users\you\...` placeholder and display keys are made up.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The canonical version-1 file (a synthetic sample, not real state).
const SAMPLE: &str = include_str!("samples/state-v1.json");

fn key(name: &str) -> yaw_core::state::DisplayKey {
    yaw_core::state::DisplayKey(name.to_owned())
}

fn pic(name: &str) -> PathBuf {
    PathBuf::from(format!(r"C:\Users\you\Pictures\{name}.jpg"))
}

/// A saved background on `d1` (o1) and `d2` (o2) with the given rotation.
fn saved(rotation: Option<yaw_core::state::WindowsRotation>) -> yaw_core::state::OwnBackground {
    yaw_core::state::OwnBackground {
        pictures: BTreeMap::from([(key("d1"), Some(pic("o1"))), (key("d2"), Some(pic("o2")))]),
        fit: yaw_core::appearance::Fit::Center,
        color: yaw_core::appearance::Color::rgb(0x11, 0x22, 0x33),
        rotation,
    }
}

/// A state whose only content is the saved background `own`.
fn state_with(own: yaw_core::state::OwnBackground) -> yaw_core::state::State {
    yaw_core::state::State {
        own_background: Some(own),
        ..yaw_core::state::State::default()
    }
}

#[test]
fn old_slideshow_rotation_loads_unchanged() {
    use yaw_core::state::{State, WindowsRotation};

    // A version-1 file written before chosen pictures existed: the slideshow of one folder.
    let mut value: serde_json::Value = serde_json::from_str(SAMPLE).unwrap();
    *value.pointer_mut("/ownBackground/rotation").unwrap() = serde_json::json!({
        "kind": "slideshow",
        "folder": "C:\\Users\\you\\Pictures\\Rotation",
        "intervalMs": 600000,
        "shuffle": true
    });
    let loaded = State::load(Some(&serde_json::to_vec(&value).unwrap()));
    assert_eq!(loaded.notice, None);
    let own = loaded.state.own_background.clone().unwrap();
    assert_eq!(
        own.rotation,
        Some(WindowsRotation::Slideshow {
            folder: PathBuf::from(r"C:\Users\you\Pictures\Rotation"),
            interval_ms: 600_000,
            shuffle: true,
        })
    );
    // Written again, the rotation keeps exactly its old form.
    let written: serde_json::Value = serde_json::from_str(&loaded.state.to_json().unwrap()).unwrap();
    assert_eq!(
        written.pointer("/ownBackground/rotation"),
        value.pointer("/ownBackground/rotation")
    );

    // The committed sample loads as before, and writes back to the same JSON.
    let sample = State::load(Some(SAMPLE.as_bytes()));
    assert_eq!(sample.notice, None);
    assert_eq!(sample.state.own_background.as_ref().unwrap().rotation, None);
    let rewritten: serde_json::Value = serde_json::from_str(&sample.state.to_json().unwrap()).unwrap();
    let original: serde_json::Value = serde_json::from_str(SAMPLE).unwrap();
    assert_eq!(rewritten, original);
}

#[test]
fn chosen_pictures_rotation_round_trips() {
    use yaw_core::state::{State, WindowsRotation};

    let rotation = WindowsRotation::Pictures {
        pictures: vec![pic("c"), pic("a"), pic("b")],
        interval_ms: 1_800_000,
        shuffle: false,
    };
    let state = state_with(saved(Some(rotation.clone())));

    let text = state.to_json().unwrap();
    let value: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(
        value.pointer("/ownBackground/rotation"),
        Some(&serde_json::json!({
            "kind": "pictures",
            "pictures": [
                "C:\\Users\\you\\Pictures\\c.jpg",
                "C:\\Users\\you\\Pictures\\a.jpg",
                "C:\\Users\\you\\Pictures\\b.jpg"
            ],
            "intervalMs": 1800000,
            "shuffle": false
        }))
    );

    let loaded = State::load(Some(text.as_bytes()));
    assert_eq!(loaded.notice, None, "{text}");
    assert_eq!(loaded.state, state);
    assert_eq!(
        loaded.state.own_background.unwrap().rotation,
        Some(rotation),
        "the pictures keep Windows' order and the options stay exact"
    );
}

#[test]
fn restore_keeps_a_chosen_pictures_rotation() {
    use yaw_core::appearance::{Color, Fit};
    use yaw_core::own_background::{Restore, Takeover, take_over};
    use yaw_core::state::{AppliedBackground, OwnBackground, WindowsRotation};

    let rotation = WindowsRotation::Pictures {
        pictures: vec![pic("c"), pic("a"), pic("b")],
        interval_ms: 1_800_000,
        shuffle: true,
    };
    let s = saved(Some(rotation.clone()));
    // Both displays show YAW's picture A, so the saved background stays as it is.
    let yaw = AppliedBackground::Picture {
        path: pic("A"),
        fit: Fit::Fill,
        fill: Color::BLACK,
    };
    let last = BTreeMap::from([(key("d1"), yaw.clone()), (key("d2"), yaw)]);
    let screen = OwnBackground {
        pictures: BTreeMap::from([(key("d1"), Some(pic("A"))), (key("d2"), Some(pic("A")))]),
        fit: Fit::Stretch,
        color: Color::rgb(0x99, 0x88, 0x77),
        rotation: None,
    };
    let changes = BTreeMap::from([
        (key("d1"), AppliedBackground::Own),
        (key("d2"), AppliedBackground::Own),
    ]);

    // Every picture exists: the saved background comes back with the chosen pictures restarted.
    let takeover = take_over(&changes, &screen, &last, Some(&s), |_: &Path| true);
    assert_eq!(
        takeover,
        Takeover {
            snapshot: Some(s.clone()),
            restore: Some(Restore {
                background: s.clone(),
                missing: BTreeMap::new(),
            }),
        }
    );

    // A missing picture: no display shows a picture, the rotation still restarts, and Windows'
    // slideshow leaves no missing-picture entry.
    let takeover = take_over(&changes, &screen, &last, Some(&s), |path: &Path| {
        path != pic("o1")
    });
    assert_eq!(
        takeover,
        Takeover {
            snapshot: Some(s.clone()),
            restore: Some(Restore {
                background: OwnBackground {
                    pictures: BTreeMap::from([(key("d1"), None), (key("d2"), None)]),
                    rotation: Some(rotation),
                    ..s
                },
                missing: BTreeMap::new(),
            }),
        }
    );
}
