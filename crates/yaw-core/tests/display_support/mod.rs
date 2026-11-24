//! Shared fixtures of the Displays list tests (DESIGN.md §6.7, §9.5): an engine on the raw fake
//! wallpaper (which reports a layout), places and names of the fake displays, two synthetic picture
//! folders and readers of the snapshot's display views.
//!
//! It names the Displays list's APIs, so only the test targets of that work use it. All data is
//! synthetic: display keys and names are made up, paths are placeholders never touched on disk.

#![allow(dead_code, unused_macros)]

use std::collections::BTreeMap;
use std::path::PathBuf;

use super::engine_support::*;
use yaw_core::appearance::Color;
use yaw_core::config::{Background, Interval};
use yaw_core::contract::{DisplayView, Snapshot};
use yaw_core::interfaces::PictureFormat;
use yaw_core::state::DisplayKey;

/// Start an engine on the world's fakes with the raw fake wallpaper, which reports a layout.
macro_rules! start_raw {
    ($world:expr, $now:expr) => {{
        use yaw_core::engine::{Capabilities, Engine, Platform};
        Engine::start(
            Platform {
                theme: $world.theme.clone(),
                wallpaper: $world.wallpaper.fake.clone(),
                folder: $world.folder.clone(),
                store: $world.store.clone(),
                autostart: Box::new(yaw_core::fakes::FakeAutostart::new()),
            },
            $world.random.clone(),
            Capabilities {
                hdr: $world.hdr,
                ..Capabilities::default()
            },
            &$now,
        )
    }};
}

/// Place `display` on the fake desktop (also for displays that aren't connected).
pub fn place(world: &World, display: &DisplayKey, left: i32, top: i32, width: u32, height: u32) {
    world.wallpaper.fake.set_place(display, left, top, width, height);
}

/// The names the fake displays report.
pub fn names(world: &World, pairs: &[(DisplayKey, &str)]) {
    world.wallpaper.fake.set_names(
        pairs
            .iter()
            .map(|(display, name)| (display.clone(), (*name).to_string()))
            .collect::<BTreeMap<_, _>>(),
    );
}

/// A fourth synthetic display.
pub fn d() -> DisplayKey {
    key("D")
}

/// A display that is never connected and has no entry.
pub fn z() -> DisplayKey {
    key("Z")
}

pub const IPS: &str = "IPS 27";
pub const OLED: &str = "OLED 27";
pub const PORTRAIT: &str = "Portrait 24";

/// A folder with two HDR pictures and one JPEG.
pub const HDR: &str = "C:/Users/you/Pictures/HDR";
/// A folder with three JPEGs.
pub const TRIO: &str = "C:/Users/you/Pictures/Trio";

pub fn hdr(name: &str) -> PathBuf {
    path(&format!("{HDR}/{name}"))
}

pub fn trio(name: &str) -> PathBuf {
    path(&format!("{TRIO}/{name}"))
}

/// Register HDR (aurora.jxr, bloom.jxr, city.jpg; the .jxr files check as JPEG XR) and Trio
/// (p1.jpg, p2.jpg, p3.jpg).
pub fn add_folders(world: &World) {
    world.folder.put(
        &path(HDR),
        vec![hdr("aurora.jxr"), hdr("bloom.jxr"), hdr("city.jpg")],
    );
    world.set_check(&hdr("aurora.jxr"), Ok(PictureFormat::JpegXr));
    world.set_check(&hdr("bloom.jxr"), Ok(PictureFormat::JpegXr));
    world
        .folder
        .put(&path(TRIO), vec![trio("p1.jpg"), trio("p2.jpg"), trio("p3.jpg")]);
}

/// `display`'s view in the snapshot.
pub fn view<'a>(snapshot: &'a Snapshot, display: &DisplayKey) -> &'a DisplayView {
    snapshot
        .displays
        .iter()
        .find(|view| view.key == *display)
        .unwrap_or_else(|| panic!("{display:?} is listed in {:?}", snapshot.displays))
}

/// One listed display as the tests compare it: (number, key, name, connected, size).
pub type ListedRow = (u32, String, Option<String>, bool, Option<(u32, u32)>);

/// (number, key, name, connected, size) of each listed display, in list order.
pub fn listed(snapshot: &Snapshot) -> Vec<ListedRow> {
    snapshot
        .displays
        .iter()
        .map(|view| {
            (
                view.number,
                view.key.0.clone(),
                view.name.clone(),
                view.connected,
                view.size.map(|size| (size.width, size.height)),
            )
        })
        .collect()
}

/// A one-minute, in-order picture slideshow of `folder`.
pub fn slides1(folder: &str) -> Background {
    let mut background = slides_bg(folder);
    background.picture_slideshow.interval_minutes = Interval::new(1).unwrap();
    background
}

/// A one-minute, in-order color slideshow.
pub fn colors1(list: &[Color]) -> Background {
    let mut background = color_slides_bg(list);
    background.color_slideshow.interval_minutes = Interval::new(1).unwrap();
    background
}
