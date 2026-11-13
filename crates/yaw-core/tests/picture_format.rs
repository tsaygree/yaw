#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! The picture check of the folder interface and its fake (DESIGN.md §4.1): the container format the
//! platform finds in a file's content, `PictureFolder::check`, and the fake's default and explicit
//! check results, scripts and shared handles.
//!
//! The new API is imported inside each test, and named by its full path in helpers, so that this
//! file stands alone. All paths are placeholders that are never touched on disk; their suffixes are
//! arbitrary on purpose, because a check result never depends on the file name.

use std::path::{Path, PathBuf};

fn path(text: &str) -> PathBuf {
    PathBuf::from(text)
}

/// Every format, in declaration order.
fn all_formats() -> Vec<yaw_core::interfaces::PictureFormat> {
    use yaw_core::interfaces::PictureFormat;
    vec![
        PictureFormat::Jpeg,
        PictureFormat::Png,
        PictureFormat::Bmp,
        PictureFormat::Gif,
        PictureFormat::Tiff,
        PictureFormat::Webp,
        PictureFormat::JpegXr,
        PictureFormat::Other,
    ]
}

/// The position of a format in `all_formats`. The match has no wildcard, so the enum has exactly
/// these eight variants.
fn position(format: yaw_core::interfaces::PictureFormat) -> usize {
    use yaw_core::interfaces::PictureFormat;
    match format {
        PictureFormat::Jpeg => 0,
        PictureFormat::Png => 1,
        PictureFormat::Bmp => 2,
        PictureFormat::Gif => 3,
        PictureFormat::Tiff => 4,
        PictureFormat::Webp => 5,
        PictureFormat::JpegXr => 6,
        PictureFormat::Other => 7,
    }
}

fn not_found() -> yaw_core::interfaces::Failure {
    yaw_core::interfaces::Failure::lasting(yaw_core::interfaces::FailureCause::NotFound)
}

#[test]
fn picture_formats_are_distinct_copy_values() {
    use std::collections::HashSet;
    use yaw_core::interfaces::PictureFormat;

    fn bounds<T: Copy + Eq + std::hash::Hash + std::fmt::Debug>() {}
    bounds::<PictureFormat>();

    let formats = all_formats();
    assert_eq!(formats.len(), 8);
    for (i, &a) in formats.iter().enumerate() {
        assert_eq!(position(a), i, "{a:?} is in declaration order");
        for (j, &b) in formats.iter().enumerate() {
            assert_eq!(a == b, i == j, "{a:?} == {b:?}");
        }
    }
    let set: HashSet<PictureFormat> = formats.iter().copied().collect();
    assert_eq!(set.len(), 8);

    let first = PictureFormat::JpegXr;
    let copy = first;
    assert_eq!(first, copy, "a copy leaves the original usable");
    assert_eq!(format!("{copy:?}"), "JpegXr");
}

#[test]
fn default_checks_follow_known_folder_files() {
    use yaw_core::fakes::{Call, CallLog, FakePictureFolder};
    use yaw_core::interfaces::{PictureFolder, PictureFormat};

    let log = CallLog::new();
    let mut folder = FakePictureFolder::new(&log);
    let a = path("C:/pictures/a");
    let b = path("C:/pictures/b");
    let shared = path("C:/pictures/a/shared.photo");
    let only_a = path("C:/pictures/a/only-a.txt");
    let only_b = path("C:/pictures/b/only-b");
    let unknown = path("C:/pictures/a/unknown.png");
    folder.put(&a, vec![only_a.clone(), shared.clone()]);
    folder.put(&b, vec![shared.clone(), only_b.clone()]);
    assert!(log.calls().is_empty(), "helpers are not logged");

    assert_eq!(folder.check(&shared), Ok(PictureFormat::Jpeg));
    assert_eq!(folder.check(&only_a), Ok(PictureFormat::Jpeg));
    assert_eq!(folder.check(&only_b), Ok(PictureFormat::Jpeg));
    assert_eq!(folder.check(&unknown), Err(not_found()));
    assert_eq!(
        folder.check(&a),
        Err(not_found()),
        "a folder is not a listed file"
    );

    folder.remove(&a);
    assert_eq!(
        folder.check(&shared),
        Ok(PictureFormat::Jpeg),
        "still listed in b"
    );
    assert_eq!(folder.check(&only_a), Err(not_found()));
    assert_eq!(folder.check(&only_b), Ok(PictureFormat::Jpeg));

    folder.remove(&b);
    assert_eq!(folder.check(&shared), Err(not_found()));
    assert_eq!(folder.check(&only_b), Err(not_found()));

    assert_eq!(
        log.take(),
        vec![
            Call::Check(shared.clone()),
            Call::Check(only_a.clone()),
            Call::Check(only_b.clone()),
            Call::Check(unknown),
            Call::Check(a),
            Call::Check(shared.clone()),
            Call::Check(only_a),
            Call::Check(only_b.clone()),
            Call::Check(shared),
            Call::Check(only_b),
        ]
    );
}

