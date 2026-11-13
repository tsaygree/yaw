#![cfg(windows)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! The Windows picture folder (DESIGN.md §4.1, §4.6 Folders): scans list files without filtering
//! or decoding, include subfolders only on request and down to a fixed depth, skip links,
//! junctions, hidden and system entries and unreadable subfolders, keep UTF-16 paths exactly and
//! never open the prefix of a path with an embedded NUL.
//!
//! Every test works in its own generated temporary folder; the files are short synthetic bytes.

mod common;

use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use common::{TempDir, snapshot, sorted};

fn lasting(cause: yaw_core::interfaces::FailureCause) -> yaw_core::interfaces::Failure {
    yaw_core::interfaces::Failure::lasting(cause)
}

/// Scan through the trait, as the engine will.
fn scan(folder: &Path, subfolders: bool) -> Result<Vec<PathBuf>, yaw_core::interfaces::Failure> {
    use yaw_core::interfaces::PictureFolder;
    let mut windows = common::by_default::<yaw_windows::folder::WindowsPictureFolder>();
    windows.scan(folder, subfolders).map(sorted)
}

fn exists(file: &Path) -> Result<bool, yaw_core::interfaces::Failure> {
    use yaw_core::interfaces::PictureFolder;
    let mut windows = common::by_default::<yaw_windows::folder::WindowsPictureFolder>();
    windows.exists(file)
}

/// `path` with a NUL and a suffix appended, as UTF-16.
fn with_nul(path: &Path, suffix: &str) -> PathBuf {
    let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    wide.push(0);
    wide.extend(suffix.encode_utf16());
    PathBuf::from(OsString::from_wide(&wide))
}

#[test]
fn scans_are_unfiltered_and_subfolders_are_opt_in() {
    let temp = TempDir::new();
    let root = temp.dir("root");
    let direct = vec![
        temp.file("root/photo.jpg", b"not really a jpeg"),
        temp.file("root/notes.txt", b"text"),
        temp.file("root/no-extension", b"bytes"),
    ];
    let nested = vec![
        temp.file("root/sub/inner.png", b"not really a png"),
        temp.file("root/sub/deeper/inner.TXT", b"text"),
    ];
    temp.dir("root/empty-subfolder");
    let empty = temp.dir("empty");

    assert_eq!(scan(&root, false), Ok(sorted(direct.clone())));
    let mut all = direct;
    all.extend(nested);
    assert_eq!(scan(&root, true), Ok(sorted(all)));
    assert_eq!(scan(&empty, false), Ok(vec![]));
    assert_eq!(scan(&empty, true), Ok(vec![]));
}

#[test]
fn recursive_scan_includes_level_eight_but_not_nine() {
    assert_eq!(yaw_windows::folder::MAX_DEPTH, 8);

    let temp = TempDir::new();
    let root = temp.dir("root");
    let mut folder = PathBuf::from("root");
    let mut files = Vec::new();
    for level in 0..=9 {
        if level > 0 {
            folder.push(format!("level-{level}"));
        }
        files.push(temp.file(folder.join(format!("file-at-level-{level}.jpg")), b"x"));
    }

    assert_eq!(scan(&root, true), Ok(sorted(files[..=8].to_vec())));
    assert_eq!(scan(&root, false), Ok(vec![files[0].clone()]));
}

#[test]
fn junction_loop_and_external_target_are_skipped() {
    let mut temp = TempDir::new();
    let root = temp.dir("root");
    let outside = temp.dir("outside");
    temp.file("outside/external-sentinel.jpg", b"outside");
    let ordinary = vec![temp.file("root/a.jpg", b"a"), temp.file("root/child/b.jpg", b"b")];
    temp.junction(&root.join("child").join("loop"), &root);
    temp.junction(&root.join("elsewhere"), &outside);

    let expected = sorted(ordinary);
    assert_eq!(
        scan(&root, true),
        Ok(expected.clone()),
        "each ordinary file once, nothing else"
    );
    assert_eq!(scan(&root, false), Ok(vec![root.join("a.jpg")]));
    assert_eq!(
        scan(&root.join("child"), true),
        Ok(vec![root.join("child").join("b.jpg")])
    );
}

