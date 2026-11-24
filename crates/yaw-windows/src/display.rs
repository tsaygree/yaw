//! Read-only monitor names. Raw Windows records stay inside this adapter.

use std::collections::BTreeMap;
use windows::Win32::Devices::Display::{
    DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO,
    DISPLAYCONFIG_TARGET_DEVICE_NAME, DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes,
    QDC_ONLY_ACTIVE_PATHS, QueryDisplayConfig,
};
use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_INSUFFICIENT_BUFFER, ERROR_INVALID_DATA, ERROR_SUCCESS, WIN32_ERROR,
};
use yaw_core::interfaces::{DisplayNames, Failure, FailureCause};
use yaw_core::state::DisplayKey;

use crate::failure::check_win32;
use crate::wallpaper::{WindowsWallpaper, display_key};

/// Decode through the first NUL, replacing malformed UTF-16.
pub fn wide_text(wide: &[u16]) -> String {
    String::from_utf16_lossy(
        &wide
            .iter()
            .copied()
            .take_while(|&unit| unit != 0)
            .collect::<Vec<_>>(),
    )
}

/// Remove controls and surrounding whitespace; a blank reported name is absent.
pub fn model_name(text: &str) -> Option<String> {
    let clean: String = text.chars().filter(|c| !c.is_control()).collect();
    let trimmed = clean.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

/// Hash transient monitor paths, keeping the first usable name for each identity.
pub fn names_from(
    pairs: impl IntoIterator<Item = (String, String)>,
) -> Result<BTreeMap<DisplayKey, String>, Failure> {
    let mut names = BTreeMap::new();
    for (path, text) in pairs {
        if let Some(name) = model_name(&text) {
            names.entry(display_key(&path)?).or_insert(name);
        }
    }
    Ok(names)
}

/// Retry configuration buffer races at most twice; individual target failures omit only that name.
pub fn names_with<T>(
    mut query: impl FnMut() -> Result<Vec<T>, WIN32_ERROR>,
    mut target_name: impl FnMut(&T) -> Result<(String, String), WIN32_ERROR>,
) -> Result<BTreeMap<DisplayKey, String>, Failure> {
    for _ in 0..3 {
        match query() {
            Ok(paths) => return names_from(paths.iter().filter_map(|path| target_name(path).ok())),
            Err(ERROR_INSUFFICIENT_BUFFER) => continue,
            Err(ERROR_ACCESS_DENIED) => return Err(Failure::short_lived(FailureCause::NotReady)),
            Err(code) => {
                check_win32(code)?;
                return Ok(BTreeMap::new());
            }
        }
    }
    Err(Failure::short_lived(FailureCause::NotReady))
}

fn query_active_paths() -> Result<Vec<DISPLAYCONFIG_PATH_INFO>, WIN32_ERROR> {
    let mut path_count = 0;
    let mut mode_count = 0;
    // SAFETY: both count pointers are valid for writes for the duration of the call.
    let status =
        unsafe { GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut path_count, &mut mode_count) };
    if status != ERROR_SUCCESS {
        return Err(status);
    }
    let mut paths = vec![
        DISPLAYCONFIG_PATH_INFO::default();
        usize::try_from(path_count).map_err(|_| ERROR_INVALID_DATA)?
    ];
    let mut modes = vec![
        DISPLAYCONFIG_MODE_INFO::default();
        usize::try_from(mode_count).map_err(|_| ERROR_INVALID_DATA)?
    ];
    // SAFETY: initialized arrays have the capacities given by the input counts. Windows returns
    // the used counts; topology is absent because QDC_ONLY_ACTIVE_PATHS does not request it.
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
    if status != ERROR_SUCCESS {
        return Err(status);
    }
    let used_paths = usize::try_from(path_count).map_err(|_| ERROR_INVALID_DATA)?;
    let used_modes = usize::try_from(mode_count).map_err(|_| ERROR_INVALID_DATA)?;
    if used_paths > paths.len() || used_modes > modes.len() {
        return Err(ERROR_INVALID_DATA);
    }
    paths.truncate(used_paths);
    Ok(paths)
}

fn target_name(path: &DISPLAYCONFIG_PATH_INFO) -> Result<(String, String), WIN32_ERROR> {
    let mut request = DISPLAYCONFIG_TARGET_DEVICE_NAME::default();
    request.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME;
    request.header.size =
        u32::try_from(size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>()).map_err(|_| ERROR_INVALID_DATA)?;
    request.header.adapterId = path.targetInfo.adapterId;
    request.header.id = path.targetInfo.id;
    // SAFETY: the header is the first field of the initialized request, of the stated size/type.
    let status = unsafe { DisplayConfigGetDeviceInfo(&mut request.header) };
    if status != 0 {
        return Err(WIN32_ERROR(status as u32));
    }
    Ok((
        wide_text(&request.monitorDevicePath),
        wide_text(&request.monitorFriendlyDeviceName),
    ))
}

impl DisplayNames for WindowsWallpaper {
    fn display_names(&mut self) -> Result<BTreeMap<DisplayKey, String>, Failure> {
        names_with(query_active_paths, target_name)
    }
}
