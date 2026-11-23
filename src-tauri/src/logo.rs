//! Theme-following logo pictures and settings-window ownership (DESIGN.md §9.4).
use std::sync::{Mutex, PoisonError};
use tauri::{AppHandle, Manager, Runtime, WebviewWindow, WebviewWindowBuilder};
use yaw_core::appearance::Theme;
use yaw_windows::window_icon::{self, WindowIcons};

pub struct Picture {
    pub size: u32,
    pub rgba: Vec<u8>,
}

pub fn data(theme: Theme) -> &'static [u8] {
    match theme {
        Theme::Light => include_bytes!("../icons/sun.ico"),
        Theme::Dark => include_bytes!("../icons/moon.ico"),
    }
}
fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        bytes.get(at..at.checked_add(2)?)?.try_into().ok()?,
    ))
}
fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        bytes.get(at..at.checked_add(4)?)?.try_into().ok()?,
    ))
}
struct Entry<'a> {
    size: u32,
    pixels: &'a [u8],
}
fn entries(bytes: &[u8]) -> Option<Vec<Entry<'_>>> {
    if u16_at(bytes, 0)? != 0 || u16_at(bytes, 2)? != 1 {
        return None;
    }
    let count = usize::from(u16_at(bytes, 4)?);
    if count == 0 {
        return None;
    }
    let directory_end = 6usize.checked_add(count.checked_mul(16)?)?;
    let directory = bytes.get(6..directory_end)?;
    let mut entries = Vec::with_capacity(count);
    for entry in directory.as_chunks::<16>().0 {
        let size = match *entry.first()? {
            0 => 256,
            n => u32::from(n),
        };
        let height = match *entry.get(1)? {
            0 => 256,
            n => u32::from(n),
        };
        if height != size || u16_at(entry, 4)? != 1 || u16_at(entry, 6)? != 32 {
            return None;
        }
        let len = usize::try_from(u32_at(entry, 8)?).ok()?;
        let offset = usize::try_from(u32_at(entry, 12)?).ok()?;
        let dib = bytes.get(offset..offset.checked_add(len)?)?;
        if u32_at(dib, 0)? != 40
            || u32_at(dib, 4)? != size
            || u32_at(dib, 8)? != size.checked_mul(2)?
            || u16_at(dib, 12)? != 1
            || u16_at(dib, 14)? != 32
            || u32_at(dib, 16)? != 0
        {
            return None;
        }
        let n = usize::try_from(size).ok()?;
        let color = n.checked_mul(n)?.checked_mul(4)?;
        let mask = n
            .checked_add(31)?
            .checked_div(32)?
            .checked_mul(4)?
            .checked_mul(n)?;
        let end = 40usize.checked_add(color)?;
        dib.get(..end.checked_add(mask)?)?;
        entries.push(Entry {
            size,
            pixels: dib.get(40..end)?,
        });
    }
    Some(entries)
}
pub fn ico_sizes(bytes: &[u8]) -> Option<Vec<u32>> {
    Some(entries(bytes)?.into_iter().map(|entry| entry.size).collect())
}
pub fn ico_rgba(bytes: &[u8], size: u32) -> Option<Vec<u8>> {
    let entries = entries(bytes)?;
    let entry = entries.into_iter().find(|entry| entry.size == size)?;
    let row = usize::try_from(size).ok()?.checked_mul(4)?;
    let mut rgba = Vec::with_capacity(entry.pixels.len());
    for line in entry.pixels.chunks_exact(row).rev() {
        for pixel in line.as_chunks::<4>().0 {
            let [b, g, r, a] = *pixel;
            rgba.extend_from_slice(&[r, g, b, a]);
        }
    }
    Some(rgba)
}
pub fn pick(sizes: &[u32], wanted: u32) -> Option<u32> {
    sizes
        .iter()
        .copied()
        .filter(|size| *size >= wanted)
        .min()
        .or_else(|| sizes.iter().copied().max())
}
pub fn picture(theme: Theme, wanted: u32) -> Option<Picture> {
    let bytes = data(theme);
    let size = pick(&ico_sizes(bytes)?, wanted)?;
    Some(Picture {
        size,
        rgba: ico_rgba(bytes, size)?,
    })
}
pub fn theme(update: &crate::runner::Update) -> Option<Theme> {
    match update {
        crate::runner::Update::Snapshot(snapshot) => Some(snapshot.status.theme),
        crate::runner::Update::Stopped => None,
    }
}

struct Shown {
    theme: Theme,
    icons: Option<(isize, WindowIcons)>,
}
/// Main-thread mutations; synchronization makes managed state usable by Tauri's listeners.
pub struct Logos {
    shown: Mutex<Shown>,
}
impl Logos {
    pub fn new(theme: Theme) -> Self {
        Self {
            shown: Mutex::new(Shown { theme, icons: None }),
        }
    }
}
pub fn current<R: Runtime>(app: &AppHandle<R>) -> Option<Theme> {
    let state = app.try_state::<Logos>()?;
    Some(state.shown.lock().unwrap_or_else(PoisonError::into_inner).theme)
}
pub fn prepare<'a, R: Runtime, M: Manager<R>>(
    app: &AppHandle<R>,
    builder: WebviewWindowBuilder<'a, R, M>,
) -> tauri::Result<WebviewWindowBuilder<'a, R, M>> {
    let Some(theme) = current(app) else {
        return Ok(builder);
    };
    let picture = picture(theme, window_icon::sizes().0)
        .ok_or_else(|| tauri::Error::Io(std::io::Error::other("invalid embedded logo")))?;
    builder.icon(tauri::image::Image::new_owned(
        picture.rgba,
        picture.size,
        picture.size,
    ))
}
fn install(window: isize, theme: Theme) -> Option<WindowIcons> {
    let (small, big) = window_icon::sizes();
    let small = picture(theme, small)?;
    let big = picture(theme, big)?;
    window_icon::set(window, (&small.rgba, small.size), (&big.rgba, big.size)).ok()
}
/// Attach on the main thread, immediately after building the window.
pub fn attach<R: Runtime>(window: &WebviewWindow<R>) {
    let app = window.app_handle();
    let Some(state) = app.try_state::<Logos>() else {
        return;
    };
    let Ok(hwnd) = window.hwnd() else {
        return;
    };
    let hwnd = hwnd.0 as isize;
    {
        let mut shown = state.shown.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(icons) = install(hwnd, shown.theme) {
            shown.icons = Some((hwnd, icons));
        }
    }
    let app = app.clone();
    window.on_window_event(move |event| {
        if matches!(event, tauri::WindowEvent::Destroyed)
            && let Some(state) = app.try_state::<Logos>()
        {
            let mut shown = state.shown.lock().unwrap_or_else(PoisonError::into_inner);
            if shown.icons.as_ref().is_some_and(|(owner, _)| *owner == hwnd) {
                shown.icons = None;
            }
        }
    });
}
/// Record every theme, even while closed; replace native icons only on the main thread.
pub fn show<R: Runtime>(app: &AppHandle<R>, theme: Theme) {
    let Some(state) = app.try_state::<Logos>() else {
        return;
    };
    let mut shown = state.shown.lock().unwrap_or_else(PoisonError::into_inner);
    shown.theme = theme;
    if let Some(window) = app.get_webview_window(crate::bridge::SETTINGS)
        && let Ok(hwnd) = window.hwnd()
        && let Some(icons) = install(hwnd.0 as isize, theme)
    {
        shown.icons = Some((hwnd.0 as isize, icons));
    }
}
