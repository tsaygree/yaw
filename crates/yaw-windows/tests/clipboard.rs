#![cfg(windows)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! The pure parts of Copy details and Open background settings (DESIGN.md §4.3, §4.5): the text
//! handed to the clipboard (CRLF line ends, UTF-16, one terminating NUL) and the Settings page YAW
//! opens. Nothing here touches the real clipboard, opens a dialog or starts Windows Settings: those
//! are checked with the maintainer at the release gate.
//!
//! The new modules are imported inside each test.

fn utf16(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

#[test]
fn clipboard_text_is_crlf_utf16_and_nul_terminated() {
    use yaw_windows::clipboard::clipboard_text;

    let with_nul = |text: &str| {
        let mut units = utf16(text);
        units.push(0);
        units
    };
    let cases = [
        ("", with_nul("")),
        ("a\nb\n", with_nul("a\r\nb\r\n")),
        ("a\r\nb", with_nul("a\r\nb")),
        ("a\r\n\nb\n\r\n", with_nul("a\r\n\r\nb\r\n\r\n")),
        ("a\rb", with_nul("a\rb")),
        ("ä Ω 😀\nend", with_nul("ä Ω 😀\r\nend")),
    ];
    for (text, expected) in cases {
        let found = clipboard_text(text);
        assert_eq!(found, expected, "{text:?}");
        assert_eq!(found.last(), Some(&0), "{text:?} ends with NUL");
        assert_eq!(
            found.iter().filter(|unit| **unit == 0).count(),
            1,
            "{text:?} has one NUL"
        );
    }
    // The emoji is one surrogate pair.
    let emoji = clipboard_text("😀");
    assert_eq!(emoji, vec![0xD83D, 0xDE00, 0]);
}

#[test]
fn background_settings_names_the_background_page() {
    use yaw_windows::settings::BACKGROUND_SETTINGS;

    assert_eq!(BACKGROUND_SETTINGS, "ms-settings:personalization-background");
}
