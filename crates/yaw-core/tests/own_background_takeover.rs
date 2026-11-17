#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! Fixed takeover cases for the own-background capture and group rules (DESIGN.md section 5.4),
//! so that these rules are checked without depending on a property test's random cases.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use yaw_core::appearance::{Color, Fit};
use yaw_core::own_background::{Restore, Takeover};
use yaw_core::state::{AppliedBackground, DisplayKey, OwnBackground};

const A: &str = "C:/Users/you/Pictures/A.jpg";

fn key(name: &str) -> DisplayKey {
    DisplayKey(name.to_owned())
}

/// A background with Fill and no rotation; `pictures` by display name.
fn desktop(pictures: &[(&str, Option<&str>)], color: Color) -> OwnBackground {
    OwnBackground {
        pictures: pictures
            .iter()
            .map(|(d, p)| (key(d), p.map(PathBuf::from)))
            .collect(),
        fit: Fit::Fill,
        color,
        rotation: None,
    }
}

#[test]
fn untouched_display_is_not_taken_for_a_user_change() {
    use yaw_core::own_background::take_over;
    // d1 enters "Don't change"; YAW never changed d2. Both readings are the user's and are captured,
    // and d1 is restored from them.
    let changes = BTreeMap::from([(key("d1"), AppliedBackground::Own)]);
    let screen = desktop(&[("d1", None), ("d2", None)], Color::BLACK);
    let last = BTreeMap::new();
    let saved = desktop(&[("d1", Some(A))], Color::BLACK);
    let result = take_over(&changes, &screen, &last, Some(&saved), |_: &Path| true);
    assert_eq!(
        result,
        Takeover {
            snapshot: Some(desktop(&[("d1", None), ("d2", None)], Color::BLACK)),
            restore: Some(Restore {
                background: desktop(&[("d1", None)], Color::BLACK),
                missing: BTreeMap::new(),
            }),
        }
    );
}

#[test]
fn display_leaving_own_does_not_join_the_group() {
    use yaw_core::own_background::take_over;
    // d1 leaves "Don't change" for a picture while d2 enters it. d1 is not in d2's group, so the
    // white the user set while d1 showed their background is captured, not a reason to defer d2.
    let changes = BTreeMap::from([
        (
            key("d1"),
            AppliedBackground::Picture {
                path: PathBuf::from(A),
                fit: Fit::Fill,
                fill: Color::BLACK,
            },
        ),
        (key("d2"), AppliedBackground::Own),
    ]);
    let screen = desktop(&[("d1", None)], Color::WHITE);
    let last = BTreeMap::from([(key("d1"), AppliedBackground::Own)]);
    let saved = desktop(&[], Color::BLACK);
    let result = take_over(&changes, &screen, &last, Some(&saved), |_: &Path| true);
    assert_eq!(
        result,
        Takeover {
            snapshot: Some(desktop(&[("d1", None)], Color::WHITE)),
            restore: Some(Restore {
                background: desktop(&[("d2", None)], Color::WHITE),
                missing: BTreeMap::new(),
            }),
        }
    );
}
