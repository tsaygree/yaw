#![cfg(windows)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! The settings window's small and big icons (DESIGN.md §9.4): `window_icon::set` builds both icons
//! from top-down RGBA pictures and installs them on a window as `ICON_SMALL` and `ICON_BIG`, all or
//! nothing; the returned pair owns only its own two icons, keeps them alive until it is dropped, and
//! never destroys an icon it did not create. `window_icon::sizes` gives the system's small and big
//! icon sizes.
//!
//! The windows here are hidden top-level STATIC windows, never shown, and destroyed on the thread
//! that created them, even when an assertion fails. The installed icons are read back with
//! `WM_GETICON`, `GetIconInfo` and `GetDIBits`; the pictures are synthetic opaque two-colour
//! squares, so their colours come back exactly. Nothing else on the desktop changes. The new API is
//! imported inside each test.

use std::ffi::c_void;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits, GetObjectW,
    HBITMAP, HGDIOBJ, ReleaseDC,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIcon, CreateWindowExW, DestroyIcon, DestroyWindow, GetIconInfo, GetSystemMetrics, HICON, ICON_BIG,
    ICON_SMALL, ICONINFO, SM_CXICON, SM_CXSMICON, SendMessageW, WINDOW_EX_STYLE, WM_GETICON, WM_SETICON,
    WS_OVERLAPPEDWINDOW,
};
use windows::core::w;

/// A hidden top-level STATIC window, destroyed when dropped.
struct HiddenWindow(Option<HWND>);

impl HiddenWindow {
    /// Create the window on this thread: overlapped style, never `WS_VISIBLE`.
    fn new() -> Self {
        // SAFETY: STATIC is a system class; the class and window names are static NUL-terminated
        // literals; there is no parent, menu, instance or creation parameter. Without WS_VISIBLE
        // the window is never shown.
        let window = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!("YAW window icon test"),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                200,
                200,
                None,
                None,
                None,
                None,
            )
        }
        .expect("a hidden window is created");
        Self(Some(window))
    }

    /// The window's handle as the API takes it.
    fn handle(&self) -> isize {
        self.0.expect("the window is alive").0 as isize
    }

    /// The window's icon of this kind (`ICON_SMALL` or `ICON_BIG`), as a handle; 0 for none.
    fn icon(&self, kind: u32) -> isize {
        let window = self.0.expect("the window is alive");
        // SAFETY: `window` is a live window created on this thread; WM_GETICON only reads.
        unsafe { SendMessageW(window, WM_GETICON, Some(WPARAM(kind as usize)), Some(LPARAM(0))) }.0
    }

    /// Install `icon` as the window's icon of this kind, as another owner (tao) would.
    fn set_icon(&self, kind: u32, icon: isize) {
        let window = self.0.expect("the window is alive");
        // SAFETY: `window` is a live window created on this thread; `icon` is a live icon handle
        // that outlives the window's use of it (the test destroys the window first).
        unsafe {
            SendMessageW(
                window,
                WM_SETICON,
                Some(WPARAM(kind as usize)),
                Some(LPARAM(icon)),
            )
        };
    }

    /// Destroy the window now.
    fn destroy(mut self) {
        let window = self.0.take().expect("the window is alive");
        // SAFETY: this thread created the window, and it has not been destroyed yet.
        unsafe { DestroyWindow(window) }.expect("the window is destroyed");
    }
}

impl Drop for HiddenWindow {
    fn drop(&mut self) {
        if let Some(window) = self.0.take() {
            // SAFETY: this thread created the window, and it has not been destroyed yet.
            let _ = unsafe { DestroyWindow(window) };
        }
    }
}

/// An icon owned by the test, standing for an icon the window got from someone else.
struct ForeignIcon(HICON);

impl ForeignIcon {
    /// A `size` px opaque icon of one colour.
    fn new(size: u32, rgb: [u8; 3]) -> Self {
        let bgra: Vec<u8> = (0..size * size)
            .flat_map(|_| [rgb[2], rgb[1], rgb[0], 255])
            .collect();
        let mask = vec![0u8; (size * size) as usize];
        let side = i32::try_from(size).unwrap();
        // SAFETY: `bgra` holds size × size 32-bit pixels and `mask` more than size rows of a
        // word-aligned 1-bit mask; both outlive the call, which copies them.
        let icon = unsafe { CreateIcon(None, side, side, 1, 32, mask.as_ptr(), bgra.as_ptr()) }
            .expect("a foreign icon is created");
        Self(icon)
    }

    fn handle(&self) -> isize {
        self.0.0 as isize
    }
}

impl Drop for ForeignIcon {
    fn drop(&mut self) {
        // SAFETY: the test created this icon and destroys it once, after the window is gone.
        let _ = unsafe { DestroyIcon(self.0) };
    }
}

/// A bitmap `GetIconInfo` created for the caller, deleted when dropped.
struct OwnedBitmap(HBITMAP);

impl Drop for OwnedBitmap {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: GetIconInfo created this bitmap for the caller, who deletes it once.
            let _ = unsafe { DeleteObject(HGDIOBJ::from(self.0)) };
        }
    }
}

