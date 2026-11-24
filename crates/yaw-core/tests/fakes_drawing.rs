#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! The fake drawing of `FakePictureFolder` (DESIGN.md §4.1, §5.3): each display has two synthetic
//! drawn files used in turn, every draw is logged, an output failure is scripted like any other
//! operation and a source failure per picture. Nothing is written anywhere; paths are placeholders.

use std::path::{Path, PathBuf};

use yaw_core::appearance::{Color, Fit};
use yaw_core::fakes::{Call, CallLog, DRAWN_FOLDER, FakePictureFolder, Op, drawn_path};
use yaw_core::interfaces::{DrawFailure, Drawing, Drawn, Failure, FailureCause};
use yaw_core::state::DisplayKey;

const RED: Color = Color::rgb(0xFF, 0, 0);
const P: &str = "C:/Users/you/Pictures/Single/sun.jpg";
const Q: &str = "C:/Users/you/Pictures/Single/moon.jpg";
const U: &str = "C:/Users/you/Own/mine.jpg";

fn a() -> DisplayKey {
    DisplayKey("A".to_string())
}

fn path(text: &str) -> PathBuf {
    PathBuf::from(text)
}

fn picture(text: &str) -> Drawn {
    Drawn::Picture {
        path: path(text),
        fit: Fit::Fit,
        fill: RED,
    }
}

fn draw_call(display: &DisplayKey, drawing: &Drawn, shown: Option<&Path>) -> Call {
    Call::Draw {
        display: display.clone(),
        drawing: drawing.clone(),
        shown: shown.map(Path::to_path_buf),
    }
}

#[test]
fn draws_into_two_slots_in_turn() {
    let log = CallLog::new();
    let mut fake = FakePictureFolder::new(&log);
    let first = drawn_path(&a(), false);
    let second = drawn_path(&a(), true);
    let color = Drawn::Color(RED);
    assert_eq!(first, path("C:/Users/you/AppData/Local/Yaw/Rendered/A-a.png"));
    assert_eq!(fake.draw(&a(), &color, None), Ok(first.clone()));
    assert_eq!(fake.draw(&a(), &color, Some(&first)), Ok(second.clone()));
    assert_eq!(fake.draw(&a(), &color, Some(&second)), Ok(first.clone()));
    assert_eq!(fake.draw(&a(), &color, Some(&path(U))), Ok(first.clone()));
    assert_eq!(
        log.calls(),
        vec![
            draw_call(&a(), &color, None),
            draw_call(&a(), &color, Some(&first)),
            draw_call(&a(), &color, Some(&second)),
            draw_call(&a(), &color, Some(&path(U))),
        ]
    );
}

#[test]
fn scripted_output_failure_is_logged() {
    let log = CallLog::new();
    let mut fake = FakePictureFolder::new(&log);
    let failure = Failure::lasting(FailureCause::Other);
    log.fail_next(Op::Draw, failure);
    let color = Drawn::Color(RED);
    assert_eq!(fake.draw(&a(), &color, None), Err(DrawFailure::Output(failure)));
    assert_eq!(log.calls(), vec![draw_call(&a(), &color, None)]);
    assert_eq!(fake.draw(&a(), &color, None), Ok(drawn_path(&a(), false)));
}

#[test]
fn scripted_picture_failures_are_per_source() {
    let log = CallLog::new();
    let mut fake = FakePictureFolder::new(&log);
    let short = Failure::short_lived(FailureCause::Other);
    let lasting = Failure::lasting(FailureCause::NotFound);
    fake.fail_draw_picture(&path(P), short);
    fake.fail_draw_picture(&path(P), lasting);
    let slot = drawn_path(&a(), false);
    assert_eq!(fake.draw(&a(), &picture(Q), None), Ok(slot.clone()));
    assert_eq!(
        fake.draw(&a(), &Drawn::Color(RED), None),
        Ok(slot.clone()),
        "colors are never affected"
    );
    assert_eq!(
        fake.draw(&a(), &picture(P), None),
        Err(DrawFailure::Picture(short))
    );
    assert_eq!(
        fake.draw(&a(), &Drawn::Color(RED), None),
        Ok(slot.clone()),
        "colors are never affected"
    );
    assert_eq!(
        fake.draw(&a(), &picture(P), None),
        Err(DrawFailure::Picture(lasting))
    );
    assert_eq!(fake.draw(&a(), &picture(P), None), Ok(slot));
    assert_eq!(
        log.calls(),
        vec![
            draw_call(&a(), &picture(Q), None),
            draw_call(&a(), &Drawn::Color(RED), None),
            draw_call(&a(), &picture(P), None),
            draw_call(&a(), &Drawn::Color(RED), None),
            draw_call(&a(), &picture(P), None),
            draw_call(&a(), &picture(P), None),
        ]
    );
}

#[test]
fn recognises_its_drawn_files_without_a_call() {
    let log = CallLog::new();
    let fake = FakePictureFolder::new(&log);
    assert!(fake.is_drawn(&drawn_path(&a(), false)));
    assert!(fake.is_drawn(&drawn_path(&a(), true)));
    assert!(!fake.is_drawn(&path(U)));
    assert!(!fake.is_drawn(&Path::new(DRAWN_FOLDER).join("sub").join("x.png")));
    assert_eq!(log.calls(), Vec::<Call>::new());
}

#[test]
fn draw_call_has_its_op() {
    let call = Call::Draw {
        display: a(),
        drawing: Drawn::Color(RED),
        shown: None,
    };
    assert_eq!(call.op(), Op::Draw);
}
