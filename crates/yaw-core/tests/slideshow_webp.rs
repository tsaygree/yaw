#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! WebP pictures in a slideshow's list (DESIGN.md §6.3): a `.webp` file is recognized by its
//! extension in any case, and while Windows' WebP decoder doesn't work the WebP items are moved out
//! of the list, keeping the order of the rest, and counted on their own (not with the HDR pictures).
//!
//! The API under test is imported inside each test, so that this file stands alone. All data is
//! synthetic: `/`-separated made-up paths; nothing reads the disk.

use std::path::{Path, PathBuf};

fn paths(names: &[&str]) -> Vec<PathBuf> {
    names
        .iter()
        .map(|name| PathBuf::from(format!("/p/{name}")))
        .collect()
}

#[test]
fn webp_is_recognized_by_extension_in_any_case() {
    use yaw_core::slideshow::{WEBP_EXTENSION, is_webp};

    assert_eq!(WEBP_EXTENSION, "webp");
    for webp in ["/p/a.webp", "/p/B.WEBP", "/p/c.WebP"] {
        assert!(is_webp(Path::new(webp)), "{webp} is WebP");
    }
    for other in ["/p/d.jpg", "/p/e.webp.jpg", "/p/webp", "/p/.webp", "/p/f.jxr"] {
        assert!(!is_webp(Path::new(other)), "{other} is not WebP");
    }
}

#[test]
fn without_webp_moves_webp_out_and_counts_it() {
    use yaw_core::slideshow::pictures;

    let files = paths(&["b.webp", "a.jpg", "c.WEBP", "d.png", "b.webp", "h.jxr"]);

    let all = pictures(files.clone(), false);
    assert_eq!(all.webp_skipped, 0, "pictures() counts no WebP");
    assert_eq!(all.hdr_skipped, 1);
    assert_eq!(all.items, paths(&["a.jpg", "b.webp", "c.WEBP", "d.png"]));

    let without = all.without_webp();
    assert_eq!(
        without.items,
        paths(&["a.jpg", "d.png"]),
        "the rest keeps its order"
    );
    assert_eq!(without.webp_skipped, 2, "the duplicate counts once");
    assert_eq!(without.hdr_skipped, 1, "the HDR count is unchanged");

    let with_hdr = pictures(files, true).without_webp();
    assert_eq!(with_hdr.items, paths(&["a.jpg", "d.png", "h.jxr"]));
    assert_eq!(with_hdr.webp_skipped, 2);
    assert_eq!(with_hdr.hdr_skipped, 0);
}

#[test]
fn without_webp_without_webp_items_changes_nothing() {
    use yaw_core::slideshow::pictures;

    let list = pictures(paths(&["b.png", "a.jpg", "h.jxr"]), false);
    assert_eq!(list.webp_skipped, 0);

    let once = list.clone().without_webp();
    assert_eq!(once, list, "a list without WebP is returned equal");
    let twice = once.clone().without_webp();
    assert_eq!(twice, list, "applying it twice adds 0");
    assert_eq!(twice.webp_skipped, 0);

    let filtered = pictures(paths(&["a.webp", "b.jpg"]), false).without_webp();
    let again = filtered.clone().without_webp();
    assert_eq!(again, filtered, "a filtered list stays the same");
    assert_eq!(again.webp_skipped, 1, "applying it again adds 0");
}
