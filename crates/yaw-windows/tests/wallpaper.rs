#![cfg(windows)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! The Windows wallpaper layer without the desktop (DESIGN.md §5.2, §5.4): display keys, the fit and
//! color mappings, failure labels, the bounded read-back, the Spotlight setting on a scratch
//! registry key, the checks made before anything touches the desktop, which monitors count as
//! attached, and Windows' slideshow read from and rebuilt into shell item arrays.
//!
//! Nothing here changes the real desktop or reads the real Spotlight setting: registry tests use
//! keys under `HKCU\Software\YawTest\wallpaper-<process>-<n>`, which they delete again, display
//! keys are made up, and every picture and folder is generated in an owned temporary folder.

mod common;
#[path = "common/wic.rs"]
mod wic;

use std::cell::{Cell, RefCell};
use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use common::{TempDir, by_default};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoTaskMemFree, IBindCtx};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_WRITE, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_QWORD, REG_SZ,
    REG_VALUE_TYPE, RegCloseKey, RegCreateKeyExW, RegDeleteKeyW, RegDeleteTreeW, RegSetKeyValueW,
};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    ILFree, IShellItem, IShellItemArray, SHCreateItemFromParsingName, SHCreateShellItemArrayFromIDLists,
    SHCreateShellItemArrayFromShellItem, SHParseDisplayName, SIGDN_DESKTOPABSOLUTEPARSING,
};
use windows::core::{HRESULT, HSTRING, PCWSTR, w};
use yaw_core::interfaces::{Failure, FailureCause};

fn lasting(cause: FailureCause) -> Failure {
    Failure::lasting(cause)
}

fn short_lived(cause: FailureCause) -> Failure {
    Failure::short_lived(cause)
}

/// Two synthetic monitor paths in Windows' format (made-up model and instance names).
const PATH_1: &str = r"\\?\DISPLAY#YAW0001#4&1a2b3c4d&0&UID256#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";
const PATH_2: &str = r"\\?\DISPLAY#YAW0002#4&1a2b3c4d&0&UID257#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";

/// A key no connected display has.
fn unknown_display() -> yaw_core::state::DisplayKey {
    yaw_core::state::DisplayKey("0000000000000000".to_owned())
}

/// `path` with a NUL and a suffix appended, as UTF-16.
fn with_nul(path: &Path, suffix: &str) -> PathBuf {
    let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    wide.push(0);
    wide.extend(suffix.encode_utf16());
    PathBuf::from(OsString::from_wide(&wide))
}

/// The canonical long form of an existing path, without the `\\?\` prefix, so that 8.3 aliases
/// in the temporary folder don't change the names the shell returns.
fn long(path: &Path) -> PathBuf {
    let canonical = std::fs::canonicalize(path).unwrap();
    let wide: Vec<u16> = canonical.as_os_str().encode_wide().collect();
    let prefix: Vec<u16> = r"\\?\".encode_utf16().collect();
    let rest = wide.strip_prefix(prefix.as_slice()).unwrap_or(&wide);
    PathBuf::from(OsString::from_wide(rest))
}

// ---------------------------------------------------------------------------------------------
// Scratch registry keys
// ---------------------------------------------------------------------------------------------

static NEXT_KEY: AtomicU32 = AtomicU32::new(0);

/// `HKCU\Software\YawTest\wallpaper-<process>-<n>`, owned by one test. It is not created until a
/// value is written or `create` is called; dropping it deletes it (and never its parent).
struct ScratchKey {
    subkey: String,
}

impl ScratchKey {
    fn new() -> Self {
        let number = NEXT_KEY.fetch_add(1, Ordering::Relaxed);
        Self {
            subkey: format!(r"Software\YawTest\wallpaper-{}-{number}", std::process::id()),
        }
    }

    fn subkey(&self) -> &str {
        &self.subkey
    }

    /// Create the key without any value.
    fn create(&self) {
        let mut key = HKEY::default();
        let result = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                &HSTRING::from(self.subkey.as_str()),
                None,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE,
                None,
                &mut key,
                None,
            )
        };
        assert_eq!(result, ERROR_SUCCESS, "create the scratch key");
        assert_eq!(unsafe { RegCloseKey(key) }, ERROR_SUCCESS);
    }

    /// Write `EnabledState` with the given registry type and bytes, creating the key.
    fn set(&self, kind: REG_VALUE_TYPE, data: &[u8]) {
        let result = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                &HSTRING::from(self.subkey.as_str()),
                w!("EnabledState"),
                kind.0,
                Some(data.as_ptr().cast()),
                u32::try_from(data.len()).unwrap(),
            )
        };
        assert_eq!(result, ERROR_SUCCESS, "write the scratch value");
    }
}