/// What an icon shows: its size and its top-down RGB pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Shown {
    width: u32,
    height: u32,
    rgb: Vec<[u8; 3]>,
}

impl Shown {
    fn at(&self, x: u32, y: u32) -> [u8; 3] {
        self.rgb[(y * self.width + x) as usize]
    }

    /// The colour in the middle of the top row and of the bottom row.
    fn top_and_bottom(&self) -> ([u8; 3], [u8; 3]) {
        (
            self.at(self.width / 2, 0),
            self.at(self.width / 2, self.height - 1),
        )
    }
}

/// The picture of the icon `handle`, or None when `GetIconInfo` refuses it (a destroyed icon).
fn shown(handle: isize) -> Option<Shown> {
    let mut info = ICONINFO::default();
    // SAFETY: `info` is a live ICONINFO that outlives the call; an invalid handle only fails.
    unsafe { GetIconInfo(HICON(handle as *mut c_void), &mut info) }.ok()?;
    let _mask = OwnedBitmap(info.hbmMask);
    let colour = OwnedBitmap(info.hbmColor);
    assert!(!colour.0.is_invalid(), "a 32-bit icon has a colour bitmap");

    let mut bitmap = BITMAP::default();
    let size = i32::try_from(std::mem::size_of::<BITMAP>()).unwrap();
    // SAFETY: `bitmap` is a live BITMAP of `size` bytes that outlives the call.
    let got = unsafe {
        GetObjectW(
            HGDIOBJ::from(colour.0),
            size,
            Some((&raw mut bitmap).cast::<c_void>()),
        )
    };
    assert_eq!(got, size, "the colour bitmap's size is readable");
    let width = u32::try_from(bitmap.bmWidth).unwrap();
    let height = u32::try_from(bitmap.bmHeight).unwrap();

    let mut header = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: u32::try_from(std::mem::size_of::<BITMAPINFOHEADER>()).unwrap(),
            biWidth: bitmap.bmWidth,
            biHeight: -bitmap.bmHeight, // top-down rows
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bgra = vec![0u8; (width * height * 4) as usize];
    // SAFETY: GetDC(None) gives the screen DC, released below; `bgra` holds height rows of width
    // 32-bit pixels, as `header` describes, and both outlive the call.
    let rows = unsafe {
        let screen = GetDC(None);
        let rows = GetDIBits(
            screen,
            colour.0,
            0,
            height,
            Some(bgra.as_mut_ptr().cast::<c_void>()),
            &mut header,
            DIB_RGB_COLORS,
        );
        ReleaseDC(None, screen);
        rows
    };
    assert_eq!(
        rows,
        i32::try_from(height).unwrap(),
        "every row of the icon is read"
    );
    let rgb = bgra
        .as_chunks::<4>()
        .0
        .iter()
        .map(|[b, g, r, _]| [*r, *g, *b])
        .collect();
    Some(Shown { width, height, rgb })
}

/// A `size` px opaque top-down RGBA square: `top` in the upper half, `bottom` in the lower half.
fn two_colour(size: u32, top: [u8; 3], bottom: [u8; 3]) -> Vec<u8> {
    (0..size)
        .flat_map(|y| {
            let [r, g, b] = if y < size / 2 { top } else { bottom };
            (0..size).flat_map(move |_| [r, g, b, 255])
        })
        .collect()
}

/// Asserts that the icon `handle` is `size` px with `top` above and `bottom` below.
fn assert_shows(handle: isize, size: u32, top: [u8; 3], bottom: [u8; 3], what: &str) {
    assert_ne!(handle, 0, "{what}: the window has an icon");
    let picture = shown(handle).unwrap_or_else(|| panic!("{what}: the icon is readable"));
    assert_eq!((picture.width, picture.height), (size, size), "{what}: size");
    assert_eq!(
        picture.top_and_bottom(),
        (top, bottom),
        "{what}: colours, channels and orientation"
    );
}

// Opaque colours whose red and blue differ, so a swapped channel shows.
const RED: [u8; 3] = [200, 30, 40];
const SKY: [u8; 3] = [20, 160, 220];
const LEMON: [u8; 3] = [250, 240, 10];
const PINE: [u8; 3] = [10, 90, 30];
const VIOLET: [u8; 3] = [120, 0, 255];
const ORANGE: [u8; 3] = [255, 128, 0];
const MINT: [u8; 3] = [0, 255, 128];
const BROWN: [u8; 3] = [90, 60, 30];
const GREY: [u8; 3] = [128, 128, 128];

