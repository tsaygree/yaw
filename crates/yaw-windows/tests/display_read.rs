#![cfg(windows)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! The monitor names Windows reports for the real displays (DESIGN.md §6.7, §8), compared with a
//! reference read made here, independently of the adapter's helpers.
//!
//! Read-only: nothing is written to a setting, a picture or the registry. Ignored by default,
//! because it reads the real displays and needs a monitor that reports a name. Failure messages
//! carry counts and failure labels only: never a monitor path, a name or another value Windows
//! reports.

/// The text of a wide-string buffer up to its first NUL, invalid UTF-16 replaced.
fn reference_text(buffer: &[u16]) -> String {
    let end = buffer.iter().position(|&unit| unit == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..end])
}

/// The name without control characters and surrounding white space; None if nothing is left.
fn reference_name(text: &str) -> Option<String> {
    let kept: String = text.chars().filter(|c| !c.is_control()).collect();
    let trimmed = kept.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

/// Each active path's (monitor path, reported name), in Windows' order; failed targets left out.
fn reference_targets() -> Vec<(String, String)> {
    use windows::Win32::Devices::Display::{
        DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO,
        DISPLAYCONFIG_TARGET_DEVICE_NAME, DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes,
        QDC_ONLY_ACTIVE_PATHS, QueryDisplayConfig,
    };
    use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS};

    let mut active = None;
    for _ in 0..5 {
        let mut path_count = 0u32;
        let mut mode_count = 0u32;
        // SAFETY: both counts are valid for writes during the call.
        let status =
            unsafe { GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut path_count, &mut mode_count) };
        assert!(status == ERROR_SUCCESS, "GetDisplayConfigBufferSizes succeeds");
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); usize::try_from(path_count).unwrap()];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); usize::try_from(mode_count).unwrap()];
        // SAFETY: the arrays hold the counts passed with them; Windows writes back the counts used.
        let status = unsafe {
            QueryDisplayConfig(
                QDC_ONLY_ACTIVE_PATHS,
                &mut path_count,
                paths.as_mut_ptr(),
                &mut mode_count,
                modes.as_mut_ptr(),
                None,
            )
        };
        if status == ERROR_INSUFFICIENT_BUFFER {
            continue;
        }
        assert!(status == ERROR_SUCCESS, "QueryDisplayConfig succeeds");
        let used = usize::try_from(path_count).unwrap();
        assert!(used <= paths.len(), "the path count fits the array");
        paths.truncate(used);
        active = Some(paths);
        break;
    }
    let paths = active.expect("the display configuration settles within five attempts");

    let mut targets = Vec::new();
    for path in &paths {
        let mut request = DISPLAYCONFIG_TARGET_DEVICE_NAME::default();
        request.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME;
        request.header.size = u32::try_from(size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>()).unwrap();
        request.header.adapterId = path.targetInfo.adapterId;
        request.header.id = path.targetInfo.id;
        // SAFETY: the header starts a request of the size it states.
        let status = unsafe { DisplayConfigGetDeviceInfo(&mut request.header) };
        if status != 0 {
            continue;
        }
        targets.push((
            reference_text(&request.monitorDevicePath),
            reference_text(&request.monitorFriendlyDeviceName),
        ));
    }
    targets
}

#[test]
#[ignore = "reads the real displays (read-only); run on a PC whose monitor reports a name"]
fn reported_display_names_match_independent_windows_reference() {
    use std::collections::BTreeMap;
    use yaw_core::interfaces::{DisplayNames, Wallpaper};
    use yaw_windows::wallpaper::{WindowsWallpaper, display_key};

    let targets = reference_targets();
    let mut reference = BTreeMap::new();
    for (path, name) in &targets {
        let key = display_key(path).unwrap();
        if let Some(name) = reference_name(name) {
            reference.entry(key).or_insert(name);
        }
    }
    assert!(
        !reference.is_empty(),
        "the reference has at least one named display ({} targets read)",
        targets.len()
    );

    let mut wallpaper = WindowsWallpaper;
    let names = match wallpaper.display_names() {
        Ok(names) => names,
        Err(failure) => panic!("display_names fails: {failure:?}"),
    };
    assert!(
        names == reference,
        "the adapter's names equal the reference ({} adapter, {} reference)",
        names.len(),
        reference.len()
    );

    let connected = match wallpaper.displays() {
        Ok(keys) => keys,
        Err(failure) => panic!("displays fails: {failure:?}"),
    };
    let unknown = names.keys().filter(|key| !connected.contains(key)).count();
    assert!(
        unknown == 0,
        "every named display is connected ({unknown} of {} not)",
        names.len()
    );
    let malformed = names
        .keys()
        .filter(|key| {
            !(key.0.len() == 16
                && key
                    .0
                    .chars()
                    .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c)))
        })
        .count();
    assert!(
        malformed == 0,
        "every key is 16 lowercase hex characters ({malformed} not)"
    );
    let leaked = targets
        .iter()
        .filter(|(path, _)| {
            !path.is_empty()
                && names.iter().any(|(key, name)| {
                    key.0.contains(path.as_str())
                        || name.contains(path.as_str())
                        || key.0.to_ascii_lowercase().contains(&path.to_ascii_lowercase())
                })
        })
        .count();
    assert!(leaked == 0, "no monitor path in a key or a name ({leaked} found)");
}