impl Drop for ScratchKey {
    fn drop(&mut self) {
        let subkey = HSTRING::from(self.subkey.as_str());
        // A key never created is simply not there; both results are ignored on purpose.
        let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &subkey) };
        let _ = unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, &subkey) };
    }
}

// ---------------------------------------------------------------------------------------------
// Shell items (the caller holds COM)
// ---------------------------------------------------------------------------------------------

/// Run `body` with COM held by this thread (a single-threaded apartment, as a shell caller has);
/// every COM object `body` creates is released before COM is.
fn with_com<T>(body: impl FnOnce() -> T) -> T {
    let com = wic::ComInit::new(COINIT_APARTMENTTHREADED);
    assert!(com.result.is_ok(), "test COM initialization: {:?}", com.result);
    let result = body();
    drop(com);
    result
}

/// An array of one shell item, made from its parsing name.
fn array_of_one(path: &Path) -> IShellItemArray {
    unsafe {
        let item: IShellItem =
            SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None::<&IBindCtx>).unwrap();
        SHCreateShellItemArrayFromShellItem(&item).unwrap()
    }
}

/// An array of several shell items in the given order, made from ID lists (as Explorer's "Set as
/// desktop background" on chosen pictures does). Every ID list is freed again.
fn array_of(paths: &[PathBuf]) -> IShellItemArray {
    unsafe {
        let mut lists: Vec<*mut ITEMIDLIST> = Vec::new();
        for path in paths {
            let mut list: *mut ITEMIDLIST = std::ptr::null_mut();
            let parsed = SHParseDisplayName(
                &HSTRING::from(path.as_os_str()),
                None::<&IBindCtx>,
                &mut list,
                0,
                None,
            );
            if parsed.is_ok() {
                lists.push(list);
            }
            assert!(parsed.is_ok(), "parse {}: {parsed:?}", path.display());
        }
        let constant: Vec<*const ITEMIDLIST> = lists.iter().map(|list| list.cast_const()).collect();
        let array = SHCreateShellItemArrayFromIDLists(&constant);
        for list in lists {
            ILFree(Some(list.cast_const()));
        }
        array.unwrap()
    }
}

/// The parsing names of an array's items, in order, read losslessly.
fn names(items: &IShellItemArray) -> Vec<PathBuf> {
    unsafe {
        let count = items.GetCount().unwrap();
        (0..count)
            .map(|index| {
                let item = items.GetItemAt(index).unwrap();
                let name = item.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING).unwrap();
                let path = PathBuf::from(OsString::from_wide(name.as_wide()));
                CoTaskMemFree(Some(name.0.cast_const().cast()));
                path
            })
            .collect()
    }
}

/// Three generated PNGs a, b and c in `dir`, by their canonical long paths.
fn three_pictures(dir: &TempDir) -> [PathBuf; 3] {
    ["a", "b", "c"].map(|name| {
        let path = dir.join(format!("{name}.png"));
        wic::png(&path, 4, 3, [0x30, 0x60, 0x90, 0xff]);
        long(&path)
    })
}

// ---------------------------------------------------------------------------------------------
// Display keys
// ---------------------------------------------------------------------------------------------

#[test]
fn display_key_is_a_short_one_way_hash_of_the_monitor_path() {
    use yaw_windows::wallpaper::display_key;

    let first = display_key(PATH_1).unwrap();
    let second = display_key(PATH_2).unwrap();
    assert_eq!(first.0, "2a1dd6d28adb6963");
    assert_eq!(second.0, "4836e6590b867877");
    for key in [&first, &second] {
        assert_eq!(key.0.len(), 16, "{key:?}");
        assert!(
            key.0
                .chars()
                .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c)),
            "{key:?}"
        );
        let lower = key.0.to_ascii_lowercase();
        assert!(
            !lower.contains("yaw0001") && !lower.contains("display"),
            "{key:?}"
        );
    }
}

