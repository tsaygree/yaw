//! Bounded preview workers. Reports own demand; refresh only opens the current window lifetime.
//! The workers also make the current pictures' preview images: one worker per theme for each kind, so
//! neither waits for the other.
use crate::bridge::SETTINGS;
use crate::native::Native;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, MutexGuard};
use tauri::{AppHandle, Emitter, Manager, Runtime};
use yaw_core::contract::Snapshot;
use yaw_core::thumbnails::{self, CurrentPicture, Preview};

/// The first current-picture slot; the theme's index is added to it, as to 0 for its folder slot.
const CURRENT: usize = 2;

#[derive(Clone)]
enum Work {
    Folder(Preview),
    Current(CurrentPicture),
}
#[derive(Clone)]
struct Job {
    ticket: u64,
    work: Work,
}
#[derive(Default)]
struct Slot {
    current: Option<u64>,
    pending: Option<Job>,
    running: bool,
}
struct State {
    demand: [Option<Preview>; 2],
    shown: [Option<CurrentPicture>; 2],
    window: u64,
    refreshed: bool,
    next_ticket: u64,
    disabled: bool,
    slots: [Slot; 4],
}
impl Default for State {
    fn default() -> Self {
        Self {
            demand: [None, None],
            shown: [None, None],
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
    fn schedule(&mut self, index: usize, work: Option<Work>) {
        if self.disabled {
            return;
        }
        let job = if let Some(work) = work {
            let ticket = self.next_ticket;
            let Some(next) = ticket.checked_add(1) else {
                self.disable();
                return;
            };
            self.next_ticket = next;
            Some(Job { ticket, work })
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
                state.schedule(index, preview.clone().map(Work::Folder));
            }
        }
        for (index, current) in thumbnails::current_pictures(snapshot).into_iter().enumerate() {
            let changed = state.shown.get(index) != Some(&current);
            if let Some(old) = state.shown.get_mut(index) {
                *old = current.clone();
            }
            if changed && state.refreshed {
                state.schedule(CURRENT + index, current.map(Work::Current));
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
            state.schedule(index, preview.map(Work::Folder));
        }
        for (index, current) in state.shown.clone().into_iter().enumerate() {
            state.schedule(CURRENT + index, current.map(Work::Current));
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
        let mut state = lock(&managed);
        state.demand = [None, None];
        state.shown = [None, None];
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
        // A panic ends only this job: it publishes nothing and is not retried, its payload is forgotten
        // (DESIGN.md §4.5), and the loop goes on with the slot's next job or frees the slot.
        if let Err(payload) = catch_unwind(AssertUnwindSafe(|| run(app, native, &managed, index, &job))) {
            std::mem::forget(payload);
        }
    }
}

/// One job: its reserved native calls, then the final validation and emission under the lock.
fn run<R: Runtime>(app: &AppHandle<R>, native: &dyn Native, managed: &Thumbnails, index: usize, job: &Job) {
    // The locked validation reserves precisely one call, which may finish after invalidation.
    if !lock(managed).current(index, job.ticket) {
        return;
    }
    match &job.work {
        Work::Folder(preview) => {
            let paths = native
                .scan(&preview.folder, preview.include_subfolders)
                .unwrap_or_default();
            let mut pictures = Vec::new();
            for path in thumbnails::pictures(paths, preview.capabilities) {
                if !lock(managed).current(index, job.ticket) {
                    break;
                }
                let image = native.thumbnail(&path, thumbnails::SIZE).ok();
                pictures.push((path, image));
            }
            let payload = thumbnails::payload(preview, pictures);
            let state = lock(managed);
            if state.current(index, job.ticket) && crate::bridge::is_open(app) {
                let _ = app.emit_to(SETTINGS, "thumbnails", payload);
            }
        }
        Work::Current(current) => {
            let image = native.thumbnail(&current.path, thumbnails::PREVIEW_SIZE).ok();
            let payload = thumbnails::preview_image(current, image);
            let state = lock(managed);
            if state.current(index, job.ticket) && crate::bridge::is_open(app) {
                let _ = app.emit_to(SETTINGS, "preview", payload);
            }
        }
    }
}
