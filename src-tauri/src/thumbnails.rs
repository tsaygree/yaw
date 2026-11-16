//! Bounded preview workers. Reports own demand; refresh only opens the current window lifetime.
use crate::bridge::SETTINGS;
use crate::native::Native;
use std::sync::{Arc, Mutex, MutexGuard};
use tauri::{AppHandle, Emitter, Manager, Runtime};
use yaw_core::contract::Snapshot;
use yaw_core::thumbnails::{self, Preview};

#[derive(Clone)]
struct Job {
    ticket: u64,
    preview: Preview,
}
#[derive(Default)]
struct Slot {
    current: Option<u64>,
    pending: Option<Job>,
    running: bool,
}
struct State {
    demand: [Option<Preview>; 2],
    window: u64,
    refreshed: bool,
    next_ticket: u64,
    disabled: bool,
    slots: [Slot; 2],
}
impl Default for State {
    fn default() -> Self {
        Self {
            demand: [None, None],
            window: 1,
            refreshed: false,
            next_ticket: 1,
            disabled: false,
            slots: Default::default(),
        }
    }
}
/// Managed preview state: demand from reports, window lifetime, tickets and per-theme workers.
#[derive(Default)]
pub struct Thumbnails(Mutex<State>);
fn lock(state: &Thumbnails) -> MutexGuard<'_, State> {
    state.0.lock().unwrap_or_else(|poison| poison.into_inner())
}
impl State {
    fn invalidate(&mut self) {
        self.refreshed = false;
        for slot in &mut self.slots {
            slot.current = None;
            slot.pending = None;
        }
    }
    fn disable(&mut self) {
        self.disabled = true;
        self.invalidate();
    }
    fn schedule(&mut self, index: usize, preview: Option<Preview>) {
        if self.disabled {
            return;
        }
        let job = if let Some(preview) = preview {
            let ticket = self.next_ticket;
            let Some(next) = ticket.checked_add(1) else {
                self.disable();
                return;
            };
            self.next_ticket = next;
            Some(Job { ticket, preview })
        } else {
            None
        };
        if let Some(slot) = self.slots.get_mut(index) {
            slot.current = job.as_ref().map(|job| job.ticket);
            slot.pending = job;
        }
    }
    fn current(&self, index: usize, ticket: u64) -> bool {
        !self.disabled
            && self.refreshed
            && self
                .slots
                .get(index)
                .is_some_and(|slot| slot.current == Some(ticket))
    }
}
/// The current window lifetime, captured when a `getSnapshot` is submitted; 0 is never valid.
pub fn window_id<R: Runtime>(app: &AppHandle<R>) -> u64 {
    app.try_state::<Thumbnails>().map_or(0, |state| {
        let state = lock(&state);
        if state.disabled { 0 } else { state.window }
    })
}
/// Take a reported snapshot's preview demand; changed demand is rescanned once refreshed.
pub fn follow<R: Runtime>(app: &AppHandle<R>, snapshot: &Snapshot) {
    let Some(managed) = app.try_state::<Thumbnails>() else {
        return;
    };
    {
        let mut state = lock(&managed);
        let demand = thumbnails::wanted(snapshot);
        for (index, preview) in demand.iter().enumerate() {
            let changed = state.demand.get(index) != Some(preview);
            if let Some(old) = state.demand.get_mut(index) {
                *old = preview.clone();
            }
            if changed && state.refreshed {
                state.schedule(index, preview.clone());
            }
        }
    }
    start(app);
}
/// After a `getSnapshot` reply: scan the current demand, if `id` is still the open window's lifetime.
pub fn refresh<R: Runtime>(app: &AppHandle<R>, id: u64) {
    let Some(managed) = app.try_state::<Thumbnails>() else {
        return;
    };
    {
        let mut state = lock(&managed);
        if state.disabled || id == 0 || id != state.window || !crate::bridge::is_open(app) {
            return;
        }
        state.refreshed = true;
        for (index, preview) in state.demand.clone().into_iter().enumerate() {
            state.schedule(index, preview);
        }
    }
    start(app);
}
/// The settings window was destroyed: end its lifetime and every job's right to publish.
pub fn closed<R: Runtime>(app: &AppHandle<R>) {
    let Some(managed) = app.try_state::<Thumbnails>() else {
        return;
    };
    let mut state = lock(&managed);
    state.invalidate();
    if let Some(next) = state.window.checked_add(1) {
        state.window = next;
    } else {
        state.disable();
    }
}
/// The engine stopped: like [`closed`], and forget the demand.
pub fn stop<R: Runtime>(app: &AppHandle<R>) {
    closed(app);
    if let Some(managed) = app.try_state::<Thumbnails>() {
        lock(&managed).demand = [None, None];
    }
}
fn start<R: Runtime>(app: &AppHandle<R>) {
    let Some(native) = app
        .try_state::<Arc<dyn Native>>()
        .map(|state| state.inner().clone())
    else {
        return;
    };
    let Some(managed) = app.try_state::<Thumbnails>() else {
        return;
    };
    let mut state = lock(&managed);
    for (index, slot) in state.slots.iter_mut().enumerate() {
        if slot.running || slot.pending.is_none() {
            continue;
        }
        slot.running = true;
        let app = app.clone();
        let native = native.clone();
        if std::thread::Builder::new()
            .name("yaw-thumbnails".into())
            .spawn(move || worker(&app, native.as_ref(), index))
            .is_err()
        {
            slot.running = false;
        }
    }
}
fn worker<R: Runtime>(app: &AppHandle<R>, native: &dyn Native, index: usize) {
    let Some(managed) = app.try_state::<Thumbnails>() else {
        return;
    };
    loop {
        let job = {
            let mut state = lock(&managed);
            let Some(slot) = state.slots.get_mut(index) else {
                return;
            };
            match slot.pending.take() {
                Some(job) => job,
                None => {
                    slot.running = false;
                    return;
                }
            }
        };
        // The locked validation reserves precisely one call, which may finish after invalidation.
        if !lock(&managed).current(index, job.ticket) {
            continue;
        }
        let paths = native
            .scan(&job.preview.folder, job.preview.include_subfolders)
            .unwrap_or_default();
        let mut pictures = Vec::new();
        for path in thumbnails::pictures(paths, job.preview.capabilities) {
            if !lock(&managed).current(index, job.ticket) {
                break;
            }
            let image = native.thumbnail(&path, thumbnails::SIZE).ok();
            pictures.push((path, image));
        }
        let payload = thumbnails::payload(&job.preview, pictures);
        let state = lock(&managed);
        if state.current(index, job.ticket) && crate::bridge::is_open(app) {
            let _ = app.emit_to(SETTINGS, "thumbnails", payload);
        }
    }
}