#[test]
fn display_key_ignores_ascii_case() {
    use yaw_windows::wallpaper::display_key;

    let mixed = PATH_1.replace("DISPLAY", "Display").replace("UID", "uid");
    let lower = display_key(&PATH_1.to_ascii_lowercase()).unwrap();
    assert_eq!(display_key(&PATH_1.to_ascii_uppercase()).unwrap(), lower);
    assert_eq!(display_key(PATH_1).unwrap(), lower);
    assert_eq!(display_key(&mixed).unwrap(), lower);
    assert_ne!(display_key(PATH_2).unwrap(), lower);
}

// ---------------------------------------------------------------------------------------------
// Fit and color
// ---------------------------------------------------------------------------------------------

#[test]
fn fits_map_to_windows_positions() {
    use windows::Win32::UI::Shell::{
        DESKTOP_WALLPAPER_POSITION, DWPOS_CENTER, DWPOS_FILL, DWPOS_FIT, DWPOS_SPAN, DWPOS_STRETCH,
        DWPOS_TILE,
    };
    use yaw_core::appearance::Fit;
    use yaw_windows::wallpaper::{fit, position};

    let table = [
        (Fit::Fill, DWPOS_FILL),
        (Fit::Fit, DWPOS_FIT),
        (Fit::Stretch, DWPOS_STRETCH),
        (Fit::Tile, DWPOS_TILE),
        (Fit::Center, DWPOS_CENTER),
        (Fit::Span, DWPOS_SPAN),
    ];
    for (yaw, windows) in table {
        assert_eq!(position(yaw), windows, "{yaw:?}");
        assert_eq!(fit(windows), yaw, "{windows:?}");
    }
    // A position outside the six reads as Fill.
    assert_eq!(fit(DESKTOP_WALLPAPER_POSITION(99)), Fit::Fill);
    assert_eq!(fit(DESKTOP_WALLPAPER_POSITION(-1)), Fit::Fill);
}

#[test]
fn colors_map_to_colorref_and_back() {
    use windows::Win32::Foundation::COLORREF;
    use yaw_core::appearance::Color;
    use yaw_windows::wallpaper::{color, colorref};

    let yaw = Color::rgb(0x12, 0x34, 0x56);
    assert_eq!(colorref(yaw), COLORREF(0x0056_3412));
    assert_eq!(color(COLORREF(0x0056_3412)), yaw);
    // The high byte is not part of the color.
    assert_eq!(color(COLORREF(0xFF56_3412)), yaw);
}

// ---------------------------------------------------------------------------------------------
// Failure labels
// ---------------------------------------------------------------------------------------------

#[test]
fn labels_explorer_not_ready_as_short_lived() {
    use windows::Win32::Foundation::{
        CO_E_SERVER_EXEC_FAILURE, CO_E_SERVER_STOPPING, REGDB_E_CLASSNOTREG, RPC_E_CALL_REJECTED,
        RPC_E_DISCONNECTED, RPC_E_SERVER_DIED, RPC_E_SERVER_DIED_DNE, RPC_E_SERVERCALL_REJECTED,
        RPC_E_SERVERCALL_RETRYLATER,
    };
    use yaw_windows::wallpaper::label;

    let codes = [
        CO_E_SERVER_EXEC_FAILURE,
        CO_E_SERVER_STOPPING,
        REGDB_E_CLASSNOTREG,
        RPC_E_DISCONNECTED,
        RPC_E_SERVER_DIED,
        RPC_E_SERVER_DIED_DNE,
        RPC_E_CALL_REJECTED,
        RPC_E_SERVERCALL_RETRYLATER,
        RPC_E_SERVERCALL_REJECTED,
        // HRESULT_FROM_WIN32(RPC_S_SERVER_UNAVAILABLE) and HRESULT_FROM_WIN32(RPC_S_CALL_FAILED).
        HRESULT(0x8007_06BA_u32 as i32),
        HRESULT(0x8007_06BE_u32 as i32),
    ];
    for code in codes {
        assert_eq!(label(code), short_lived(FailureCause::NotReady), "{code:?}");
    }
}

#[test]
fn labels_other_codes_like_the_shared_mapping() {
    use windows::Win32::Foundation::{E_ACCESSDENIED, E_FAIL, WINCODEC_ERR_BADHEADER};
    use yaw_windows::wallpaper::label;

    assert_eq!(label(E_ACCESSDENIED), lasting(FailureCause::AccessDenied));
    assert_eq!(
        label(HRESULT(0x8007_0002_u32 as i32)),
        lasting(FailureCause::NotFound)
    );
    assert_eq!(
        label(HRESULT(0x8007_0003_u32 as i32)),
        lasting(FailureCause::NotFound)
    );
    assert_eq!(label(WINCODEC_ERR_BADHEADER), lasting(FailureCause::Unsupported));
    assert_eq!(label(E_FAIL), short_lived(FailureCause::Other));
}

