//! Bounded clipboard ownership and Unicode text conversion.
use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use yaw_core::interfaces::{Failure, FailureCause};
fn map(error: windows::core::Error) -> Failure {
    crate::failure::from_hresult(error.code())
}
/// The clipboard form of `text`: CRLF line ends, UTF-16, one terminating NUL.
pub fn clipboard_text(text: &str) -> Vec<u16> {
    let mut converted = String::new();
    let mut previous = None;
    for ch in text.chars() {
        if ch == '\n' && previous != Some('\r') {
            converted.push('\r');
        }
        converted.push(ch);
        previous = Some(ch);
    }
    converted.encode_utf16().chain(Some(0)).collect()
}
struct Clipboard;
impl Drop for Clipboard {
    fn drop(&mut self) {
        let _ = unsafe { CloseClipboard() };
    }
}
struct Memory(Option<HGLOBAL>);
impl Drop for Memory {
    fn drop(&mut self) {
        if let Some(memory) = self.0 {
            let _ = unsafe { windows::Win32::Foundation::GlobalFree(Some(memory)) };
        }
    }
}
/// Put `text` on the clipboard as Unicode text, retrying a busy clipboard for about 100 ms.
pub fn copy_text(owner: Option<isize>, text: &str) -> Result<(), Failure> {
    let owner = owner.map(|value| HWND(value as *mut _));
    let mut opened = false;
    for attempt in 0..=10 {
        if unsafe { OpenClipboard(owner) }.is_ok() {
            opened = true;
            break;
        }
        if attempt < 10 {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
    if !opened {
        return Err(Failure::short_lived(FailureCause::NotReady));
    }
    let _clipboard = Clipboard;
    let text = clipboard_text(text);
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, std::mem::size_of_val(text.as_slice())).map_err(map)?;
        let mut owned = Memory(Some(memory));
        let destination = GlobalLock(memory);
        if destination.is_null() {
            return Err(Failure::short_lived(FailureCause::NotReady));
        }
        std::ptr::copy_nonoverlapping(text.as_ptr(), destination.cast(), text.len());
        let _ = GlobalUnlock(memory);
        EmptyClipboard().map_err(map)?;
        SetClipboardData(u32::from(CF_UNICODETEXT.0), Some(HANDLE(memory.0))).map_err(map)?;
        owned.0 = None;
    }
    Ok(())
}
