#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! "Don't change" on some displays only (DESIGN.md §5.4, §6.6): the mixed takeover restores just
//! each entering display's own picture, keeps Windows' shared values as saved, protects YAW's and
//! already restored pictures, and says which displays can't be shown (Spotlight, a missing picture,
//! no picture). A "Don't change" period lasts while a connected display's setting is "Don't change",
//! whether YAW changes that display or not.
//!
//! The API under test is imported inside each test and helper, so that this file stands alone while
//! the API does not exist. All data is synthetic: paths use the `C:/Users/you/...` placeholder,
//! display keys are made up, and `exists` is an in-memory closure.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use yaw_core::appearance::{Color, Fit, Theme};
use yaw_core::config::{Background, Config, DisplaySettings, DisplayTheme, Mode, Source};
use yaw_core::interfaces::FailureKind;
use yaw_core::own_background::{ConfiguredPictures, GroupInput};
use yaw_core::problems::{BackgroundSetting, Problem, Problems};
use yaw_core::state::{
    AppliedBackground, DisplayKey, LastApplied, OwnBackground, OwnFallback, WindowsRotation,
};

// ---------------------------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------------------------

const U: &str = "C:/Users/you/Own/mine.jpg";
const U2: &str = "C:/Users/you/Own/other.jpg";
const U3: &str = "C:/Users/you/Own/third.jpg";
const U4: &str = "C:/Users/you/Own/fourth.jpg";
/// A new picture the user set.
const X: &str = "C:/Users/you/Own/new.jpg";
/// YAW's single picture and its slideshow folder.
const P: &str = "C:/Users/you/Pictures/Single/sun.jpg";
const DAY: &str = "C:/Users/you/Pictures/Day";
/// A display's own picture in the other theme.
const Q: &str = "C:/Users/you/Pictures/Mine/moon.jpg";

const SAVED_FIT: Fit = Fit::Center;
const SAVED_COLOR: Color = Color::rgb(0x12, 0x34, 0x56);
const SCREEN_FIT: Fit = Fit::Fill;
const SCREEN_COLOR: Color = Color::WHITE;
const PIC_FIT: Fit = Fit::Fit;
const PIC_FILL: Color = Color::rgb(0x20, 0x21, 0x22);

fn key(name: &str) -> DisplayKey {
    DisplayKey(name.to_owned())
}

fn a() -> DisplayKey {
    key("A")
}

fn b() -> DisplayKey {
    key("B")
}

fn c() -> DisplayKey {
    key("C")
}

fn d() -> DisplayKey {
    key("D")
}

fn e() -> DisplayKey {
    key("E")
}

fn path(text: &str) -> PathBuf {
    PathBuf::from(text)
}

fn day(name: &str) -> PathBuf {
    path(&format!("{DAY}/{name}"))
}

fn pictures(entries: &[(DisplayKey, Option<&str>)]) -> BTreeMap<DisplayKey, Option<PathBuf>> {
    entries
        .iter()
        .map(|(display, picture)| (display.clone(), picture.map(path)))
        .collect()
}

fn saved(entries: &[(DisplayKey, Option<&str>)], rotation: Option<WindowsRotation>) -> OwnBackground {
    OwnBackground {
        pictures: pictures(entries),
        fit: SAVED_FIT,
        color: SAVED_COLOR,
        rotation,
    }
}

fn screen(entries: &[(DisplayKey, Option<PathBuf>)], fit: Fit, color: Color) -> OwnBackground {
    OwnBackground {
        pictures: entries.iter().cloned().collect(),
        fit,
        color,
        rotation: None,
    }
}

fn picture(path: &Path) -> AppliedBackground {
    AppliedBackground::Picture {
        path: path.to_path_buf(),
        fit: PIC_FIT,
        fill: PIC_FILL,
    }
}

fn windows_slideshow() -> WindowsRotation {
    WindowsRotation::Slideshow {
        folder: path("C:/Users/you/Rotation"),
        interval_ms: 600_000,
        shuffle: true,
    }
}

fn own(display: &DisplayKey, theme: Theme) -> BackgroundSetting {
    BackgroundSetting {
        theme,
        display: Some(display.clone()),
    }
}

fn shared(theme: Theme) -> BackgroundSetting {
    BackgroundSetting::shared(theme)
}

/// Light: YAW's single picture P; Dark: a picture slideshow of DAY. Display A's own Dark picture is
/// Q (configured, though A's Dark source is "Don't change").
fn config() -> Config {
    let mut config = Config::default();
    config.light.background.source = Source::Picture;
    config.light.background.mode = Mode::Single;
    config.light.background.picture.path = Some(path(P));
    config.dark.background.source = Source::Picture;
    config.dark.background.mode = Mode::Slideshow;
    config.dark.background.picture_slideshow.folder = Some(path(DAY));
    let mut own_dark = Background::defaults(Theme::Dark);
    own_dark.picture.path = Some(path(Q));
    config.displays.insert(
        a(),
        DisplaySettings {
            name: None,
            light: None,
            dark: Some(DisplayTheme { background: own_dark }),
        },
    );
    config
}

