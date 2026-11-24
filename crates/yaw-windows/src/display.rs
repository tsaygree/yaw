//! Read-only monitor names and the display layout. Raw Windows records stay inside this adapter: only the
//! hashed key, the cleaned name and the desktop rectangle leave it.

use std::collections::BTreeMap;
use windows::Win32::Devices::Display::{
    DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE,
    DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_TARGET_DEVICE_NAME, DisplayConfigGetDeviceInfo,
    GetDisplayConfigBufferSizes, QDC_ONLY_ACTIVE_PATHS, QueryDisplayConfig,
};
use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_INSUFFICIENT_BUFFER, ERROR_INVALID_DATA, ERROR_SUCCESS, WIN32_ERROR,
};
use yaw_core::interfaces::{DisplayNames, DisplayPlace, Failure, FailureCause};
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

/// One active path as the layout read sees it: its monitor device path and reported name, and its source mode's
/// desktop rectangle (left, top, width, height), None when the path's source mode index is invalid.
pub struct PathRecord {
    pub path: String,
    pub name: String,
    pub rect: Option<(i32, i32, u32, u32)>,
}

/// Hash each path into its display key (`display_key`, errors propagate as in `names_from`), clean the name with
/// `model_name`, skip records without a rectangle, keep the first record of each key; sorted by key.
pub fn places_from(records: impl IntoIterator<Item = PathRecord>) -> Result<Vec<DisplayPlace>, Failure> {
    let mut places = BTreeMap::new();
    for record in records {
        let Some((left, top, width, height)) = record.rect else {
            continue;
        };
        let key = display_key(&record.path)?;
        places.entry(key.clone()).or_insert(DisplayPlace {
            key,
            name: model_name(&record.name),
            left,
            top,
            width,
            height,
        });
    }
    Ok(places.into_values().collect())
}

/// The read policy of `names_with`: at most three queries on ERROR_INSUFFICIENT_BUFFER, then ShortLived NotReady;
/// ERROR_ACCESS_DENIED is ShortLived NotReady; another code goes through `check_win32` (an Ok mapping gives an
/// empty list); a record that fails is skipped.
pub fn layout_with<T>(
    mut query: impl FnMut() -> Result<Vec<T>, WIN32_ERROR>,
    mut record: impl FnMut(&T) -> Result<PathRecord, WIN32_ERROR>,
) -> Result<Vec<DisplayPlace>, Failure> {
    for _ in 0..3 {
        match query() {
            Ok(paths) => return places_from(paths.iter().filter_map(|path| record(path).ok())),
            Err(ERROR_INSUFFICIENT_BUFFER) => continue,
            Err(ERROR_ACCESS_DENIED) => return Err(Failure::short_lived(FailureCause::NotReady)),
            Err(code) => {
                check_win32(code)?;
                return Ok(Vec::new());
            }
        }
    }
    Err(Failure::short_lived(FailureCause::NotReady))
}

/// The real read: one QueryDisplayConfig of active paths and modes (source mode via the path's mode index; an
/// index out of range or not a source mode gives None), names through DisplayConfigGetDeviceInfo as `target_name`.
pub fn layout() -> Result<Vec<DisplayPlace>, Failure> {
    layout_with(query_active_layout, |(path, rect)| {
        let (path_text, name) = target_name(path)?;
        Ok(PathRecord {
            path: path_text,
            name,
            rect: *rect,
        })
    })
}

type Rect = (i32, i32, u32, u32);

fn query_active_layout() -> Result<Vec<(DISPLAYCONFIG_PATH_INFO, Option<Rect>)>, WIN32_ERROR> {
    let (paths, modes) = query_active()?;
    Ok(paths
        .into_iter()
        .map(|path| {
            // SAFETY: without QDC_VIRTUAL_MODE_AWARE, Windows fills the union's plain mode index; every bit
            // pattern is a valid u32.
            let index = unsafe { path.sourceInfo.Anonymous.modeInfoIdx };
            let rect = usize::try_from(index)
                .ok()
                .and_then(|index| modes.get(index))
                .filter(|mode| mode.infoType == DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE)
                .map(|mode| {
                    // SAFETY: the mode's type says the union holds a source mode; every bit pattern of its
                    // plain integer fields is valid.
                    let source = unsafe { mode.Anonymous.sourceMode };
                    (source.position.x, source.position.y, source.width, source.height)
                });
            (path, rect)
        })
        .collect())
}

fn query_active_paths() -> Result<Vec<DISPLAYCONFIG_PATH_INFO>, WIN32_ERROR> {
    query_active().map(|(paths, _)| paths)
}

fn query_active() -> Result<(Vec<DISPLAYCONFIG_PATH_INFO>, Vec<DISPLAYCONFIG_MODE_INFO>), WIN32_ERROR> {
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
    modes.truncate(used_modes);
    Ok((paths, modes))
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

    fn display_layout(&mut self) -> Result<Vec<DisplayPlace>, Failure> {
        layout()
    }
}
