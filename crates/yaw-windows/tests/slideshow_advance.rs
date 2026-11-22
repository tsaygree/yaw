#![cfg(windows)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! How YAW finishes a restart of Windows' slideshow (DESIGN.md §5.2), without the desktop: a restart
//! Windows didn't confirm passes its failure on and advances nothing; otherwise the slideshow advances
//! once on every attached monitor, each by its own ID, in order, and advancing is best effort.
//!
//! Nothing here touches the desktop: the monitor IDs are made up and the advance is a closure that
//! records its calls.

use windows::Win32::Foundation::{E_INVALIDARG, RPC_E_DISCONNECTED};
use windows::core::HSTRING;
use yaw_core::interfaces::{Failure, FailureCause};

const PATH_1: &str = r"\?\DISPLAY#YAW0001#4&1a2b3c4d&0&UID256#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";
const PATH_2: &str = r"\?\DISPLAY#YAW0002#4&1a2b3c4d&0&UID257#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";
const PATH_3: &str = r"\?\DISPLAY#YAW0003#4&1a2b3c4d&0&UID258#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";

/// Monitor IDs as Windows lists them.
fn ids(paths: &[&str]) -> Vec<HSTRING> {
    paths.iter().map(|path| HSTRING::from(*path)).collect()
}

#[test]
fn advances_every_monitor_once_by_its_own_id_in_order() {
    use yaw_windows::wallpaper::advance_after_restart;

    let mut advanced = Vec::new();
    let result = advance_after_restart(
        Ok(()),
        || -> Result<Vec<HSTRING>, Failure> { Ok(ids(&[PATH_1, PATH_2, PATH_3])) },
        |id: &HSTRING| -> windows::core::Result<()> {
            advanced.push(id.to_string_lossy());
            Ok(())
        },
    );

    assert_eq!(result, Ok(()));
    assert_eq!(advanced, [PATH_1, PATH_2, PATH_3]);
}

#[test]
fn a_failed_advance_does_not_stop_the_others_or_fail_the_restart() {
    use yaw_windows::wallpaper::advance_after_restart;

    // The first monitor has just gone, Explorer stopped answering for the second; the third advances.
    let mut tried = Vec::new();
    let result = advance_after_restart(
        Ok(()),
        || -> Result<Vec<HSTRING>, Failure> { Ok(ids(&[PATH_1, PATH_2, PATH_3])) },
        |id: &HSTRING| -> windows::core::Result<()> {
            let path = id.to_string_lossy();
            let outcome = match path.as_str() {
                PATH_1 => Err(E_INVALIDARG.into()),
                PATH_2 => Err(RPC_E_DISCONNECTED.into()),
                _ => Ok(()),
            };
            tried.push(path);
            outcome
        },
    );

    assert_eq!(result, Ok(()));
    assert_eq!(tried, [PATH_1, PATH_2, PATH_3]);
}

#[test]
fn a_failed_monitor_list_advances_nothing_and_keeps_the_restart() {
    use yaw_windows::wallpaper::advance_after_restart;

    let mut advanced = Vec::new();
    let result = advance_after_restart(
        Ok(()),
        || -> Result<Vec<HSTRING>, Failure> { Err(Failure::short_lived(FailureCause::NotReady)) },
        |id: &HSTRING| -> windows::core::Result<()> {
            advanced.push(id.to_string_lossy());
            Ok(())
        },
    );

    assert_eq!(result, Ok(()));
    assert!(advanced.is_empty(), "advanced {advanced:?}");
}

#[test]
fn an_unconfirmed_restart_passes_its_failure_on_and_advances_nothing() {
    use yaw_windows::wallpaper::advance_after_restart;

    // Windows didn't show the restart in time (short-lived), or refused it (lasting).
    for failure in [
        Failure::short_lived(FailureCause::NotReady),
        Failure::lasting(FailureCause::AccessDenied),
    ] {
        let mut listed = false;
        let mut advanced = Vec::new();
        let result = advance_after_restart(
            Err(failure),
            || -> Result<Vec<HSTRING>, Failure> {
                listed = true;
                Ok(ids(&[PATH_1, PATH_2]))
            },
            |id: &HSTRING| -> windows::core::Result<()> {
                advanced.push(id.to_string_lossy());
                Ok(())
            },
        );

        assert_eq!(result, Err(failure));
        assert!(!listed, "{failure:?}: the monitors were listed");
        assert!(advanced.is_empty(), "{failure:?}: advanced {advanced:?}");
    }
}

#[test]
fn no_monitor_means_no_advance() {
    use yaw_windows::wallpaper::advance_after_restart;

    let mut advanced = Vec::new();
    let result = advance_after_restart(
        Ok(()),
        || -> Result<Vec<HSTRING>, Failure> { Ok(Vec::new()) },
        |id: &HSTRING| -> windows::core::Result<()> {
            advanced.push(id.to_string_lossy());
            Ok(())
        },
    );

    assert_eq!(result, Ok(()));
    assert!(advanced.is_empty(), "advanced {advanced:?}");
}
