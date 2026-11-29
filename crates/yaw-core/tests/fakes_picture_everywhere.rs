#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! One picture on every display (DESIGN.md §4, §5.3): the fake wallpaper's
//! `set_picture_everywhere` logs the call first, then sets the picture on every connected display (as
//! Windows' null monitor ID does) and stops rotation, keeping the fit and the color. It refuses an
//! unknown display and takes scripted failures without changing anything, and an empty list changes
//! nothing. The provided default of an implementation without the call sets the picture on each listed
//! display in turn and stops at the first failure.
//!
//! The new interface is imported inside each test. All data is synthetic: display keys are made up,
//! paths are placeholders that are never touched on disk.

use std::path::{Path, PathBuf};

use yaw_core::appearance::{Color, Fit};
use yaw_core::fakes::FakeWallpaper;
use yaw_core::interfaces::{Failure, FailureCause};
use yaw_core::state::{DisplayKey, OwnBackground, WindowsRotation};

fn key(name: &str) -> DisplayKey {
    DisplayKey(name.to_string())
}

/// Connected displays `keys`, each showing a placeholder picture, with Windows' slideshow on.
fn desktop(keys: &[&str]) -> OwnBackground {
    OwnBackground {
        pictures: keys
            .iter()
            .map(|name| (key(name), Some(PathBuf::from(format!("C:/pictures/{name}.jpg")))))
            .collect(),
        fit: Fit::Center,
        color: Color::rgb(0x12, 0x34, 0x56),
        rotation: Some(WindowsRotation::Slideshow {
            folder: "C:/pictures".into(),
            interval_ms: 60_000,
            shuffle: false,
        }),
    }
}

fn picture() -> PathBuf {
    PathBuf::from("C:/pictures/Day/span.jpg")
}

/// A wallpaper that forwards only the required methods, so it uses the provided default.
struct PerDisplay(FakeWallpaper);

impl yaw_core::interfaces::Wallpaper for PerDisplay {
    fn displays(&mut self) -> Result<Vec<DisplayKey>, Failure> {
        yaw_core::interfaces::Wallpaper::displays(&mut self.0)
    }

    fn current(&mut self) -> Result<OwnBackground, Failure> {
        yaw_core::interfaces::Wallpaper::current(&mut self.0)
    }

    fn set_picture(&mut self, display: &DisplayKey, picture: &Path) -> Result<(), Failure> {
        yaw_core::interfaces::Wallpaper::set_picture(&mut self.0, display, picture)
    }

    fn clear_picture(&mut self, display: &DisplayKey) -> Result<(), Failure> {
        yaw_core::interfaces::Wallpaper::clear_picture(&mut self.0, display)
    }

    fn set_fit(&mut self, fit: Fit) -> Result<(), Failure> {
        yaw_core::interfaces::Wallpaper::set_fit(&mut self.0, fit)
    }

    fn set_color(&mut self, color: Color) -> Result<(), Failure> {
        yaw_core::interfaces::Wallpaper::set_color(&mut self.0, color)
    }

    fn start_rotation(&mut self, rotation: &WindowsRotation) -> Result<(), Failure> {
        yaw_core::interfaces::Wallpaper::start_rotation(&mut self.0, rotation)
    }
}

#[test]
fn the_fake_sets_every_connected_display() {
    use yaw_core::fakes::{Call, CallLog};
    use yaw_core::interfaces::Wallpaper;

    let log = CallLog::new();
    let before = desktop(&["A", "B"]);
    let mut wallpaper = FakeWallpaper::new(&log, before.clone());

    assert_eq!(
        wallpaper.set_picture_everywhere(&[key("A"), key("B")], &picture()),
        Ok(())
    );
    assert_eq!(
        log.calls(),
        vec![Call::SetPictureEverywhere {
            displays: vec![key("A"), key("B")],
            picture: picture(),
        }]
    );
    let after = wallpaper.desktop();
    assert_eq!(after.pictures.get(&key("A")), Some(&Some(picture())));
    assert_eq!(after.pictures.get(&key("B")), Some(&Some(picture())));
    assert_eq!(after.rotation, None, "rotation stops");
    assert_eq!(after.fit, before.fit, "the fit is unchanged");
    assert_eq!(after.color, before.color, "the color is unchanged");
}

#[test]
fn the_fake_sets_displays_it_was_not_given() {
    use yaw_core::fakes::CallLog;
    use yaw_core::interfaces::Wallpaper;

    let log = CallLog::new();
    let mut wallpaper = FakeWallpaper::new(&log, desktop(&["A", "B"]));

    assert_eq!(wallpaper.set_picture_everywhere(&[key("A")], &picture()), Ok(()));
    let after = wallpaper.desktop();
    assert_eq!(after.pictures.get(&key("A")), Some(&Some(picture())));
    assert_eq!(
        after.pictures.get(&key("B")),
        Some(&Some(picture())),
        "B shows it too, as Windows' null monitor ID does"
    );
}