#[test]
fn explicit_checks_override_lists_and_survive_removal() {
    use yaw_core::fakes::{Call, CallLog, FakePictureFolder};
    use yaw_core::interfaces::{Failure, FailureCause, PictureFolder};

    let log = CallLog::new();
    let mut folder = FakePictureFolder::new(&log);
    let pictures = path("C:/pictures");
    let listed = path("C:/pictures/listed.bin");
    let unlisted = path("C:/elsewhere/unlisted.jpg");
    folder.put(&pictures, vec![listed.clone()]);

    for format in all_formats() {
        folder.set_check(&listed, Ok(format));
        folder.set_check(&unlisted, Ok(format));
        assert!(log.calls().is_empty(), "set_check is not logged");
        assert_eq!(folder.check(&listed), Ok(format));
        assert_eq!(folder.check(&unlisted), Ok(format));
        assert_eq!(
            log.take(),
            vec![Call::Check(listed.clone()), Call::Check(unlisted.clone())]
        );
    }

    let not_ready = Failure::short_lived(FailureCause::NotReady);
    let denied = Failure::lasting(FailureCause::AccessDenied);
    let unsupported = Failure::lasting(FailureCause::Unsupported);
    folder.set_check(&listed, Err(not_ready));
    assert_eq!(folder.check(&listed), Err(not_ready));
    folder.set_check(&listed, Err(denied));
    assert_eq!(
        folder.check(&listed),
        Err(denied),
        "a later result replaces an earlier one"
    );
    folder.set_check(&unlisted, Err(unsupported));
    assert_eq!(folder.check(&unlisted), Err(unsupported));
    log.take();

    folder.set_check(&listed, Err(denied));
    folder.set_check(&unlisted, Err(unsupported));
    assert!(log.calls().is_empty(), "set_check is not logged");

    assert_eq!(folder.scan(&pictures, true), Ok(vec![listed.clone()]));
    assert_eq!(folder.scan(&pictures, false), Ok(vec![listed.clone()]));
    assert_eq!(folder.exists(&listed), Ok(true));
    assert_eq!(
        folder.exists(&unlisted),
        Ok(false),
        "a check result puts no file in a folder"
    );

    folder.remove(&pictures);
    assert_eq!(
        folder.check(&listed),
        Err(denied),
        "results survive removing the list"
    );
    assert_eq!(folder.check(&unlisted), Err(unsupported));
    assert_eq!(folder.exists(&listed), Ok(false));
    assert_eq!(folder.scan(&pictures, true), Err(not_found()));

    assert_eq!(
        log.take(),
        vec![
            Call::Scan {
                folder: pictures.clone(),
                subfolders: true
            },
            Call::Scan {
                folder: pictures.clone(),
                subfolders: false
            },
            Call::Exists(listed.clone()),
            Call::Exists(unlisted.clone()),
            Call::Check(listed.clone()),
            Call::Check(unlisted),
            Call::Exists(listed),
            Call::Scan {
                folder: pictures,
                subfolders: true
            },
        ]
    );
}

#[test]
fn check_participates_in_shared_trait_object_call_order() {
    use yaw_core::appearance::Theme;
    use yaw_core::fakes::{Call, CallLog, FakePictureFolder, FakeStore, FakeSystemTheme, Op};
    use yaw_core::interfaces::{PictureFolder, PictureFormat, Store, StoreFile, SystemTheme};

    let log = CallLog::new();
    let mut theme = FakeSystemTheme::new(&log);
    let mut folder = FakePictureFolder::new(&log);
    let sample = path("C:/pictures/sample.png");
    folder.put(Path::new("C:/pictures"), vec![sample.clone()]);
    let mut store = FakeStore::new(&log);
    assert!(log.calls().is_empty(), "helpers are not logged");

    let theme: &mut dyn SystemTheme = &mut theme;
    let folder: &mut dyn PictureFolder = &mut folder;
    let store: &mut dyn Store = &mut store;

    assert_eq!(theme.apply(Theme::Dark), Ok(()));
    assert_eq!(folder.check(&sample), Ok(PictureFormat::Jpeg));
    assert_eq!(store.read(StoreFile::State), Ok(None));

    let calls = log.calls();
    assert_eq!(
        calls,
        vec![
            Call::ApplyTheme(Theme::Dark),
            Call::Check(sample.clone()),
            Call::Read(StoreFile::State),
        ]
    );
    assert_eq!(Call::Check(sample).op(), Op::Check);
    assert_eq!(
        calls.iter().map(Call::op).collect::<Vec<_>>(),
        vec![Op::ApplyTheme, Op::Check, Op::Read]
    );
}

