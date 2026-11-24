//! Identify displays (DESIGN.md §9.1): each listed, connected display's number in a label at the bottom left
//! of its screen for about 2.5 seconds. The labels are topmost, click-through tool windows that never take
//! the focus, shown from their own thread; a new call replaces the labels still shown. Failures are silent.
//!
//! The look (where a label sits, its size, shape, colors and font) lives only in the marked section below.

use std::sync::Mutex;
use std::sync::mpsc;
use std::thread;
use windows::Win32::Foundation::{
    COLORREF, ERROR_CLASS_ALREADY_EXISTS, GetLastError, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateFontW, CreateSolidBrush, DEFAULT_CHARSET,
    DT_CENTER, DT_SINGLELINE, DT_VCENTER, DeleteObject, DrawTextW, EndPaint, FW_SEMIBOLD, FillRect,
    GetStockObject, HDC, NULL_PEN, OUT_DEFAULT_PRECIS, PAINTSTRUCT, RoundRect, SelectObject, SetBkMode,
    SetTextColor, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWLP_USERDATA, GetClientRect,
    GetMessageW, GetWindowLongPtrW, KillTimer, LWA_COLORKEY, MSG, PM_NOREMOVE, PeekMessageW,
    PostThreadMessageW, RegisterClassW, SW_SHOWNOACTIVATE, SetLayeredWindowAttributes, SetTimer,
    SetWindowLongPtrW, ShowWindow, TranslateMessage, WM_PAINT, WM_QUIT, WM_TIMER, WM_USER, WNDCLASSW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::w;
use yaw_core::interfaces::DisplayPlace;
use yaw_core::state::DisplayKey;

/// How long the labels stay, in milliseconds.
const SHOWN_FOR_MS: u32 = 2500;

/// One label window: the display's number in a size × size box at (left, top), desktop coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Label {
    pub number: u32,
    pub left: i32,
    pub top: i32,
    pub size: u32,
}

/// The labels for the numbered displays, in `numbers` order; keys without a place are skipped.
pub fn labels(numbers: &[(DisplayKey, u32)], places: &[DisplayPlace]) -> Vec<Label> {
    numbers
        .iter()
        .filter_map(|(key, number)| {
            let place = places.iter().find(|place| place.key == *key)?;
            let (left, top, size) = label_box(place);
            Some(Label {
                number: *number,
                left,
                top,
                size,
            })
        })
        .collect()
}

/// The thread id of the labels shown now, so a new call can close them.
static SHOWN: Mutex<Option<u32>> = Mutex::new(None);

/// Show the labels for about 2.5 s on a dedicated thread (one topmost, click-through, non-activating tool-window
/// popup per label; WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT (+ layered as needed),
/// shown without activation). A new call replaces labels still shown. Failures are silent. Returns at once.
pub fn show(labels: Vec<Label>) {
    let Ok(mut shown) = SHOWN.lock() else {
        return;
    };
    if let Some(thread) = shown.take() {
        // SAFETY: posting to a thread id needs no live object; a finished thread makes the call fail harmlessly.
        let _ = unsafe { PostThreadMessageW(thread, WM_QUIT, WPARAM(0), LPARAM(0)) };
    }
    if labels.is_empty() {
        return;
    }
    let (sender, receiver) = mpsc::channel();
    let started = thread::Builder::new()
        .name("yaw-identify".into())
        .spawn(move || run(labels, sender));
    if started.is_ok()
        && let Ok(thread) = receiver.recv()
    {
        *shown = Some(thread);
    }
}

