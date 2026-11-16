#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Windows' WebP decoder (DESIGN.md §4.3, §6.3, §6.6): its three states in the snapshot's
//! capabilities, the two problems for WebP pictures left out while it doesn't work (their texts,
//! place and check; no button), which state picks which problem, how the two replace each other
//! without a new notification, and their views on the wire.
//!
//! The new API is imported inside each test, so that this file stands alone. Expected texts are
//! literals written here, not values from the module. All data is synthetic: display key "A"; no
//! files, no desktop.

use std::num::NonZeroU32;

use serde_json::{Value, json};
use yaw_core::appearance::Theme;
use yaw_core::interfaces::FailureKind;
use yaw_core::problems::BackgroundSetting;
use yaw_core::state::DisplayKey;

fn light() -> BackgroundSetting {
    BackgroundSetting::shared(Theme::Light)
}

fn dark() -> BackgroundSetting {
    BackgroundSetting::shared(Theme::Dark)
}

/// The display-specific background setting of `theme` on display `key`.
fn on(theme: Theme, key: &str) -> BackgroundSetting {
    BackgroundSetting {
        theme,
        display: Some(DisplayKey(key.to_owned())),
    }
}

fn n(count: u32) -> NonZeroU32 {
    NonZeroU32::new(count).unwrap()
}

const MISSING_1: &str =
    "1 WebP picture needs Windows' WebP decoder. Install WebP Image Extensions from the Microsoft Store.";
const MISSING_3: &str =
    "3 WebP pictures need Windows' WebP decoder. Install WebP Image Extensions from the Microsoft Store.";
const FAILS_1: &str = "1 WebP picture can't be shown because Windows' WebP decoder doesn't start. Update or reinstall WebP Image Extensions from the Microsoft Store.";
const FAILS_3: &str = "3 WebP pictures can't be shown because Windows' WebP decoder doesn't start. Update or reinstall WebP Image Extensions from the Microsoft Store.";

#[test]
fn webp_problems_have_their_texts_place_check_and_action() {
    use yaw_core::problems::{Check, Problem, Setting};

    for at in [light(), dark(), on(Theme::Light, "A")] {
        let rows = [
            (Problem::WebpDecoderMissing(at.clone(), n(1)), MISSING_1),
            (Problem::WebpDecoderMissing(at.clone(), n(3)), MISSING_3),
            (Problem::WebpDecoderFailsToStart(at.clone(), n(1)), FAILS_1),
            (Problem::WebpDecoderFailsToStart(at.clone(), n(3)), FAILS_3),
        ];
        for (problem, text) in rows {
            assert_eq!(problem.text(), text, "text of {problem:?}");
            assert_eq!(problem.check(), Check::Webp(at.clone()), "check of {problem:?}");
            assert_eq!(
                problem.setting(),
                Setting::Background(at.clone()),
                "setting of {problem:?}"
            );
            assert_eq!(problem.action(), None, "action of {problem:?}");
        }
    }
}

#[test]
fn webp_decoder_state_picks_the_problem() {
    use yaw_core::interfaces::WebpDecoder;
    use yaw_core::problems::Problem;

    for at in [light(), dark(), on(Theme::Light, "A")] {
        for count in [n(1), n(3)] {
            assert_eq!(Problem::webp_decoder(at.clone(), WebpDecoder::Works, count), None);
            assert_eq!(
                Problem::webp_decoder(at.clone(), WebpDecoder::Missing, count),
                Some(Problem::WebpDecoderMissing(at.clone(), count))
            );
            assert_eq!(
                Problem::webp_decoder(at.clone(), WebpDecoder::FailsToStart, count),
                Some(Problem::WebpDecoderFailsToStart(at.clone(), count))
            );
        }
    }
}

#[test]
fn missing_and_failing_replace_each_other_without_a_new_notification() {
    use yaw_core::problems::{Check, Problem, Problems};

    let mut problems = Problems::default();
    problems.record(Problem::WebpDecoderMissing(light(), n(2)), FailureKind::Lasting);
    assert_eq!(
        problems.take_notifications(false),
        vec![Problem::WebpDecoderMissing(light(), n(2))]
    );

    problems.record(
        Problem::WebpDecoderFailsToStart(light(), n(2)),
        FailureKind::Lasting,
    );
    assert_eq!(
        problems.current().cloned().collect::<Vec<_>>(),
        vec![Problem::WebpDecoderFailsToStart(light(), n(2))]
    );
    assert_eq!(problems.take_notifications(false), Vec::<Problem>::new());

    problems.record(Problem::WebpDecoderMissing(light(), n(1)), FailureKind::Lasting);
    assert_eq!(
        problems.current().cloned().collect::<Vec<_>>(),
        vec![Problem::WebpDecoderMissing(light(), n(1))]
    );
    assert_eq!(problems.take_notifications(false), Vec::<Problem>::new());

    problems.clear(&Check::Webp(light()));
    assert_eq!(problems.current().count(), 0);
    assert_eq!(problems.take_notifications(false), Vec::<Problem>::new());
}

#[test]
fn webp_problem_views_and_action_on_the_wire() {
    use yaw_core::contract::{ProblemKind, ProblemPlace, ProblemView};
    use yaw_core::problems::Problem;

    let cases = [
        (
            Problem::WebpDecoderMissing(light(), n(2)),
            ProblemKind::WebpDecoderMissing,
            "webpDecoderMissing",
            "2 WebP pictures need Windows' WebP decoder. Install WebP Image Extensions from the Microsoft Store.",
        ),
        (
            Problem::WebpDecoderFailsToStart(light(), n(2)),
            ProblemKind::WebpDecoderFailsToStart,
            "webpDecoderFailsToStart",
            "2 WebP pictures can't be shown because Windows' WebP decoder doesn't start. Update or reinstall WebP Image Extensions from the Microsoft Store.",
        ),
    ];
    for (problem, kind, wire_kind, text) in cases {
        let view = ProblemView::from(&problem);
        assert_eq!(
            view,
            ProblemView {
                kind,
                text: text.to_string(),
                at: ProblemPlace::Background {
                    theme: Theme::Light,
                    display: None,
                },
                action: None,
            },
            "{problem:?}"
        );
        let wire = serde_json::to_value(&view).unwrap();
        assert_eq!(wire["kind"], json!(wire_kind), "{problem:?}");
        assert_eq!(wire["text"], json!(text), "{problem:?}");
        assert_eq!(wire["action"], Value::Null, "{problem:?}");
    }
}

#[test]
fn capabilities_carry_the_webp_decoder_state() {
    use yaw_core::engine::Capabilities;
    use yaw_core::interfaces::WebpDecoder;

    assert_eq!(WebpDecoder::default(), WebpDecoder::Works);
    assert_eq!(
        Capabilities::default(),
        Capabilities {
            hdr: false,
            webp: WebpDecoder::Works,
        }
    );
    for (state, wire) in [
        (WebpDecoder::Works, "works"),
        (WebpDecoder::Missing, "missing"),
        (WebpDecoder::FailsToStart, "failsToStart"),
    ] {
        assert_eq!(serde_json::to_value(state).unwrap(), json!(wire), "{state:?}");
    }
    assert_eq!(
        serde_json::to_value(Capabilities {
            hdr: true,
            webp: WebpDecoder::FailsToStart,
        })
        .unwrap(),
        json!({ "hdr": true, "webp": "failsToStart" })
    );
}
