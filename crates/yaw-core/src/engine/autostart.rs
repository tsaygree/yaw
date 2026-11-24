//! Start with Windows: the engine keeps the per-user entry in step with `startWithWindows` (DESIGN.md §4.4).

use super::*;

impl<T: SystemTheme, W: Wallpaper + DisplayNames, F: PictureFolder + Drawing, S: Store, R: Random>
    Engine<T, W, F, S, R>
{
    /// Set or remove the entry when the setting differs from what this run last set successfully.
    /// A success clears the problem; a failure records it and forgets the value, so the next message retries.
    pub(super) fn apply_autostart(&mut self) {
        let on = self.config.start_with_windows;
        if self.autostart_set == Some(on) {
            return;
        }
        match self.platform.autostart.set(on) {
            Ok(()) => {
                self.autostart_set = Some(on);
                self.problems.clear(&Check::StartWithWindows);
            }
            Err(failure) => {
                self.autostart_set = None;
                self.problems
                    .record(Problem::StartWithWindowsFailed, failure.kind);
            }
        }
    }
}