fn run(labels: Vec<Label>, sender: mpsc::Sender<u32>) {
    // SAFETY: reads the calling thread's id.
    let thread = unsafe { GetCurrentThreadId() };
    let mut message = MSG::default();
    // SAFETY: the message is a writable local; peeking without removing creates this thread's queue, so a
    // later call's WM_QUIT reaches it.
    let _ = unsafe { PeekMessageW(&mut message, None, WM_USER, WM_USER, PM_NOREMOVE) };
    if sender.send(thread).is_err() {
        return;
    }
    let windows: Vec<HWND> = labels.iter().filter_map(create_label).collect();
    if windows.is_empty() {
        return;
    }
    // SAFETY: a thread timer (no window) whose WM_TIMER arrives in this thread's queue.
    let timer = unsafe { SetTimer(None, 0, SHOWN_FOR_MS, None) };
    loop {
        // SAFETY: the message is a writable local; None reads every message of this thread.
        let got = unsafe { GetMessageW(&mut message, None, 0, 0) };
        if got.0 <= 0
            || message.message == WM_QUIT
            || (message.message == WM_TIMER && message.hwnd.is_invalid())
        {
            break;
        }
        // SAFETY: the message was just read from this thread's queue.
        unsafe {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    if timer != 0 {
        // SAFETY: the timer was created by this thread without a window.
        let _ = unsafe { KillTimer(None, timer) };
    }
    for window in windows {
        // SAFETY: this thread created the window and destroys it once.
        let _ = unsafe { DestroyWindow(window) };
    }
}

fn create_label(label: &Label) -> Option<HWND> {
    // SAFETY: no module name requests the current executable module, which remains loaded.
    let instance = HINSTANCE(unsafe { GetModuleHandleW(None) }.ok()?.0);
    let class = WNDCLASSW {
        lpfnWndProc: Some(window_proc),
        hInstance: instance,
        lpszClassName: w!("YawIdentifyLabel"),
        ..Default::default()
    };
    // SAFETY: the class has a static name and callback, with the matching live module.
    if unsafe { RegisterClassW(&class) } == 0 {
        // SAFETY: read the registration failure immediately on this thread.
        if unsafe { GetLastError() } != ERROR_CLASS_ALREADY_EXISTS {
            return None;
        }
    }
    let size = i32::try_from(label.size).ok()?;
    // SAFETY: registered static class, valid instance, no owner, parent or extra parameters.
    let window = unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED,
            w!("YawIdentifyLabel"),
            w!(""),
            WS_POPUP,
            label.left,
            label.top,
            size,
            size,
            None,
            None,
            Some(instance),
            None,
        )
    }
    .ok()?;
    // SAFETY: the window is alive and owned by this thread; the user data holds the plain number.
    unsafe {
        SetWindowLongPtrW(window, GWLP_USERDATA, label.number as isize);
        let _ = SetLayeredWindowAttributes(window, CLEAR, 0, LWA_COLORKEY);
        let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
    }
    Some(window)
}

unsafe extern "system" fn window_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if message == WM_PAINT {
        let mut paint = PAINTSTRUCT::default();
        // SAFETY: a paint message of this live window; BeginPaint and EndPaint are paired below.
        let dc = unsafe { BeginPaint(window, &mut paint) };
        let mut rect = RECT::default();
        // SAFETY: reads this live window's client area and its user data (the number).
        let (sized, number) = unsafe {
            (
                GetClientRect(window, &mut rect).is_ok(),
                GetWindowLongPtrW(window, GWLP_USERDATA),
            )
        };
        if !dc.is_invalid() && sized {
            draw_label(dc, &rect, u32::try_from(number).unwrap_or(0));
        }
        // SAFETY: ends the paint begun above.
        let _ = unsafe { EndPaint(window, &paint) };
        return LRESULT(0);
    }
    // SAFETY: forward the unchanged callback arguments for this native window.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

// ---- The look (D2, provisional): where a label sits, how big it is, and how it is drawn. ----

/// The color that stays see-through around the label's rounded box.
const CLEAR: COLORREF = COLORREF(0x00FF_00FF);

/// Where a display's label sits and how big it is: m = min(width, height); size = max(m / 6, 1) (integer
/// division); margin = size / 3; left = place.left + margin; top = place.top + height - margin - size.
pub fn label_box(place: &DisplayPlace) -> (i32, i32, u32) {
    let m = place.width.min(place.height);
    let size = (m / 6).max(1);
    let margin = size / 3;
    let left = i64::from(place.left) + i64::from(margin);
    let top = i64::from(place.top) + i64::from(place.height) - i64::from(margin) - i64::from(size);
    let clamp = |value: i64| i32::try_from(value).unwrap_or(if value < 0 { i32::MIN } else { i32::MAX });
    (clamp(left), clamp(top), size)
}

/// The label's box and number: a dark rounded box with the white number centered, sized from the box.
fn draw_label(dc: HDC, rect: &RECT, number: u32) {
    let size = rect.right - rect.left;
    let radius = size / 4;
    let mut text: Vec<u16> = number.to_string().encode_utf16().collect();
    // SAFETY: every GDI object created here is selected into the paint DC only while drawing, then restored
    // and deleted; the text buffer outlives the call.
    unsafe {
        let clear = CreateSolidBrush(CLEAR);
        FillRect(dc, rect, clear);
        let box_brush = CreateSolidBrush(COLORREF(0x0020_2020));
        let old_brush = SelectObject(dc, box_brush.into());
        let old_pen = SelectObject(dc, GetStockObject(NULL_PEN));
        let _ = RoundRect(
            dc,
            rect.left,
            rect.top,
            rect.right + 1,
            rect.bottom + 1,
            radius,
            radius,
        );
        let font = CreateFontW(
            -(size * 3 / 5),
            0,
            0,
            0,
            FW_SEMIBOLD.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            0,
            w!("Segoe UI"),
        );
        let old_font = SelectObject(dc, font.into());
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, COLORREF(0x00FF_FFFF));
        let mut text_rect = *rect;
        DrawTextW(
            dc,
            &mut text,
            &mut text_rect,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        SelectObject(dc, old_font);
        SelectObject(dc, old_pen);
        SelectObject(dc, old_brush);
        let _ = DeleteObject(font.into());
        let _ = DeleteObject(box_brush.into());
        let _ = DeleteObject(clear.into());
    }
}