// ---------------------------------------------------------------------------------------------
// Read-back after a change
// ---------------------------------------------------------------------------------------------

#[test]
fn confirm_returns_at_the_first_confirming_read() {
    use yaw_windows::wallpaper::{CONFIRM_POLL, confirm};

    assert_eq!(CONFIRM_POLL, Duration::from_millis(50));
    let readings = RefCell::new(vec![false, false, true].into_iter());
    let reads = Cell::new(0);
    let waits = RefCell::new(Vec::new());

    let result = confirm(
        || {
            reads.set(reads.get() + 1);
            Ok(readings.borrow_mut().next().unwrap())
        },
        |duration| waits.borrow_mut().push(duration),
    );

    assert_eq!(result, Ok(()));
    assert_eq!(reads.get(), 3);
    assert_eq!(waits.into_inner(), vec![CONFIRM_POLL, CONFIRM_POLL]);
}

#[test]
fn confirm_gives_up_as_short_lived_after_the_bound() {
    use yaw_windows::wallpaper::{CONFIRM_CHECKS, CONFIRM_POLL, confirm};

    assert_eq!(CONFIRM_CHECKS, 101);
    let reads = Cell::new(0u32);
    let waits = RefCell::new(Vec::new());

    let result = confirm(
        || {
            reads.set(reads.get() + 1);
            Ok(false)
        },
        |duration| waits.borrow_mut().push(duration),
    );

    assert_eq!(result, Err(short_lived(FailureCause::NotReady)));
    assert_eq!(reads.get(), CONFIRM_CHECKS);
    let waits = waits.into_inner();
    assert_eq!(waits.len(), 100);
    assert!(waits.iter().all(|wait| *wait == CONFIRM_POLL), "{waits:?}");
    assert_eq!(waits.iter().sum::<Duration>(), Duration::from_secs(5));
}

#[test]
fn confirm_passes_a_read_failure_on_at_once() {
    use yaw_windows::wallpaper::confirm;

    let reads = Cell::new(0);
    let waits = RefCell::new(Vec::new());

    let result = confirm(
        || {
            reads.set(reads.get() + 1);
            Err(lasting(FailureCause::AccessDenied))
        },
        |duration| waits.borrow_mut().push(duration),
    );

    assert_eq!(result, Err(lasting(FailureCause::AccessDenied)));
    assert_eq!(reads.get(), 1);
    assert_eq!(waits.into_inner(), Vec::<Duration>::new());
}

// ---------------------------------------------------------------------------------------------
// The Spotlight setting (read only; scratch keys here)
// ---------------------------------------------------------------------------------------------

#[test]
fn spotlight_setting_nonzero_means_on() {
    use yaw_windows::wallpaper::spotlight_enabled;

    for (value, on) in [(1u32, true), (2, true), (0, false)] {
        let key = ScratchKey::new();
        key.set(REG_DWORD, &value.to_le_bytes());
        assert_eq!(spotlight_enabled(key.subkey()), Ok(on), "EnabledState {value}");
    }
}

#[test]
fn spotlight_setting_missing_or_of_another_type_means_off() {
    use yaw_windows::wallpaper::spotlight_enabled;

    // No key at all.
    let missing = ScratchKey::new();
    assert_eq!(spotlight_enabled(missing.subkey()), Ok(false), "no key");

    // The key without the value.
    let empty = ScratchKey::new();
    empty.create();
    assert_eq!(spotlight_enabled(empty.subkey()), Ok(false), "no value");

    // The value with another type.
    let text = ScratchKey::new();
    let one: Vec<u8> = "1\0".encode_utf16().flat_map(u16::to_le_bytes).collect();
    text.set(REG_SZ, &one);
    assert_eq!(spotlight_enabled(text.subkey()), Ok(false), "REG_SZ");

    let quad = ScratchKey::new();
    quad.set(REG_QWORD, &1u64.to_le_bytes());
    assert_eq!(spotlight_enabled(quad.subkey()), Ok(false), "REG_QWORD");
}

#[test]
fn spotlight_key_is_spotlights_own_setting() {
    use yaw_windows::wallpaper::SPOTLIGHT_KEY;

    assert_eq!(
        SPOTLIGHT_KEY,
        r"Software\Microsoft\Windows\CurrentVersion\DesktopSpotlight\Settings"
    );
}