#[test]
fn check_scripts_are_fifo_and_preserve_models() {
    use yaw_core::fakes::{Call, CallLog, FakePictureFolder, Op};
    use yaw_core::interfaces::{Failure, FailureCause, PictureFolder, PictureFormat};

    let log = CallLog::new();
    let mut folder = FakePictureFolder::new(&log);
    let pictures = path("C:/pictures");
    let sample = path("C:/pictures/sample.png");
    let deep = path("C:/pictures/nested/deep.png");
    folder.put(&pictures, vec![sample.clone(), deep.clone()]);
    folder.set_check(&sample, Ok(PictureFormat::Png));

    let all_files = folder.scan(&pictures, true);
    let direct_files = folder.scan(&pictures, false);
    let sample_exists = folder.exists(&sample);
    assert_eq!(all_files, Ok(vec![sample.clone(), deep.clone()]));
    assert_eq!(direct_files, Ok(vec![sample.clone()]));
    assert_eq!(sample_exists, Ok(true));
    assert_eq!(folder.check(&sample), Ok(PictureFormat::Png));
    assert_eq!(folder.check(&deep), Ok(PictureFormat::Jpeg));
    log.take();

    let first = Failure::short_lived(FailureCause::NotReady);
    let second = Failure::lasting(FailureCause::AccessDenied);
    let exists_failure = Failure::short_lived(FailureCause::Other);
    log.fail_next(Op::Check, first);
    log.fail_next(Op::Check, second);
    folder.set_check(&sample, Ok(PictureFormat::Tiff));
    log.fail_next(Op::Exists, exists_failure);
    assert!(log.calls().is_empty(), "helpers and scripts are not logged");

    assert_eq!(folder.check(&sample), Err(first), "the first script comes first");
    assert_eq!(log.take(), vec![Call::Check(sample.clone())]);
    assert_eq!(folder.check(&sample), Err(second));
    assert_eq!(log.take(), vec![Call::Check(sample.clone())]);
    assert_eq!(
        folder.check(&sample),
        Ok(PictureFormat::Tiff),
        "the replacement made while the scripts were queued holds"
    );
    assert_eq!(log.take(), vec![Call::Check(sample.clone())]);

    assert_eq!(
        folder.exists(&sample),
        Err(exists_failure),
        "check consumed only its own scripts"
    );
    assert_eq!(log.take(), vec![Call::Exists(sample.clone())]);

    assert_eq!(folder.scan(&pictures, true), all_files);
    assert_eq!(folder.scan(&pictures, false), direct_files);
    assert_eq!(folder.exists(&sample), sample_exists);
    assert_eq!(folder.check(&sample), Ok(PictureFormat::Tiff));
    assert_eq!(folder.check(&deep), Ok(PictureFormat::Jpeg));
    assert_eq!(
        log.take(),
        vec![
            Call::Scan {
                folder: pictures.clone(),
                subfolders: true
            },
            Call::Scan {
                folder: pictures,
                subfolders: false
            },
            Call::Exists(sample.clone()),
            Call::Check(sample),
            Call::Check(deep),
        ]
    );
}

#[test]
fn cloned_folder_handles_share_checks_and_log() {
    use yaw_core::fakes::{Call, CallLog, FakePictureFolder};
    use yaw_core::interfaces::{PictureFolder, PictureFormat};

    let log = CallLog::new();
    let other_log = log.clone();
    let mut first = FakePictureFolder::new(&log);
    let mut second = first.clone();
    let pictures = path("C:/pictures");
    let set = path("C:/pictures/set.gif");
    let listed = path("C:/pictures/listed.webp");

    first.set_check(&set, Ok(PictureFormat::Bmp));
    assert_eq!(second.check(&set), Ok(PictureFormat::Bmp));
    second.set_check(&set, Ok(PictureFormat::Webp));
    assert_eq!(first.check(&set), Ok(PictureFormat::Webp));

    second.put(&pictures, vec![listed.clone()]);
    assert_eq!(first.check(&listed), Ok(PictureFormat::Jpeg));
    first.remove(&pictures);
    assert_eq!(second.check(&listed), Err(not_found()));

    first.put(&pictures, vec![set.clone()]);
    second.remove(&pictures);
    assert_eq!(
        first.check(&set),
        Ok(PictureFormat::Webp),
        "removal keeps explicit results"
    );
    assert_eq!(second.check(&set), Ok(PictureFormat::Webp));

    let expected = vec![
        Call::Check(set.clone()),
        Call::Check(set.clone()),
        Call::Check(listed.clone()),
        Call::Check(listed),
        Call::Check(set.clone()),
        Call::Check(set),
    ];
    assert_eq!(log.calls(), expected);
    assert_eq!(other_log.calls(), expected);
    assert_eq!(other_log.take(), expected);
    assert!(log.calls().is_empty(), "take through one handle clears both");
}
