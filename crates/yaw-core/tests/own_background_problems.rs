#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Problems of the user's own background (DESIGN.md §5.4, §4.5): a restore whose snapshot had
//! Windows Spotlight on records SpotlightWasOn, a missing saved picture records OwnPictureMissing,
//! each at the restored display's background setting, and both clear when no display using that
//! setting is in "Don't change" any more.
//!
//! The functions under test are imported inside each test and helper, so that this file stands
//! alone. All data is synthetic: paths use the `C:\Users\you\...` placeholder, display keys are made
//! up, and the `exists` predicate is an in-memory closure. Nothing reads files or the desktop.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use yaw_core::appearance::{Color, Fit, Theme};
use yaw_core::interfaces::FailureKind;
use yaw_core::own_background::Takeover;
use yaw_core::problems::{Action, BackgroundSetting, Check, Problem, Problems, Setting};
use yaw_core::state::{AppliedBackground, DisplayKey, OwnBackground, WindowsRotation};

// ---------------------------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------------------------

fn key(name: &str) -> DisplayKey {
    DisplayKey(name.to_owned())
}

fn pic(name: &str) -> PathBuf {
    PathBuf::from(format!(r"C:\Users\you\Pictures\{name}.jpg"))
}

/// The shared color of the saved snapshots.
const SAVED_COLOR: Color = Color::rgb(0x11, 0x22, 0x33);
/// The shared color on screen when the user (or Windows) set it.
const SCREEN_COLOR: Color = Color::rgb(0x99, 0x88, 0x77);

fn yaw_picture(name: &str) -> AppliedBackground {
    AppliedBackground::Picture {
        path: pic(name),
        fit: Fit::Fill,
        fill: Color::BLACK,
    }
}

fn applied(entries: &[(&str, AppliedBackground)]) -> BTreeMap<DisplayKey, AppliedBackground> {
    entries
        .iter()
        .map(|(name, background)| (key(name), background.clone()))
        .collect()
}

fn applied_on(names: &[&str], background: &AppliedBackground) -> BTreeMap<DisplayKey, AppliedBackground> {
    names.iter().map(|name| (key(name), background.clone())).collect()
}

fn background(
    entries: &[(&str, Option<&str>)],
    fit: Fit,
    color: Color,
    rotation: Option<WindowsRotation>,
) -> OwnBackground {
    OwnBackground {
        pictures: entries
            .iter()
            .map(|(name, picture)| (key(name), picture.map(pic)))
            .collect(),
        fit,
        color,
        rotation,
    }
}

/// A saved snapshot with shared values that differ from every screen in these tests.
fn saved(entries: &[(&str, Option<&str>)], rotation: Option<WindowsRotation>) -> OwnBackground {
    background(entries, Fit::Center, SAVED_COLOR, rotation)
}

/// A screen showing the given pictures, with values YAW never applied and no rotation.
fn screen(entries: &[(&str, Option<&str>)]) -> OwnBackground {
    background(entries, Fit::Stretch, SCREEN_COLOR, None)
}

fn slideshow() -> WindowsRotation {
    WindowsRotation::Slideshow {
        folder: PathBuf::from(r"C:\Users\you\Pictures\Rotation"),
        interval_ms: 600_000,
        shuffle: true,
    }
}

fn shared(theme: Theme) -> BackgroundSetting {
    BackgroundSetting::shared(theme)
}

fn on(theme: Theme, name: &str) -> BackgroundSetting {
    BackgroundSetting {
        theme,
        display: Some(key(name)),
    }
}

fn shown(problems: &Problems) -> Vec<Problem> {
    problems.current().cloned().collect()
}

/// `take_over` with an `exists` predicate that answers from `absent` and records every query.
fn take_over_recording(
    changes: &BTreeMap<DisplayKey, AppliedBackground>,
    screen: &OwnBackground,
    last_applied: &BTreeMap<DisplayKey, AppliedBackground>,
    saved: Option<&OwnBackground>,
    absent: &[&str],
) -> (Takeover, Vec<PathBuf>) {
    use yaw_core::own_background::take_over;

    let absent: BTreeSet<PathBuf> = absent.iter().map(|name| pic(name)).collect();
    let mut queried = Vec::new();
    let takeover = take_over(changes, screen, last_applied, saved, |path: &Path| {
        queried.push(path.to_path_buf());
        !absent.contains(path)
    });
    (takeover, queried)
}