// ---------------------------------------------------------------------------------------------
// Checks made before anything touches the desktop
// ---------------------------------------------------------------------------------------------

#[test]
fn starting_spotlight_is_lasting_unsupported() {
    use yaw_core::interfaces::Wallpaper;
    use yaw_core::state::WindowsRotation;
    use yaw_windows::wallpaper::WindowsWallpaper;

    let mut wallpaper: WindowsWallpaper = by_default();
    assert_eq!(
        wallpaper.start_rotation(&WindowsRotation::Spotlight),
        Err(lasting(FailureCause::Unsupported))
    );
}

#[test]
fn set_picture_refuses_a_picture_before_touching_the_desktop() {
    use yaw_core::interfaces::Wallpaper;
    use yaw_windows::wallpaper::WindowsWallpaper;

    let mut dir = TempDir::new();
    let text = dir.file("text.png", b"not a picture, only text");
    // A deny entry on a file alone leaves it readable: deny the folder that holds the picture.
    let folder = dir.dir("denied");
    let denied = folder.join("denied.png");
    wic::png(&denied, 4, 3, [0x10, 0x20, 0x30, 0xff]);
    dir.deny(&folder);
    assert_eq!(
        std::fs::File::open(&denied)
            .and_then(|mut file| std::io::Read::read(&mut file, &mut [0u8; 8]))
            .map_err(|error| error.kind()),
        Err(std::io::ErrorKind::PermissionDenied),
        "the deny entry is in effect"
    );
    assert_eq!(
        yaw_windows::picture::format(&denied),
        Err(lasting(FailureCause::AccessDenied)),
        "the existing picture check refuses it"
    );
    let mut wallpaper: WindowsWallpaper = by_default();
    let display = unknown_display();

    // The display is unknown, so no order can reach the desktop; the picture's own label comes
    // first, which shows the picture is checked before the display is looked up.
    assert_eq!(
        wallpaper.set_picture(&display, &dir.join("missing.png")),
        Err(lasting(FailureCause::NotFound)),
        "missing"
    );
    assert_eq!(
        wallpaper.set_picture(&display, &text),
        Err(lasting(FailureCause::Unsupported)),
        "text"
    );
    assert_eq!(
        wallpaper.set_picture(&display, &denied),
        Err(lasting(FailureCause::AccessDenied)),
        "denied"
    );
    assert_eq!(
        wallpaper.set_picture(&display, &with_nul(&text, "x.png")),
        Err(lasting(FailureCause::NotFound)),
        "NUL"
    );
}

#[test]
fn start_rotation_refuses_a_missing_folder_before_touching_the_desktop() {
    use yaw_core::interfaces::Wallpaper;
    use yaw_core::state::WindowsRotation;
    use yaw_windows::wallpaper::WindowsWallpaper;

    let dir = TempDir::new();
    let folder = dir.dir("rotation");
    let mut wallpaper: WindowsWallpaper = by_default();

    for (label, folder) in [("missing", dir.join("missing")), ("NUL", with_nul(&folder, "x"))] {
        let rotation = WindowsRotation::Slideshow {
            folder,
            interval_ms: 600_000,
            shuffle: true,
        };
        assert_eq!(
            wallpaper.start_rotation(&rotation),
            Err(lasting(FailureCause::NotFound)),
            "{label}"
        );
    }
}

// ---------------------------------------------------------------------------------------------
// Attached monitors
// ---------------------------------------------------------------------------------------------

#[test]
fn attached_reads_only_a_nonempty_rectangle_as_attached() {
    use windows::Win32::Foundation::RECT;
    use yaw_windows::wallpaper::attached;

    let screen = RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    };
    assert_eq!(attached(Ok(screen)), Ok(true));
    // A detached monitor answers S_FALSE, which the bindings give as an empty rectangle.
    assert_eq!(attached(Ok(RECT::default())), Ok(false));
    let no_width = RECT {
        left: 1920,
        top: 0,
        right: 1920,
        bottom: 1080,
    };
    assert_eq!(attached(Ok(no_width)), Ok(false));
}

