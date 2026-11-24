//! YAW's core: the configuration model, the rules (schedule, slideshows, manual control), the engine
//! and the interfaces (traits) the platform layer implements.
//!
//! The core does no I/O and makes no OS calls. It never reads the clock and has no randomness or
//! threads of its own: the shell passes in "now" and a random generator. This keeps every rule
//! testable on any OS against fake implementations (DESIGN.md §4.1). The boundary is enforced by a
//! dependency allowlist and by `clippy.toml` next to this crate's manifest.

#![forbid(unsafe_code)]

pub mod appearance;
pub mod config;
pub mod contract;
pub mod displays;
pub mod drawing;
pub mod engine;
#[cfg(feature = "testing")]
pub mod fakes;
pub mod interfaces;
pub mod manual_control;
pub mod native;
pub mod own_background;
pub mod problems;
pub mod recovery;
pub mod schedule;
pub mod slideshow;
pub mod state;
pub mod thumbnails;