/// The takeover entering "Don't change" on d1 and d2 from YAW's A, with the saved snapshot
/// d1=o1, d2=o2 and the given rotation; `absent` lists the saved pictures that are gone.
fn own_restore(rotation: Option<WindowsRotation>, absent: &[&str]) -> (Takeover, Vec<PathBuf>) {
    let last = applied_on(&["d1", "d2"], &yaw_picture("A"));
    let on_screen = screen(&[("d1", Some("A")), ("d2", Some("A"))]);
    let changes = applied_on(&["d1", "d2"], &AppliedBackground::Own);
    let s = saved(&[("d1", Some("o1")), ("d2", Some("o2"))], rotation);
    take_over_recording(&changes, &on_screen, &last, Some(&s), absent)
}

/// A real Spotlight restore of d1 and d2.
fn spotlight_restore() -> Takeover {
    let (takeover, _) = own_restore(Some(WindowsRotation::Spotlight), &[]);
    takeover
}

/// `record_problems` with a mapping that records which displays it was asked about.
fn record_mapped(
    takeover: &Takeover,
    problems: &mut Problems,
    setting: impl Fn(&DisplayKey) -> BackgroundSetting,
) -> Vec<DisplayKey> {
    use yaw_core::own_background::record_problems;

    let mut asked = Vec::new();
    record_problems(takeover, problems, |display: &DisplayKey| {
        asked.push(display.clone());
        setting(display)
    });
    asked
}

/// `clear_ended_periods` with a mapping that records which displays it was asked about.
fn clear_mapped(
    desired: &BTreeMap<DisplayKey, AppliedBackground>,
    problems: &mut Problems,
    setting: impl Fn(&DisplayKey) -> BackgroundSetting,
) -> Vec<DisplayKey> {
    use yaw_core::own_background::clear_ended_periods;

    let mut asked = Vec::new();
    clear_ended_periods(desired, problems, |display: &DisplayKey| {
        asked.push(display.clone());
        setting(display)
    });
    asked
}

// ---------------------------------------------------------------------------------------------
// Recording a restore's problems
// ---------------------------------------------------------------------------------------------

#[test]
fn spotlight_restore_records_one_problem_per_setting() {
    let takeover = spotlight_restore();

    // Shared settings: both displays collapse into one problem, shown at once.
    let mut problems = Problems::default();
    let asked = record_mapped(&takeover, &mut problems, |_| shared(Theme::Dark));
    assert_eq!(asked, vec![key("d1"), key("d2")]);
    let spotlight = Problem::SpotlightWasOn(shared(Theme::Dark));
    assert_eq!(shown(&problems), vec![spotlight.clone()]);
    assert_eq!(spotlight.setting(), Setting::Background(shared(Theme::Dark)));
    assert_eq!(
        spotlight.text(),
        "Windows spotlight was on. Turn it back on in Settings."
    );
    assert_eq!(spotlight.action(), Some(Action::OpenBackgroundSettings));
    assert_eq!(
        spotlight.action().map(|action| action.label()),
        Some("Open Settings")
    );
    assert_eq!(problems.take_notifications(false), vec![spotlight.clone()]);
    assert_eq!(problems.take_notifications(false), Vec::<Problem>::new());

    // The same restore again: still one problem, no new notification.
    record_mapped(&takeover, &mut problems, |_| shared(Theme::Dark));
    assert_eq!(shown(&problems), vec![spotlight]);
    assert_eq!(problems.take_notifications(false), Vec::<Problem>::new());

    // Display settings: one problem per display, in key order, each notified once.
    let mut problems = Problems::default();
    let asked = record_mapped(&takeover, &mut problems, |display| BackgroundSetting {
        theme: Theme::Dark,
        display: Some(display.clone()),
    });
    assert_eq!(asked, vec![key("d1"), key("d2")]);
    let expected = vec![
        Problem::SpotlightWasOn(on(Theme::Dark, "d1")),
        Problem::SpotlightWasOn(on(Theme::Dark, "d2")),
    ];
    assert_eq!(shown(&problems), expected);
    assert_eq!(problems.take_notifications(false), expected);
    assert_eq!(problems.take_notifications(false), Vec::<Problem>::new());
}