#[test]
fn hidden_and_system_descendants_are_skipped() {
    let mut temp = TempDir::new();
    let root = temp.dir("root");
    let visible = vec![
        temp.file("root/visible.jpg", b"v"),
        temp.file("root/folder/visible-inner.jpg", b"v"),
    ];
    let hidden_file = temp.file("root/hidden.jpg", b"h");
    let system_file = temp.file("root/system.jpg", b"s");
    let both_file = temp.file("root/folder/both.jpg", b"b");
    let hidden_dir = temp.dir("root/hidden-folder");
    temp.file("root/hidden-folder/sentinel.jpg", b"h");
    let system_dir = temp.dir("root/system-folder");
    temp.file("root/system-folder/sentinel.jpg", b"s");
    temp.mark(&hidden_file, true, false);
    temp.mark(&system_file, false, true);
    temp.mark(&both_file, true, true);
    temp.mark(&hidden_dir, true, false);
    temp.mark(&system_dir, false, true);

    assert_eq!(scan(&root, true), Ok(sorted(visible)));
    assert_eq!(scan(&root, false), Ok(vec![root.join("visible.jpg")]));
}

#[test]
fn explicitly_chosen_hidden_system_and_junction_roots_are_read() {
    let mut temp = TempDir::new();
    let marked_root = temp.dir("marked-root");
    let child = temp.file("marked-root/child.jpg", b"c");
    let hidden_child = temp.file("marked-root/hidden-child.jpg", b"h");
    temp.mark(&marked_root, true, true);
    temp.mark(&hidden_child, true, false);
    assert_eq!(scan(&marked_root, false), Ok(vec![child.clone()]));
    assert_eq!(scan(&marked_root, true), Ok(vec![child]));

    let target = temp.dir("target");
    temp.file("target/in-target.jpg", b"t");
    temp.file("target/sub/nested.jpg", b"n");
    let hidden_in_target = temp.file("target/hidden.jpg", b"h");
    temp.mark(&hidden_in_target, true, false);
    let link = temp.join("chosen-link");
    temp.junction(&link, &target);

    assert_eq!(scan(&link, false), Ok(vec![link.join("in-target.jpg")]));
    assert_eq!(
        scan(&link, true),
        Ok(sorted(vec![
            link.join("in-target.jpg"),
            link.join("sub").join("nested.jpg"),
        ])),
        "paths go through the chosen junction, not its target"
    );
}

#[test]
fn invalid_and_denied_roots_have_lasting_failures() {
    use yaw_core::interfaces::FailureCause::{AccessDenied, NotFound};

    let mut temp = TempDir::new();
    let file = temp.file("file.jpg", b"f");
    let denied = temp.dir("denied");
    temp.file("denied/inside.jpg", b"i");
    temp.deny(&denied);
    assert_eq!(
        std::fs::read_dir(&denied)
            .map(|_| ())
            .map_err(|error| error.kind()),
        Err(std::io::ErrorKind::PermissionDenied),
        "the deny entry is in effect"
    );

    for subfolders in [false, true] {
        assert_eq!(scan(&temp.join("missing"), subfolders), Err(lasting(NotFound)));
        assert_eq!(scan(&file, subfolders), Err(lasting(NotFound)));
        assert_eq!(scan(&denied, subfolders), Err(lasting(AccessDenied)));
    }
}

