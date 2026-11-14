//! Pure rolling panic-count policy used by the shell's unwind boundary.

use jiff::{SignedDuration, Timestamp};

/// Stop after this many retained panics.
pub const PANIC_LIMIT: usize = 3;
/// Exactly this old no longer counts; future events still count after a clock rollback.
pub const PANIC_WINDOW: SignedDuration = SignedDuration::from_mins(10);
/// Tray text when rebuilding is no longer safe.
pub const STOPPED_TEXT: &str = "YAW stopped because of an internal error";

/// Whether the shell should rebuild or stop changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Rebuild from persisted state.
    Recover,
    /// Stop changes until restarted.
    Stop,
}

/// Retained panic instants, supplied by the shell rather than a core clock.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Panics {
    recent: Vec<Timestamp>,
}

impl Panics {
    /// Add a panic and decide whether the threshold has been reached.
    pub fn record(&mut self, now: Timestamp) -> Verdict {
        self.recent.retain(|at| now.duration_since(*at) < PANIC_WINDOW);
        self.recent.push(now);
        if self.recent.len() >= PANIC_LIMIT {
            Verdict::Stop
        } else {
            Verdict::Recover
        }
    }
}