#[test]
fn spotlight_restore_records_no_missing_picture_problem() {
    let (takeover, queried) = own_restore(Some(WindowsRotation::Spotlight), &["o1"]);
    let restore = takeover.restore.as_ref().expect("a restore");
    assert_eq!(restore.missing, BTreeMap::new());
    assert_eq!(queried, Vec::<PathBuf>::new());

    let mut problems = Problems::default();
    record_mapped(&takeover, &mut problems, |_| shared(Theme::Dark));

    assert_eq!(
        shown(&problems),
        vec![Problem::SpotlightWasOn(shared(Theme::Dark))]
    );
    assert!(
        !shown(&problems)
            .iter()
            .any(|problem| matches!(problem, Problem::OwnPictureMissing(_))),
        "{:?}",
        shown(&problems)
    );
}

#[test]
fn missing_own_picture_records_its_problem_without_rotation() {
    // o1 is missing: no display shows a picture (a color can't show next to one), so every
    // display of the group waits for its saved picture (DESIGN.md §5.4).
    let (takeover, _) = own_restore(None, &["o1"]);
    let restore = takeover.restore.as_ref().expect("a restore");
    assert_eq!(
        restore.missing,
        BTreeMap::from([(key("d1"), pic("o1")), (key("d2"), pic("o2"))])
    );

    // Display settings: each waiting display is mapped and has its own problem.
    let mut problems = Problems::default();
    let asked = record_mapped(&takeover, &mut problems, |display| BackgroundSetting {
        theme: Theme::Dark,
        display: Some(display.clone()),
    });
    assert_eq!(asked, vec![key("d1"), key("d2")]);
    assert_eq!(
        shown(&problems),
        vec![
            Problem::OwnPictureMissing(on(Theme::Dark, "d1")),
            Problem::OwnPictureMissing(on(Theme::Dark, "d2")),
        ]
    );

    // Shared settings: one problem, shown at once, with no button, notified once.
    let mut problems = Problems::default();
    let asked = record_mapped(&takeover, &mut problems, |_| shared(Theme::Dark));
    assert_eq!(asked, vec![key("d1"), key("d2")]);
    let missing = Problem::OwnPictureMissing(shared(Theme::Dark));
    assert_eq!(shown(&problems), vec![missing.clone()]);
    assert_eq!(missing.action(), None);
    assert_eq!(problems.take_notifications(false), vec![missing]);
    assert_eq!(problems.take_notifications(false), Vec::<Problem>::new());

    // A slideshow drops the missing picture without a problem and stays a slideshow.
    let (takeover, _) = own_restore(Some(slideshow()), &["o1"]);
    let restore = takeover.restore.as_ref().expect("a restore");
    assert_eq!(restore.missing, BTreeMap::new());
    assert_eq!(restore.background.rotation, Some(slideshow()));
    assert_eq!(
        takeover
            .snapshot
            .as_ref()
            .map(|snapshot| snapshot.rotation.clone()),
        Some(Some(slideshow()))
    );
    let mut problems = Problems::default();
    let asked = record_mapped(&takeover, &mut problems, |_| shared(Theme::Dark));
    assert_eq!(asked, Vec::<DisplayKey>::new());
    assert_eq!(problems, Problems::default());
}

#[test]
fn takeovers_without_fallback_record_nothing() {
    // A YAW picture replaces YAW's A, from a saved Spotlight snapshot: no restore.
    let spotlight_saved = saved(
        &[("d1", Some("o1")), ("d2", Some("o2"))],
        Some(WindowsRotation::Spotlight),
    );
    let (picture_change, _) = take_over_recording(
        &applied_on(&["d1", "d2"], &yaw_picture("B")),
        &screen(&[("d1", Some("A")), ("d2", Some("A"))]),
        &applied_on(&["d1", "d2"], &yaw_picture("A")),
        Some(&spotlight_saved),
        &[],
    );
    assert_eq!(picture_change.restore, None);

    // An ordinary restore with every saved picture present.
    let (ordinary, _) = own_restore(None, &[]);
    let restore = ordinary.restore.as_ref().expect("a restore");
    assert_eq!(restore.missing, BTreeMap::new());

    // "Don't change" with no snapshot: no restore.
    let (no_snapshot, _) = take_over_recording(
        &applied_on(&["d1", "d2"], &AppliedBackground::Own),
        &screen(&[("d1", Some("o1")), ("d2", Some("o2"))]),
        &BTreeMap::new(),
        None,
        &[],
    );
    assert_eq!(no_snapshot.restore, None);

    for takeover in [picture_change, ordinary, no_snapshot] {
        let mut problems = Problems::default();
        problems.record(Problem::ThemeNotApplied, FailureKind::Lasting);
        let before = problems.clone();

        let asked = record_mapped(&takeover, &mut problems, |_| shared(Theme::Dark));

        assert_eq!(asked, Vec::<DisplayKey>::new(), "{takeover:?}");
        assert_eq!(problems, before, "{takeover:?}");
    }
}