/// An existence answer for every path: true unless listed as missing.
fn exists_except(missing: &[&str]) -> impl FnMut(&Path) -> bool {
    let missing: Vec<PathBuf> = missing.iter().map(|m| path(m)).collect();
    move |p: &Path| !missing.iter().any(|m| m == p)
}

// ---------------------------------------------------------------------------------------------
// unshown
// ---------------------------------------------------------------------------------------------

#[test]
fn unshown_classifies_spotlight_missing_and_empty() {
    use yaw_core::own_background::{Unshown, unshown};

    // Spotlight wins, without asking about any picture.
    let asked = RefCell::new(Vec::new());
    let spotlight = saved(&[(a(), Some(U))], Some(WindowsRotation::Spotlight));
    let result = unshown(&spotlight, &a(), |p: &Path| {
        asked.borrow_mut().push(p.to_path_buf());
        true
    });
    assert_eq!(result, Some(Unshown::Spotlight));
    assert_eq!(
        asked.borrow().clone(),
        Vec::<PathBuf>::new(),
        "no existence probe"
    );

    // The display's own picture exists: it can be shown.
    let mine = saved(&[(a(), Some(U)), (b(), Some(U2))], None);
    assert_eq!(unshown(&mine, &a(), exists_except(&[])), None);

    // Its own picture is missing: exactly that path.
    assert_eq!(
        unshown(&mine, &a(), exists_except(&[U])),
        Some(Unshown::Missing(path(U)))
    );

    // No own picture: the first saved picture, in display order, is the intended one.
    let shared_one = saved(&[(a(), None), (b(), Some(U2)), (c(), Some(U3))], None);
    let asked = RefCell::new(Vec::new());
    let result = unshown(&shared_one, &a(), |p: &Path| {
        asked.borrow_mut().push(p.to_path_buf());
        true
    });
    assert_eq!(result, None);
    assert_eq!(asked.borrow().clone(), vec![path(U2)]);
    assert_eq!(
        unshown(&shared_one, &d(), exists_except(&[U2])),
        Some(Unshown::Missing(path(U2))),
        "a display without an entry uses the first saved picture too"
    );

    // No saved picture anywhere.
    let empty = saved(&[(a(), None), (b(), None)], None);
    assert_eq!(
        unshown(&empty, &a(), exists_except(&[])),
        Some(Unshown::NoPicture)
    );
    let none = saved(&[], None);
    assert_eq!(unshown(&none, &a(), exists_except(&[])), Some(Unshown::NoPicture));

    // Windows' own slideshow is not Spotlight: the pictures decide.
    let rotating = saved(&[(a(), Some(U))], Some(windows_slideshow()));
    assert_eq!(unshown(&rotating, &a(), exists_except(&[])), None);
}

// ---------------------------------------------------------------------------------------------
// take_over_mixed
// ---------------------------------------------------------------------------------------------

#[test]
fn mixed_snapshot_freezes_global_values() {
    use yaw_core::own_background::take_over_mixed;

    let configured = ConfiguredPictures::from_config(&config());
    // D is disconnected; its saved picture stays.
    let saved = saved(
        &[(a(), Some(U)), (b(), Some(U2)), (c(), Some(U3)), (d(), Some(U4))],
        None,
    );
    // A shows YAW's configured P, B (restored earlier) a new picture the user set, C a YAW slideshow
    // picture; Windows' fit, color and rotation differ from the saved ones.
    let mut screen = screen(
        &[
            (a(), Some(path(P))),
            (b(), Some(path(X))),
            (c(), Some(day("a.jpg"))),
        ],
        SCREEN_FIT,
        SCREEN_COLOR,
    );
    screen.rotation = Some(windows_slideshow());
    let last_applied = LastApplied {
        theme: Some(Theme::Light),
        backgrounds: BTreeMap::from([
            (a(), picture(&path(P))),
            (b(), AppliedBackground::Own),
            (c(), picture(&day("a.jpg"))),
        ]),
        ..LastApplied::default()
    };
    let changes = BTreeMap::from([(a(), AppliedBackground::Own), (c(), picture(&day("b.jpg")))]);
    let result = take_over_mixed(
        GroupInput {
            changes: &changes,
            screen: &screen,
            last_applied: &last_applied,
            saved: Some(&saved),
        },
        &configured,
        exists_except(&[]),
    );
    assert_eq!(
        result.snapshot,
        Some(OwnBackground {
            pictures: pictures(&[(a(), Some(U)), (b(), Some(X)), (c(), Some(U3)), (d(), Some(U4))]),
            fit: SAVED_FIT,
            color: SAVED_COLOR,
            rotation: None,
        })
    );
}