#[test]
fn window_icons_replace_both_sizes_and_keep_the_current_pair_alive() {
    use yaw_windows::window_icon::set;

    let foreign = ForeignIcon::new(16, GREY);
    let window = HiddenWindow::new();
    window.set_icon(ICON_SMALL, foreign.handle());
    window.set_icon(ICON_BIG, foreign.handle());

    // 1. The first pair replaces the foreign icon, small and big.
    let (small, big) = (two_colour(16, RED, SKY), two_colour(32, LEMON, PINE));
    let first = set(window.handle(), (&small, 16), (&big, 32)).expect("the first pair is set");
    let (small_1, big_1) = (window.icon(ICON_SMALL), window.icon(ICON_BIG));
    assert_shows(small_1, 16, RED, SKY, "first pair, small");
    assert_shows(big_1, 32, LEMON, PINE, "first pair, big");
    assert_ne!(small_1, foreign.handle(), "the small icon is replaced");
    assert_ne!(big_1, foreign.handle(), "the big icon is replaced");
    assert!(
        shown(foreign.handle()).is_some(),
        "the foreign icon is not destroyed"
    );

    // 2. The second pair replaces both, at other sizes and colours.
    let (small, big) = (two_colour(20, VIOLET, ORANGE), two_colour(40, MINT, BROWN));
    let second = set(window.handle(), (&small, 20), (&big, 40)).expect("the second pair is set");
    let (small_2, big_2) = (window.icon(ICON_SMALL), window.icon(ICON_BIG));
    assert_ne!(small_2, small_1, "the small icon is replaced");
    assert_ne!(big_2, big_1, "the big icon is replaced");
    assert_shows(small_2, 20, VIOLET, ORANGE, "second pair, small");
    assert_shows(big_2, 40, MINT, BROWN, "second pair, big");

    // 3. Dropping the first pair after the replacement leaves the second installed and alive.
    drop(first);
    assert_eq!(window.icon(ICON_SMALL), small_2, "the small icon stays");
    assert_eq!(window.icon(ICON_BIG), big_2, "the big icon stays");
    assert_shows(
        small_2,
        20,
        VIOLET,
        ORANGE,
        "second pair after the first is dropped, small",
    );
    assert_shows(
        big_2,
        40,
        MINT,
        BROWN,
        "second pair after the first is dropped, big",
    );
    assert!(
        shown(small_1).is_none(),
        "the first pair's small icon is destroyed"
    );
    assert!(shown(big_1).is_none(), "the first pair's big icon is destroyed");
    assert!(
        shown(foreign.handle()).is_some(),
        "the foreign icon is still not destroyed"
    );

    // 4. Once the window is gone, dropping the second pair destroys its icons.
    window.destroy();
    drop(second);
    assert!(
        shown(small_2).is_none(),
        "the second pair's small icon is destroyed"
    );
    assert!(shown(big_2).is_none(), "the second pair's big icon is destroyed");
    assert!(
        shown(foreign.handle()).is_some(),
        "the foreign icon is never destroyed by the pairs"
    );
}

#[test]
fn invalid_window_icon_input_leaves_both_installed_icons_unchanged() {
    use yaw_windows::window_icon::set;

    let window = HiddenWindow::new();
    let (small, big) = (two_colour(16, RED, SKY), two_colour(32, LEMON, PINE));
    let installed = set(window.handle(), (&small, 16), (&big, 32)).expect("a valid pair is set");
    let (small_icon, big_icon) = (window.icon(ICON_SMALL), window.icon(ICON_BIG));
    assert_shows(small_icon, 16, RED, SKY, "valid pair, small");
    assert_shows(big_icon, 32, LEMON, PINE, "valid pair, big");

    let empty: &[u8] = &[];
    let short_small = &small[..small.len() - 1];
    let short_big = &big[..big.len() - 1];
    /// One picture as `set` takes it: RGBA and size.
    type Input<'a> = (&'a [u8], u32);
    let cases: [(&str, Input, Input); 6] = [
        ("short small data", (short_small, 16), (&big, 32)),
        ("short big data", (&small, 16), (short_big, 32)),
        ("zero small size", (empty, 0), (&big, 32)),
        ("zero big size", (&small, 16), (empty, 0)),
        ("u32::MAX small size", (empty, u32::MAX), (&big, 32)),
        ("u32::MAX big size", (&small, 16), (empty, u32::MAX)),
    ];
    for (what, small_input, big_input) in cases {
        assert!(
            set(window.handle(), small_input, big_input).is_err(),
            "{what}: fails"
        );
        assert_eq!(
            window.icon(ICON_SMALL),
            small_icon,
            "{what}: the small icon stays"
        );
        assert_eq!(window.icon(ICON_BIG), big_icon, "{what}: the big icon stays");
        assert_shows(small_icon, 16, RED, SKY, what);
        assert_shows(big_icon, 32, LEMON, PINE, what);
    }

    assert!(set(0, (&small, 16), (&big, 32)).is_err(), "no window fails");

    window.destroy();
    drop(installed);
}

#[test]
fn window_icon_sizes_follow_system_metrics() {
    use yaw_windows::window_icon::{WindowIcons, sizes};

    fn send_and_sync<T: Send + Sync>() {}

    // SAFETY: GetSystemMetrics only reads.
    let (small, big) = unsafe { (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CXICON)) };
    let or = |metric: i32, fallback: u32| u32::try_from(metric).ok().filter(|&m| m > 0).unwrap_or(fallback);
    assert_eq!(sizes(), (or(small, 16), or(big, 32)));
    send_and_sync::<WindowIcons>();
}