// ---------------------------------------------------------------------------------------------
// Clearing problems when a "Don't change" period ends
// ---------------------------------------------------------------------------------------------

#[test]
fn period_end_clears_only_ended_own_background_problems() {
    let mut problems = Problems::default();
    record_mapped(&spotlight_restore(), &mut problems, |_| shared(Theme::Dark));
    problems.record(Problem::ThemeNotApplied, FailureKind::Lasting);
    problems.record(Problem::FolderEmpty(shared(Theme::Light)), FailureKind::Lasting);
    problems.record(
        Problem::OwnPictureMissing(on(Theme::Light, "d3")),
        FailureKind::Lasting,
    );
    // An unrelated check still counting short-lived failures: hidden.
    let wallpaper = Problem::WallpaperNotApplied(on(Theme::Light, "d3"));
    problems.record(wallpaper.clone(), FailureKind::ShortLived);
    problems.record(wallpaper.clone(), FailureKind::ShortLived);

    let spotlight = Problem::SpotlightWasOn(shared(Theme::Dark));
    let folder_empty = Problem::FolderEmpty(shared(Theme::Light));

    // Dark's shared setting is still in "Don't change": only Light,d3's own-background problem ends.
    let mut expected = problems.clone();
    expected.clear(&Check::OwnBackground(on(Theme::Light, "d3")));
    let asked = clear_mapped(
        &applied_on(&["d1", "d2"], &AppliedBackground::Own),
        &mut problems,
        |_| shared(Theme::Dark),
    );
    assert_eq!(asked, vec![key("d1"), key("d2")]);
    assert_eq!(problems, expected);
    assert_eq!(
        shown(&problems),
        vec![spotlight.clone(), Problem::ThemeNotApplied, folder_empty.clone()]
    );

    // One Own display keeps the setting active; the Picture display is not mapped.
    let asked = clear_mapped(
        &applied(&[("d1", AppliedBackground::Own), ("d2", yaw_picture("B"))]),
        &mut problems,
        |_| shared(Theme::Dark),
    );
    assert_eq!(asked, vec![key("d1")]);
    assert_eq!(problems, expected);

    // Only pictures under Light: Dark's period has ended.
    expected.clear(&Check::OwnBackground(shared(Theme::Dark)));
    let asked = clear_mapped(
        &applied_on(&["d1", "d2"], &yaw_picture("B")),
        &mut problems,
        |_| shared(Theme::Light),
    );
    assert_eq!(asked, Vec::<DisplayKey>::new());
    assert_eq!(problems, expected);
    assert_eq!(
        shown(&problems),
        vec![Problem::ThemeNotApplied, folder_empty.clone()]
    );

    // Notifications: only the unrelated lasting problems, never a cleared own-background one.
    assert_eq!(
        problems.take_notifications(false),
        vec![Problem::ThemeNotApplied, folder_empty.clone()]
    );

    // The hidden check kept its count: its third short-lived failure shows it.
    problems.record(wallpaper.clone(), FailureKind::ShortLived);
    assert_eq!(
        shown(&problems),
        vec![Problem::ThemeNotApplied, folder_empty, wallpaper.clone()]
    );
    assert_eq!(problems.take_notifications(false), vec![wallpaper]);
}

/// A pure model of the desktop, the state YAW keeps and its problems, in the engine's order:
/// clear ended periods, derive changes, take over, apply, record successes, record problems.
#[derive(Debug, Clone)]
struct Desk {
    screen: OwnBackground,
    last: BTreeMap<DisplayKey, AppliedBackground>,
    saved: Option<OwnBackground>,
    problems: Problems,
}