#[test]
fn mixed_restore_selects_each_own_target() {
    use yaw_core::own_background::{Unshown, take_over_mixed};

    let configured = ConfiguredPictures::from_config(&config());
    let saved = saved(
        &[(a(), Some(U)), (b(), Some(U2)), (c(), Some(U3)), (d(), Some(U4))],
        None,
    );
    // D is held: it shows YAW's picture and is not among the changes.
    let screen = screen(
        &[
            (a(), Some(day("a.jpg"))),
            (b(), Some(day("b.jpg"))),
            (c(), Some(day("a.jpg"))),
            (d(), Some(day("b.jpg"))),
        ],
        PIC_FIT,
        PIC_FILL,
    );
    let last_applied = LastApplied {
        theme: Some(Theme::Light),
        backgrounds: BTreeMap::from([
            (a(), picture(&day("a.jpg"))),
            (b(), picture(&day("b.jpg"))),
            (c(), picture(&day("a.jpg"))),
            (d(), picture(&day("b.jpg"))),
        ]),
        ..LastApplied::default()
    };
    let changes = BTreeMap::from([
        (a(), AppliedBackground::Own),
        (b(), AppliedBackground::Own),
        (c(), picture(&path(P))),
    ]);
    let input = GroupInput {
        changes: &changes,
        screen: &screen,
        last_applied: &last_applied,
        saved: Some(&saved),
    };

    let result = take_over_mixed(input.clone(), &configured, exists_except(&[]));
    assert_eq!(
        result.restore,
        BTreeMap::from([(a(), path(U)), (b(), path(U2))]),
        "each Own target its own picture; nothing for the YAW target or the held display"
    );
    assert_eq!(result.unshown, BTreeMap::new());
    assert_eq!(result.untouched, BTreeSet::new());
    assert_eq!(result.snapshot, Some(saved.clone()));

    let result = take_over_mixed(input, &configured, exists_except(&[U2]));
    assert_eq!(result.restore, BTreeMap::from([(a(), path(U))]));
    assert_eq!(
        result.unshown,
        BTreeMap::from([(b(), Unshown::Missing(path(U2)))]),
        "only the missing one can't be shown"
    );
    assert_eq!(result.untouched, BTreeSet::new());
    assert_eq!(result.snapshot, Some(saved));
}

#[test]
fn mixed_protects_restored_and_fallback_pictures() {
    use yaw_core::own_background::take_over_mixed;

    let configured = ConfiguredPictures::from_config(&config());
    // A has no saved picture of its own: its intended picture is the first saved one, U2.
    let saved = saved(
        &[(a(), None), (b(), Some(U2)), (c(), Some(U3)), (d(), Some(U4))],
        None,
    );
    // A shows exactly what YAW restored there; B shows the saved color in place of its missing
    // picture; C shows display A's own Dark picture Q (configured); D shows a new picture the user
    // set; E shows YAW's slideshow picture and changes.
    let screen = OwnBackground {
        pictures: BTreeMap::from([
            (a(), Some(path(U2))),
            (b(), None),
            (c(), Some(path(Q))),
            (d(), Some(path(X))),
            (e(), Some(day("a.jpg"))),
        ]),
        fit: SAVED_FIT,
        color: SAVED_COLOR,
        rotation: None,
    };
    let last_applied = LastApplied {
        theme: Some(Theme::Light),
        backgrounds: BTreeMap::from([
            (a(), AppliedBackground::Own),
            (b(), AppliedBackground::Own),
            (c(), AppliedBackground::Own),
            (d(), AppliedBackground::Own),
            (e(), picture(&day("a.jpg"))),
        ]),
        own_missing: BTreeMap::from([(
            b(),
            OwnFallback {
                picture: path(U2),
                color: SAVED_COLOR,
            },
        )]),
        ..LastApplied::default()
    };
    let changes = BTreeMap::from([(e(), picture(&day("b.jpg")))]);
    let result = take_over_mixed(
        GroupInput {
            changes: &changes,
            screen: &screen,
            last_applied: &last_applied,
            saved: Some(&saved),
        },
        &configured,
        exists_except(&[]),
    );
    assert_eq!(
        result.snapshot,
        Some(OwnBackground {
            pictures: pictures(&[(a(), None), (b(), Some(U2)), (c(), Some(U3)), (d(), Some(X)),]),
            fit: SAVED_FIT,
            color: SAVED_COLOR,
            rotation: None,
        }),
        "restored, fallback and configured pictures keep their saved entries; the user's new one is saved"
    );
    assert_eq!(result.restore, BTreeMap::new());
    assert_eq!(result.unshown, BTreeMap::new());
}

