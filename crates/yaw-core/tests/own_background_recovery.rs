#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! Connected-display recovery of missing own pictures (DESIGN.md section 5.4).

mod engine_support;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use engine_support::*;
use yaw_core::appearance::Theme;
use yaw_core::state::{AppliedBackground, LastApplied, OwnBackground, OwnFallback};

#[test]
fn disconnected_fallback_does_not_hold_back_recovery() {
    use yaw_core::own_background::{GroupInput, GroupStep, Recovery, recover_group};
    let screen = OwnBackground {
        pictures: BTreeMap::from([(a(), None)]),
        fit: ORIG_FIT,
        color: ORIG_COLOR,
        rotation: None,
    };
    let saved = OwnBackground {
        pictures: BTreeMap::from([(a(), Some(path(U))), (b(), Some(path(U2)))]),
        fit: ORIG_FIT,
        color: ORIG_COLOR,
        rotation: None,
    };
    let last = LastApplied {
        theme: Some(Theme::Light),
        backgrounds: BTreeMap::from([(a(), AppliedBackground::Own), (b(), AppliedBackground::Own)]),
        unfinished: BTreeSet::new(),
        own_missing: BTreeMap::from([
            (
                a(),
                OwnFallback {
                    picture: path(U),
                    color: ORIG_COLOR,
                },
            ),
            (
                b(),
                OwnFallback {
                    picture: path(U2),
                    color: ORIG_COLOR,
                },
            ),
        ]),
    };
    let changes = BTreeMap::new();
    let input = GroupInput {
        changes: &changes,
        screen: &screen,
        last_applied: &last,
        saved: Some(&saved),
    };
    let missing = path(U2);
    let recovery = recover_group(input, |p: &Path| p != missing.as_path());
    assert_eq!(
        recovery,
        Recovery::Apply(GroupStep {
            affected: BTreeMap::from([(a(), Some(path(U)))]),
            fit: None,
            color: None,
            rotation: None,
            fallbacks: BTreeMap::new(),
        })
    );
}
