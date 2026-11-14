#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! `FakePictureFolder::set_exists` (DESIGN.md §4.1): an unlogged override of `exists`, for a file
//! listed in a folder but deleted since (the scan still names it) or a file that is back. `None`
//! removes the override. Scans and header checks are unchanged.
//!
//! The new helper is called inside each test. Paths are placeholders never touched on disk.

use std::path::PathBuf;

use yaw_core::fakes::{Call, CallLog, FakePictureFolder, Op};
use yaw_core::interfaces::{Failure, FailureCause, PictureFolder, PictureFormat};

fn path(text: &str) -> PathBuf {
    PathBuf::from(text)
}

fn folder() -> PathBuf {
    path("C:/pictures/day")
}

fn listed() -> PathBuf {
    path("C:/pictures/day/a.jpg")
}

fn unlisted() -> PathBuf {
    path("C:/pictures/day/gone.jpg")
}

/// A folder model listing `listed()` only.
fn model(log: &CallLog) -> FakePictureFolder {
    let fake = FakePictureFolder::new(log);
    fake.put(&folder(), vec![listed()]);
    fake
}

#[test]
fn override_can_add_or_remove_known_file() {
    let log = CallLog::new();
    let mut fake = model(&log);
    assert_eq!(fake.exists(&listed()), Ok(true));
    assert_eq!(fake.exists(&unlisted()), Ok(false));

    fake.set_exists(&listed(), Some(false));
    fake.set_exists(&unlisted(), Some(true));
    assert_eq!(fake.exists(&listed()), Ok(false));
    assert_eq!(fake.exists(&unlisted()), Ok(true));

    // A cloned handle shares the override.
    let mut clone = fake.clone();
    assert_eq!(clone.exists(&listed()), Ok(false));
    assert_eq!(clone.exists(&unlisted()), Ok(true));
}

#[test]
fn removing_override_restores_membership() {
    let log = CallLog::new();
    let mut fake = model(&log);
    fake.set_exists(&listed(), Some(false));
    fake.set_exists(&unlisted(), Some(true));

    fake.set_exists(&listed(), None);
    fake.set_exists(&unlisted(), None);
    assert_eq!(fake.exists(&listed()), Ok(true));
    assert_eq!(fake.exists(&unlisted()), Ok(false));
}

#[test]
fn helper_is_unlogged_and_other_queries_unchanged() {
    let log = CallLog::new();
    let mut fake = model(&log);
    let explicit = path("C:/pictures/day/explicit.png");
    fake.set_check(&explicit, Ok(PictureFormat::Png));

    fake.set_exists(&listed(), Some(false));
    fake.set_exists(&unlisted(), Some(true));
    fake.set_exists(&explicit, Some(false));
    assert_eq!(log.calls(), Vec::<Call>::new(), "set_exists is not logged");

    // The scan still names the file, and the header checks answer as before.
    assert_eq!(fake.scan(&folder(), false), Ok(vec![listed()]));
    assert_eq!(fake.check(&listed()), Ok(PictureFormat::Jpeg));
    assert_eq!(
        fake.check(&unlisted()),
        Err(Failure::lasting(FailureCause::NotFound))
    );
    assert_eq!(fake.check(&explicit), Ok(PictureFormat::Png));

    // exists is still logged.
    assert_eq!(fake.exists(&listed()), Ok(false));
    assert_eq!(
        log.take(),
        vec![
            Call::Scan {
                folder: folder(),
                subfolders: false
            },
            Call::Check(listed()),
            Call::Check(unlisted()),
            Call::Check(explicit),
            Call::Exists(listed()),
        ]
    );
}

#[test]
fn scripted_error_precedes_override() {
    let log = CallLog::new();
    let mut fake = model(&log);
    fake.set_exists(&listed(), Some(false));
    log.fail_next(Op::Exists, Failure::short_lived(FailureCause::AccessDenied));

    assert_eq!(
        fake.exists(&listed()),
        Err(Failure::short_lived(FailureCause::AccessDenied))
    );
    assert_eq!(fake.exists(&listed()), Ok(false));
    assert_eq!(log.calls(), vec![Call::Exists(listed()), Call::Exists(listed())]);
}
