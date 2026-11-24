#![allow(dead_code)]
//! Drawn-file helpers for the drawing tests (DESIGN.md §5.3). Uses the new API at module level.

use std::path::{Path, PathBuf};

use yaw_core::appearance::{Color, Fit};
use yaw_core::fakes::{Call, drawn_path};
use yaw_core::interfaces::Drawn;
use yaw_core::state::DisplayKey;

/// The fake's first drawn file of `display`.
pub fn slot_a(display: &DisplayKey) -> PathBuf {
    drawn_path(display, false)
}

/// The fake's second drawn file of `display`.
pub fn slot_b(display: &DisplayKey) -> PathBuf {
    drawn_path(display, true)
}

/// Every Draw call, oldest first.
pub fn draws(calls: &[Call]) -> Vec<Call> {
    calls
        .iter()
        .filter(|call| matches!(call, Call::Draw { .. }))
        .cloned()
        .collect()
}

pub fn draw(display: &DisplayKey, drawing: Drawn, shown: Option<&Path>) -> Call {
    Call::Draw {
        display: display.clone(),
        drawing,
        shown: shown.map(Path::to_path_buf),
    }
}

pub fn drawn_picture(picture: &Path, fit: Fit, fill: Color) -> Drawn {
    Drawn::Picture {
        path: picture.to_path_buf(),
        fit,
        fill,
    }
}

pub fn drawn_color(value: Color) -> Drawn {
    Drawn::Color(value)
}