impl Desk {
    /// YAW wants `desired` in `theme`, whose shared background settings every display uses.
    fn evaluate(
        &mut self,
        desired: &BTreeMap<DisplayKey, AppliedBackground>,
        theme: Theme,
    ) -> Option<Takeover> {
        use yaw_core::own_background::{changes, clear_ended_periods, record_problems, take_over};

        clear_ended_periods(desired, &mut self.problems, |_: &DisplayKey| {
            BackgroundSetting::shared(theme)
        });
        let changed = changes(desired, &self.last);
        if changed.is_empty() {
            return None;
        }
        let takeover = take_over(
            &changed,
            &self.screen,
            &self.last,
            self.saved.as_ref(),
            |_: &Path| true,
        );
        self.saved.clone_from(&takeover.snapshot);
        if let Some(restore) = &takeover.restore {
            for (display, picture) in &restore.background.pictures {
                self.screen.pictures.insert(display.clone(), picture.clone());
            }
            self.screen.fit = restore.background.fit;
            self.screen.color = restore.background.color;
            self.screen.rotation.clone_from(&restore.background.rotation);
        }
        for (display, background) in changed {
            match background.clone() {
                AppliedBackground::Picture { path, fit, fill } => {
                    self.screen.pictures.insert(display.clone(), Some(path));
                    self.screen.fit = fit;
                    self.screen.color = fill;
                    self.screen.rotation = None;
                }
                AppliedBackground::Color { value } => {
                    self.screen.pictures.insert(display.clone(), None);
                    self.screen.color = value;
                    self.screen.rotation = None;
                }
                AppliedBackground::Own => {}
            }
            self.last.insert(display, background);
        }
        record_problems(&takeover, &mut self.problems, |_: &DisplayKey| {
            BackgroundSetting::shared(theme)
        });
        Some(takeover)
    }
}

#[test]
fn spotlight_cycle_shows_problem_once_unless_turned_back_on() {
    let light = applied(&[("d1", yaw_picture("A"))]);
    let dark = applied(&[("d1", AppliedBackground::Own)]);
    let spotlight = Problem::SpotlightWasOn(shared(Theme::Dark));
    let user_spotlight = background(
        &[("d1", Some("S1"))],
        Fit::Stretch,
        SCREEN_COLOR,
        Some(WindowsRotation::Spotlight),
    );
    let yaw_on_screen = background(&[("d1", Some("A"))], Fit::Fill, Color::BLACK, None);
    let mut desk = Desk {
        screen: user_spotlight.clone(),
        last: BTreeMap::new(),
        saved: None,
        problems: Problems::default(),
    };

    // 1. Light: YAW's picture; the user's Spotlight background is saved, no problem.
    let takeover = desk.evaluate(&light, Theme::Light).expect("a takeover");
    assert_eq!(takeover.restore, None);
    assert_eq!(desk.saved, Some(user_spotlight.clone()));
    assert_eq!(desk.screen, yaw_on_screen);
    assert_eq!(shown(&desk.problems), Vec::<Problem>::new());

    // 2. Dark, "Don't change": the saved color with no picture and no rotation; the snapshot still
    //    records Spotlight; one problem, notified once.
    desk.evaluate(&dark, Theme::Dark).expect("a takeover");
    let saved_color = background(&[("d1", None)], Fit::Stretch, SCREEN_COLOR, None);
    assert_eq!(desk.screen, saved_color);
    assert_eq!(desk.saved, Some(user_spotlight.clone()));
    assert_eq!(shown(&desk.problems), vec![spotlight.clone()]);
    assert_eq!(desk.problems.take_notifications(false), vec![spotlight.clone()]);
    assert_eq!(desk.problems.take_notifications(false), Vec::<Problem>::new());
    let first_own_period = desk.clone();

    // 3. Light: Dark's period ends and its problem clears; the saved color on screen becomes the
    //    new snapshot, without a rotation.
    desk.evaluate(&light, Theme::Light).expect("a takeover");
    assert_eq!(shown(&desk.problems), Vec::<Problem>::new());
    assert_eq!(desk.problems.take_notifications(false), Vec::<Problem>::new());
    assert_eq!(desk.saved, Some(saved_color.clone()));
    assert_eq!(desk.screen, yaw_on_screen);

    // 4. Dark again: the saved color, and no Spotlight problem.
    let takeover = desk.evaluate(&dark, Theme::Dark).expect("a takeover");
    assert_eq!(
        takeover.restore.as_ref().map(|restore| restore.missing.clone()),
        Some(BTreeMap::new())
    );
    assert_eq!(desk.screen, saved_color);
    assert_eq!(desk.saved, Some(saved_color));
    assert_eq!(shown(&desk.problems), Vec::<Problem>::new());
    assert_eq!(desk.problems.take_notifications(false), Vec::<Problem>::new());

    // Instead, during the first "Don't change" period the user turns Spotlight back on.
    let mut desk = first_own_period;
    let user_again = background(
        &[("d1", Some("S2"))],
        Fit::Fill,
        SCREEN_COLOR,
        Some(WindowsRotation::Spotlight),
    );
    desk.screen = user_again.clone();
    // "Don't change" goes on: nothing is restored and the user's Spotlight stays.
    assert_eq!(desk.evaluate(&dark, Theme::Dark), None);
    assert_eq!(desk.screen, user_again);
    assert_eq!(shown(&desk.problems), vec![spotlight.clone()]);

    // Light captures the user's Spotlight background and ends Dark's period.
    desk.evaluate(&light, Theme::Light).expect("a takeover");
    assert_eq!(desk.saved, Some(user_again));
    assert_eq!(desk.screen, yaw_on_screen);
    assert_eq!(shown(&desk.problems), Vec::<Problem>::new());

    // Dark shows the saved color and raises and notifies Spotlight again.
    desk.evaluate(&dark, Theme::Dark).expect("a takeover");
    assert_eq!(
        desk.screen,
        background(&[("d1", None)], Fit::Fill, SCREEN_COLOR, None)
    );
    assert_eq!(shown(&desk.problems), vec![spotlight.clone()]);
    assert_eq!(desk.problems.take_notifications(false), vec![spotlight]);
}