#[test]
fn unreadable_subfolder_does_not_hide_readable_siblings() {
    let mut temp = TempDir::new();
    let root = temp.dir("root");
    let readable = vec![
        temp.file("root/direct.jpg", b"d"),
        temp.file("root/a-sibling/before.jpg", b"b"),
        temp.file("root/z-sibling/after.jpg", b"a"),
    ];
    let denied = temp.dir("root/m-denied");
    temp.file("root/m-denied/sentinel.jpg", b"s");
    temp.deny(&denied);
    assert!(std::fs::read_dir(&denied).is_err(), "the deny entry is in effect");

    assert_eq!(scan(&root, true), Ok(sorted(readable)));
    assert_eq!(scan(&root, false), Ok(vec![root.join("direct.jpg")]));
}

#[test]
fn exists_distinguishes_absence_directories_and_access_failure() {
    use yaw_core::interfaces::FailureCause::AccessDenied;

    let mut temp = TempDir::new();
    let file = temp.file("file.jpg", b"f");
    let folder = temp.dir("folder");
    let denied = temp.dir("denied");
    let hidden_by_deny = temp.file("denied/inside.jpg", b"i");
    temp.deny(&denied);

    assert_eq!(exists(&file), Ok(true));
    assert_eq!(exists(&temp.join("missing.jpg")), Ok(false));
    assert_eq!(exists(&temp.join("missing-folder").join("file.jpg")), Ok(false));
    assert_eq!(exists(&folder), Ok(false), "a folder is not a picture file");
    assert_eq!(exists(&hidden_by_deny), Err(lasting(AccessDenied)));
}

#[test]
fn paths_preserve_utf16_and_reject_embedded_nul() {
    use yaw_core::interfaces::FailureCause::NotFound;

    let temp = TempDir::new();
    // Non-ASCII letters, an astral character (a surrogate pair) and a lone high surrogate.
    let mut root_name: Vec<u16> = "root-\u{e4}\u{65e5}-\u{1f600}-".encode_utf16().collect();
    root_name.push(0xd800);
    let mut file_name: Vec<u16> = "picture-\u{f8}-\u{1f5bc}-".encode_utf16().collect();
    file_name.push(0xd800);
    file_name.extend(".jpg".encode_utf16());
    let root = temp.dir(OsString::from_wide(&root_name));
    let file = temp.file(root.join(OsString::from_wide(&file_name)), b"bytes");
    assert!(root.to_str().is_none(), "the path is not valid Unicode");

    let scanned = scan(&root, true).unwrap();
    assert_eq!(scanned, vec![file.clone()]);
    assert_eq!(
        scanned[0].as_os_str().encode_wide().collect::<Vec<_>>(),
        file.as_os_str().encode_wide().collect::<Vec<_>>(),
        "identical UTF-16"
    );
    assert_eq!(scan(&root, false), Ok(vec![file.clone()]));
    assert_eq!(exists(&file), Ok(true));

    let before = snapshot(temp.path());
    for subfolders in [false, true] {
        assert_eq!(
            scan(&with_nul(&root, "suffix"), subfolders),
            Err(lasting(NotFound))
        );
    }
    assert_eq!(exists(&with_nul(&file, ".jpg")), Ok(false));
    assert_eq!(snapshot(temp.path()), before, "the real prefixes are untouched");
}

#[test]
fn adapter_supports_trait_objects_and_send_sync() {
    use yaw_core::interfaces::FailureCause::NotFound;
    use yaw_core::interfaces::PictureFolder;
    use yaw_windows::folder::WindowsPictureFolder;

    fn send_sync<T: Send + Sync>() {}
    send_sync::<WindowsPictureFolder>();

    let temp = TempDir::new();
    let root = temp.dir("empty-root");
    let mut windows = common::by_default::<WindowsPictureFolder>();
    let folder: &mut dyn PictureFolder = &mut windows;
    assert_eq!(folder.scan(&root, true), Ok(vec![]));
    assert_eq!(folder.exists(&root.join("missing.jpg")), Ok(false));
    assert_eq!(folder.check(&root.join("missing.jpg")), Err(lasting(NotFound)));
}
