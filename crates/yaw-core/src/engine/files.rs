//! File reconciliation and semantic persistence baselines.

use super::*;
use crate::config::LoadOutcome;
use crate::interfaces::{Failure, FailureKind, StoreFile};

#[derive(Default)]
pub(super) struct Files {
    pub(super) failure: Option<FailureKind>,
    stamp: Option<Option<Timestamp>>,
    pub(super) config_read: bool,
    state_read: bool,
    first_run: bool,
    config_saved: Option<Config>,
    state_saved: Option<State>,
    acknowledgement: Option<Vec<u8>>,
    pending_aside: bool,
    same_stamp: bool,
    aside_attempted: bool,
}

impl Files {
    fn failed(&mut self, kind: FailureKind) {
        if self.failure != Some(FailureKind::Lasting) {
            self.failure = Some(kind);
        }
    }

    fn observe<V>(&mut self, result: Result<V, Failure>) -> Result<V, Failure> {
        if let Err(error) = &result {
            self.failed(error.kind);
        }
        result
    }
}

impl<T: SystemTheme, W: Wallpaper + DisplayNames, F: PictureFolder + Drawing, S: Store, R: Random>
    Engine<T, W, F, S, R>
{
    pub(super) fn read_files(&mut self) -> bool {
        self.files.same_stamp = false;
        self.files.aside_attempted = false;
        if let Ok(stamp) = self
            .files
            .observe(self.platform.store.modified(StoreFile::Config))
        {
            self.files.same_stamp = self.files.stamp == Some(stamp);
            if !self.files.same_stamp || self.files.acknowledgement.is_some() {
                if !self.files.same_stamp {
                    self.files.pending_aside = false;
                }
                if let Ok(bytes) = self.files.observe(self.platform.store.read(StoreFile::Config)) {
                    self.files.stamp = Some(stamp);
                    let own = self
                        .files
                        .acknowledgement
                        .take()
                        .is_some_and(|own| bytes.as_ref() == Some(&own));
                    if !own {
                        let initial = !self.files.config_read;
                        let loaded = Config::load(bytes.as_deref());
                        if initial {
                            self.files.first_run = loaded.outcome == LoadOutcome::FirstRun;
                        }
                        self.problems.config_loaded(&loaded);
                        self.files.config_saved =
                            (loaded.outcome == LoadOutcome::Loaded).then(|| loaded.config.clone());
                        self.replace_config(loaded.config);
                        if matches!(loaded.outcome, LoadOutcome::SetAside(_)) {
                            self.files.pending_aside = true;
                            self.set_aside();
                        }
                    }
                    self.files.config_read = true;
                }
            }
        }
        if self.files.config_read
            && !self.files.state_read
            && let Ok(bytes) = self.files.observe(self.platform.store.read(StoreFile::State))
        {
            let loaded = State::load(bytes.as_deref());
            self.files.state_saved = loaded.notice.is_none().then(|| loaded.state.clone());
            if loaded.notice.is_some() && !self.files.first_run {
                self.problems.record(Problem::StateReset, FailureKind::Lasting);
            }
            self.state = loaded.state;
            if self.state.own_background.is_none() {
                self.state.last_applied.unfinished.clear();
            }
            for display in &self.state.last_applied.unfinished {
                self.state.last_applied.backgrounds.remove(display);
            }
            // A marker belongs to a finished "Don't change" display or to a pending one that shows its fallback
            // (DESIGN.md §5.4).
            self.state.last_applied.own_missing.retain(|display, _| {
                self.state.last_applied.backgrounds.get(display)
                    == Some(&crate::state::AppliedBackground::Own)
                    || self.state.last_applied.unfinished.contains(display)
            });
            self.files.state_read = true;
        }
        self.files.config_read && self.files.state_read
    }

    fn set_aside(&mut self) {
        self.files.aside_attempted = true;
        if self.files.observe(self.platform.store.set_aside_config()).is_ok() {
            self.files.pending_aside = false;
            self.files.stamp = Some(None);
            self.files.acknowledgement = None;
        }
    }

    pub(super) fn save_config(&mut self) {
        if self.files.config_saved.as_ref() == Some(&self.config) {
            return;
        }
        if self.files.pending_aside {
            if self.files.same_stamp && !self.files.aside_attempted {
                self.set_aside();
            }
            if self.files.pending_aside {
                return;
            }
        }
        let Ok(json) = self.config.to_json() else {
            self.files.failed(FailureKind::Lasting);
            return;
        };
        if self
            .files
            .observe(self.platform.store.write(StoreFile::Config, json.as_bytes()))
            .is_err()
        {
            return;
        }
        self.files.config_saved = Some(self.config.clone());
        match self
            .files
            .observe(self.platform.store.modified(StoreFile::Config))
        {
            Ok(stamp) => {
                self.files.stamp = Some(stamp);
                self.files.acknowledgement = None;
            }
            Err(_) => self.files.acknowledgement = Some(json.into_bytes()),
        }
        let values: Vec<_> = self
            .problems
            .current()
            .map(Problem::check)
            .filter(|v| matches!(v, Check::ConfigValue(_)))
            .collect();
        for check in values {
            self.problems.clear(&check);
        }
    }

    pub(super) fn save_state(&mut self) -> bool {
        if self.files.state_saved.as_ref() == Some(&self.state) {
            return true;
        }
        let Ok(json) = self.state.to_json() else {
            self.files.failed(FailureKind::Lasting);
            return false;
        };
        if self
            .files
            .observe(self.platform.store.write(StoreFile::State, json.as_bytes()))
            .is_err()
        {
            return false;
        }
        self.files.state_saved = Some(self.state.clone());
        true
    }

    pub(super) fn publish_storage(&mut self) {
        if let Some(kind) = self.files.failure {
            self.problems.record(Problem::FilesNotAccessible, kind);
        } else if self.files.config_read
            && self.files.state_read
            && !self.files.pending_aside
            && self.files.config_saved.as_ref() == Some(&self.config)
            && self.files.state_saved.as_ref() == Some(&self.state)
        {
            self.problems.clear(&Check::Storage);
        }
    }
}