#[test]
fn first_mixed_snapshot_reports_untouched() {
    use yaw_core::own_background::take_over_mixed;

    let configured = ConfiguredPictures::from_config(&config());
    // No snapshot yet: A shows the user's picture, B the user's other picture, C no picture.
    let screen = screen(
        &[(a(), Some(path(U))), (b(), Some(path(U2))), (c(), None)],
        SCREEN_FIT,
        SCREEN_COLOR,
    );
    let last_applied = LastApplied::default();
    let changes = BTreeMap::from([
        (a(), AppliedBackground::Own),
        (b(), picture(&path(P))),
        (c(), AppliedBackground::Own),
    ]);
    let result = take_over_mixed(
        GroupInput {
            changes: &changes,
            screen: &screen,
            last_applied: &last_applied,
            saved: None,
        },
        &configured,
        exists_except(&[]),
    );
    assert_eq!(result.snapshot, Some(screen.clone()), "the screen as it is");
    assert_eq!(result.restore, BTreeMap::new(), "nothing to restore");
    assert_eq!(result.unshown, BTreeMap::new(), "no claim about C");
    assert_eq!(
        result.untouched,
        BTreeSet::from([a()]),
        "only A shows its own picture already"
    );
}

// ---------------------------------------------------------------------------------------------
// end_periods
// ---------------------------------------------------------------------------------------------

fn shown(problems: &Problems) -> Vec<Problem> {
    problems.current().cloned().collect()
}

#[test]
fn periods_clear_only_evaluated_ended_settings() {
    use yaw_core::own_background::end_periods;

    let mut problems = Problems::default();
    let recorded = [
        // The other theme's periods end.
        Problem::SpotlightWasOn(shared(Theme::Dark)),
        Problem::OwnPictureMissing(own(&c(), Theme::Dark)),
        // Evaluated and still "Don't change": stays.
        Problem::OwnPictureMissing(own(&a(), Theme::Light)),
        // Evaluated, no longer "Don't change": ends.
        Problem::SpotlightWasOn(own(&b(), Theme::Light)),
        Problem::OwnPictureMissing(shared(Theme::Light)),
        // Not evaluated (a disconnected display's own setting): stays.
        Problem::OwnPictureMissing(own(&c(), Theme::Light)),
        // Not an own-background problem: untouched.
        Problem::FolderMissing(own(&b(), Theme::Light)),
    ];
    for problem in &recorded {
        problems.record(problem.clone(), FailureKind::Lasting);
    }
    end_periods(
        &mut problems,
        Theme::Light,
        &[
            own(&a(), Theme::Light),
            own(&b(), Theme::Light),
            shared(Theme::Light),
        ],
        &[own(&a(), Theme::Light)],
    );
    let left = shown(&problems);
    let expected = [
        Problem::OwnPictureMissing(own(&a(), Theme::Light)),
        Problem::OwnPictureMissing(own(&c(), Theme::Light)),
        Problem::FolderMissing(own(&b(), Theme::Light)),
    ];
    for problem in &expected {
        assert!(left.contains(problem), "{problem:?} stays in {left:?}");
    }
    assert_eq!(left.len(), expected.len(), "{left:?}");
}

#[test]
fn held_own_period_is_active() {
    use yaw_core::own_background::end_periods;

    let mut problems = Problems::default();
    // A: a held display restored earlier (finished Own); B: a held display still pending; the
    // shared setting is evaluated but its displays no longer use "Don't change".
    problems.record(
        Problem::SpotlightWasOn(own(&a(), Theme::Light)),
        FailureKind::Lasting,
    );
    problems.record(
        Problem::OwnPictureMissing(own(&b(), Theme::Light)),
        FailureKind::Lasting,
    );
    problems.record(
        Problem::SpotlightWasOn(shared(Theme::Light)),
        FailureKind::Lasting,
    );
    let first = problems.take_notifications(false);
    assert_eq!(first.len(), 3);

    let evaluated = [
        own(&a(), Theme::Light),
        own(&b(), Theme::Light),
        shared(Theme::Light),
    ];
    let active = [own(&a(), Theme::Light), own(&b(), Theme::Light)];
    end_periods(&mut problems, Theme::Light, &evaluated, &active);
    assert_eq!(
        shown(&problems),
        vec![
            Problem::SpotlightWasOn(own(&a(), Theme::Light)),
            Problem::OwnPictureMissing(own(&b(), Theme::Light)),
        ]
    );

    // Recording a retained problem again is not a new appearance.
    problems.record(
        Problem::SpotlightWasOn(own(&a(), Theme::Light)),
        FailureKind::Lasting,
    );
    end_periods(&mut problems, Theme::Light, &evaluated, &active);
    assert_eq!(problems.take_notifications(false), Vec::<Problem>::new());
    assert_eq!(shown(&problems).len(), 2);
}