#[test]
fn own_to_own_switch_clears_ended_theme_without_changes() {
    use yaw_core::own_background::changes;

    let mut problems = Problems::default();
    record_mapped(&spotlight_restore(), &mut problems, |_| shared(Theme::Dark));
    problems.record(Problem::ThemeNotApplied, FailureKind::Lasting);
    assert_eq!(
        shown(&problems),
        vec![
            Problem::SpotlightWasOn(shared(Theme::Dark)),
            Problem::ThemeNotApplied
        ]
    );

    // Light starts with "Don't change" too: nothing to apply, but Dark's period has ended.
    let desired = applied(&[("d1", AppliedBackground::Own)]);
    let last = desired.clone();
    assert_eq!(changes(&desired, &last), BTreeMap::new());
    let asked = clear_mapped(&desired, &mut problems, |_| shared(Theme::Light));

    assert_eq!(asked, vec![key("d1")]);
    assert_eq!(shown(&problems), vec![Problem::ThemeNotApplied]);
    assert!(
        !shown(&problems)
            .iter()
            .any(|problem| matches!(problem.check(), Check::OwnBackground(_))),
        "{:?}",
        shown(&problems)
    );
    assert_eq!(problems.take_notifications(false), vec![Problem::ThemeNotApplied]);
}

#[test]
fn display_setting_clears_when_its_display_leaves_desired() {
    let mapping = |display: &DisplayKey| {
        if *display == key("d2") {
            on(Theme::Dark, "d2")
        } else {
            shared(Theme::Dark)
        }
    };
    let mut problems = Problems::default();
    record_mapped(&spotlight_restore(), &mut problems, mapping);
    let both = vec![
        Problem::SpotlightWasOn(shared(Theme::Dark)),
        Problem::SpotlightWasOn(on(Theme::Dark, "d2")),
    ];
    assert_eq!(shown(&problems), both);

    // Both displays still in "Don't change": both stay.
    let asked = clear_mapped(
        &applied_on(&["d1", "d2"], &AppliedBackground::Own),
        &mut problems,
        mapping,
    );
    assert_eq!(asked, vec![key("d1"), key("d2")]);
    assert_eq!(shown(&problems), both);

    // d2 leaves: only its own setting's problem clears.
    let asked = clear_mapped(
        &applied(&[("d1", AppliedBackground::Own)]),
        &mut problems,
        mapping,
    );
    assert_eq!(asked, vec![key("d1")]);
    assert_eq!(
        shown(&problems),
        vec![Problem::SpotlightWasOn(shared(Theme::Dark))]
    );
    assert_eq!(
        problems.take_notifications(false),
        vec![Problem::SpotlightWasOn(shared(Theme::Dark))]
    );
}