#[test]
fn attached_treats_an_unknown_monitor_as_gone_and_fails_otherwise() {
    use windows::Win32::Foundation::{E_ACCESSDENIED, E_INVALIDARG, RPC_E_DISCONNECTED};
    use windows::core::Error;
    use yaw_windows::wallpaper::attached;

    // The monitor left Windows' list after it was enumerated.
    assert_eq!(attached(Err(Error::from_hresult(E_INVALIDARG))), Ok(false));
    // Anything else says nothing about the monitor: the call fails.
    assert_eq!(
        attached(Err(Error::from_hresult(RPC_E_DISCONNECTED))),
        Err(short_lived(FailureCause::NotReady))
    );
    assert_eq!(
        attached(Err(Error::from_hresult(E_ACCESSDENIED))),
        Err(lasting(FailureCause::AccessDenied))
    );
}

// ---------------------------------------------------------------------------------------------
// Windows' slideshow: one item or chosen pictures
// ---------------------------------------------------------------------------------------------

#[test]
fn one_slideshow_item_reads_as_slideshow() {
    use yaw_core::state::WindowsRotation;
    use yaw_windows::wallpaper::rotation_from;

    let dir = TempDir::new();
    let folder = long(&dir.dir("rotation"));
    let picture = dir.join("only.png");
    wic::png(&picture, 4, 3, [0x30, 0x60, 0x90, 0xff]);
    let picture = long(&picture);

    with_com(|| {
        for item in [&folder, &picture] {
            let rotation = rotation_from(&array_of_one(item), true, 600_000);
            assert_eq!(
                rotation,
                Ok(Some(WindowsRotation::Slideshow {
                    folder: item.clone(),
                    interval_ms: 600_000,
                    shuffle: true,
                })),
                "{}",
                item.display()
            );
        }
    });
}

#[test]
fn several_items_read_as_chosen_pictures_in_order() {
    use yaw_core::state::WindowsRotation;
    use yaw_windows::wallpaper::rotation_from;

    let dir = TempDir::new();
    let [a, b, c] = three_pictures(&dir);
    let chosen = vec![c, a, b];

    with_com(|| {
        let items = array_of(&chosen);
        assert_eq!(
            rotation_from(&items, false, 1_800_000),
            Ok(Some(WindowsRotation::Pictures {
                pictures: chosen.clone(),
                interval_ms: 1_800_000,
                shuffle: false,
            }))
        );
    });
}

#[test]
fn chosen_pictures_round_trip() {
    use yaw_core::state::WindowsRotation;
    use yaw_windows::wallpaper::{rotation_from, slideshow_items};

    let dir = TempDir::new();
    let [a, b, c] = three_pictures(&dir);
    let rotations = [
        WindowsRotation::Pictures {
            pictures: vec![c, a, b],
            interval_ms: 1_800_000,
            shuffle: true,
        },
        WindowsRotation::Slideshow {
            folder: long(&dir.dir("rotation")),
            interval_ms: 600_000,
            shuffle: false,
        },
    ];

    with_com(|| {
        for rotation in rotations {
            let (interval_ms, shuffle) = match &rotation {
                WindowsRotation::Pictures {
                    interval_ms, shuffle, ..
                }
                | WindowsRotation::Slideshow {
                    interval_ms, shuffle, ..
                } => (*interval_ms, *shuffle),
                WindowsRotation::Spotlight => panic!("not a slideshow"),
            };
            let items = slideshow_items(&rotation).unwrap();
            assert_eq!(
                rotation_from(&items, shuffle, interval_ms),
                Ok(Some(rotation.clone()))
            );
        }
    });
}

#[test]
fn restarting_chosen_pictures_skips_missing_ones() {
    use yaw_core::state::WindowsRotation;
    use yaw_windows::wallpaper::slideshow_items;

    let dir = TempDir::new();
    let [a, b, c] = three_pictures(&dir);
    let rotation = WindowsRotation::Pictures {
        pictures: vec![c.clone(), a.clone(), b.clone()],
        interval_ms: 1_800_000,
        shuffle: false,
    };

    // The user deleted a: the other two stay, in their order.
    std::fs::remove_file(&a).unwrap();
    with_com(|| {
        let items = slideshow_items(&rotation).unwrap();
        assert_eq!(names(&items), vec![c.clone(), b.clone()]);
    });

    // All deleted: nothing Windows could show.
    std::fs::remove_file(&b).unwrap();
    std::fs::remove_file(&c).unwrap();
    with_com(|| {
        assert_eq!(
            slideshow_items(&rotation).err(),
            Some(lasting(FailureCause::NotFound))
        );
    });
}