#[test]
fn the_fake_refuses_an_unknown_display_without_a_change() {
    use yaw_core::fakes::{Call, CallLog};
    use yaw_core::interfaces::Wallpaper;

    let log = CallLog::new();
    let before = desktop(&["A", "B"]);
    let mut wallpaper = FakeWallpaper::new(&log, before.clone());

    assert_eq!(
        wallpaper.set_picture_everywhere(&[key("A"), key("C")], &picture()),
        Err(Failure::lasting(FailureCause::NotFound))
    );
    assert_eq!(
        log.calls(),
        vec![Call::SetPictureEverywhere {
            displays: vec![key("A"), key("C")],
            picture: picture(),
        }],
        "the call is logged"
    );
    assert_eq!(wallpaper.desktop(), before, "nothing changed, rotation included");
}

#[test]
fn the_fake_takes_a_scripted_failure_without_a_change() {
    use yaw_core::fakes::{Call, CallLog, Op};
    use yaw_core::interfaces::Wallpaper;

    let log = CallLog::new();
    let before = desktop(&["A", "B"]);
    let mut wallpaper = FakeWallpaper::new(&log, before.clone());
    log.fail_next(
        Op::SetPictureEverywhere,
        Failure::short_lived(FailureCause::NotReady),
    );

    assert_eq!(
        wallpaper.set_picture_everywhere(&[key("A"), key("B")], &picture()),
        Err(Failure::short_lived(FailureCause::NotReady))
    );
    assert_eq!(
        log.calls(),
        vec![Call::SetPictureEverywhere {
            displays: vec![key("A"), key("B")],
            picture: picture(),
        }],
        "the call is logged"
    );
    assert_eq!(wallpaper.desktop(), before, "nothing changed");

    assert_eq!(
        wallpaper.set_picture_everywhere(&[key("A"), key("B")], &picture()),
        Ok(()),
        "the next call succeeds"
    );
}

#[test]
fn the_fake_changes_nothing_for_no_displays() {
    use yaw_core::fakes::{Call, CallLog};
    use yaw_core::interfaces::Wallpaper;

    let log = CallLog::new();
    let before = desktop(&["A", "B"]);
    let mut wallpaper = FakeWallpaper::new(&log, before.clone());

    assert_eq!(wallpaper.set_picture_everywhere(&[], &picture()), Ok(()));
    assert_eq!(
        log.calls(),
        vec![Call::SetPictureEverywhere {
            displays: Vec::new(),
            picture: picture(),
        }],
        "the call is logged"
    );
    assert_eq!(wallpaper.desktop(), before, "nothing changed");
}

#[test]
fn the_default_sets_each_display_in_turn() {
    use yaw_core::fakes::{Call, CallLog};
    use yaw_core::interfaces::Wallpaper;

    let log = CallLog::new();
    let fake = FakeWallpaper::new(&log, desktop(&["A", "B"]));
    let mut wallpaper = PerDisplay(fake.clone());

    assert_eq!(
        wallpaper.set_picture_everywhere(&[key("A"), key("B")], &picture()),
        Ok(())
    );
    assert_eq!(
        log.calls(),
        vec![
            Call::SetPicture {
                display: key("A"),
                picture: picture(),
            },
            Call::SetPicture {
                display: key("B"),
                picture: picture(),
            },
        ]
    );
    let after = fake.desktop();
    assert_eq!(after.pictures.get(&key("A")), Some(&Some(picture())));
    assert_eq!(after.pictures.get(&key("B")), Some(&Some(picture())));
}

#[test]
fn the_default_stops_at_the_first_failure() {
    use yaw_core::fakes::{Call, CallLog, Op};
    use yaw_core::interfaces::Wallpaper;

    let log = CallLog::new();
    let before = desktop(&["A", "B"]);
    let fake = FakeWallpaper::new(&log, before.clone());
    let mut wallpaper = PerDisplay(fake.clone());
    log.fail_next(Op::SetPicture, Failure::lasting(FailureCause::Unsupported));

    assert_eq!(
        wallpaper.set_picture_everywhere(&[key("A"), key("B")], &picture()),
        Err(Failure::lasting(FailureCause::Unsupported))
    );
    assert_eq!(
        log.calls(),
        vec![Call::SetPicture {
            display: key("A"),
            picture: picture(),
        }]
    );
    assert_eq!(
        fake.desktop().pictures.get(&key("B")),
        before.pictures.get(&key("B")),
        "B still shows its picture"
    );
}

#[test]
fn the_default_changes_nothing_for_no_displays() {
    use yaw_core::fakes::{Call, CallLog};
    use yaw_core::interfaces::Wallpaper;

    let log = CallLog::new();
    let mut wallpaper = PerDisplay(FakeWallpaper::new(&log, desktop(&["A", "B"])));

    assert_eq!(wallpaper.set_picture_everywhere(&[], &picture()), Ok(()));
    assert_eq!(log.calls(), Vec::<Call>::new());
}
