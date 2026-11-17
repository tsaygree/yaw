#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Problems (DESIGN.md §4.5, §6.6): every kind's English text, the setting it belongs to and the
//! check that clears it; short-lived failures that show only on the third in a row, lasting ones that
//! show at once; clearing exactly one check; one notification per appearance; and the reconciliation
//! of config.json's value and file problems on every load.
//!
//! The API under test is imported inside each test and helper, so that this file stands alone.
//! Expected texts, settings and checks are literals written here, not values from the module. All
//! data is synthetic: display keys "A" and "B", schema pointers and small JSON documents; nothing
//! reads files or touches the desktop.

use std::num::NonZeroU32;

use yaw_core::appearance::Theme;
use yaw_core::config::{Config, ConfigProblem, ConfigProblemKind, LoadOutcome, LoadedConfig, SetAsideReason};
use yaw_core::interfaces::{FailureCause, FailureKind};
use yaw_core::state::DisplayKey;

// ---------------------------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------------------------

/// The background setting shared by every display of `theme`.
fn shared(theme: Theme) -> yaw_core::problems::BackgroundSetting {
    use yaw_core::problems::BackgroundSetting;
    BackgroundSetting { theme, display: None }
}

fn light() -> yaw_core::problems::BackgroundSetting {
    shared(Theme::Light)
}

fn dark() -> yaw_core::problems::BackgroundSetting {
    shared(Theme::Dark)
}

/// The display-specific background setting of `theme` on display `key`.
fn on(theme: Theme, key: &str) -> yaw_core::problems::BackgroundSetting {
    use yaw_core::problems::BackgroundSetting;
    BackgroundSetting {
        theme,
        display: Some(DisplayKey(key.to_owned())),
    }
}

fn count(n: u32) -> NonZeroU32 {
    NonZeroU32::new(n).unwrap()
}

/// The problems shown now, in order.
fn shown(problems: &yaw_core::problems::Problems) -> Vec<yaw_core::problems::Problem> {
    problems.current().cloned().collect()
}

fn load(json: &str) -> LoadedConfig {
    Config::load(Some(json.as_bytes()))
}

/// Feed one load into `problems`, checking that the loaded configuration is left as it was.
fn reconcile(problems: &mut yaw_core::problems::Problems, loaded: &LoadedConfig) {
    let before = loaded.clone();
    problems.config_loaded(loaded);
    assert_eq!(*loaded, before, "config_loaded must not change its input");
}

fn invalid(pointer: &str) -> ConfigProblem {
    ConfigProblem {
        pointer: pointer.to_owned(),
        kind: ConfigProblemKind::Invalid,
    }
}

/// No visible state at all: nothing shown, no summary, nothing to notify.
fn assert_nothing_visible(problems: &mut yaw_core::problems::Problems) {
    assert_eq!(shown(problems), Vec::new());
    assert_eq!(problems.len(), 0);
    assert!(problems.is_empty());
    assert_eq!(problems.summary(), None);
    assert_eq!(problems.take_notifications(false), Vec::new());
}

/// The position of each kind in the table below. The match has no wildcard, so a kind added to the
/// module without a row here stops this file from compiling.
fn kind_index(problem: &yaw_core::problems::Problem) -> usize {
    use yaw_core::problems::Problem;
    match problem {
        Problem::ThemeNotApplied => 0,
        Problem::WallpaperNotApplied(_) => 1,
        Problem::FolderMissing(_) => 2,
        Problem::FolderUnreadable(_) => 3,
        Problem::FolderEmpty(_) => 4,
        Problem::PictureMissing(_) => 5,
        Problem::PictureNotApplied(_) => 6,
        Problem::PicturesSkipped(_, _) => 7,
        Problem::HdrNeedsNewerWindows(_, _) => 8,
        Problem::SpotlightWasOn(_) => 9,
        Problem::OwnPictureMissing(_) => 10,
        Problem::StartWithWindowsFailed => 11,
        Problem::InvalidValue(_) => 12,
        Problem::SameStartTimes => 13,
        Problem::ConfigUnreadable => 14,
        Problem::ConfigFromNewerYaw => 15,
        Problem::StateReset => 16,
        Problem::InternalErrorRecovered => 17,
        Problem::FilesNotAccessible => 18,
        Problem::WebpDecoderMissing(_, _) => 19,
        Problem::WebpDecoderFailsToStart(_, _) => 20,
        Problem::DarkBeforeLight => 21,
    }
}

// ---------------------------------------------------------------------------------------------
// Kinds: text, setting, check and action
// ---------------------------------------------------------------------------------------------

#[test]
fn every_problem_has_its_text_setting_check_and_action() {
    use yaw_core::problems::{Action, BackgroundSetting, Check, Problem, Setting};

    let made = BackgroundSetting::shared(Theme::Light);
    assert_eq!(made.theme, Theme::Light);
    assert_eq!(made.display, None);
    let made = BackgroundSetting::shared(Theme::Dark);
    assert_eq!(made.theme, Theme::Dark);
    assert_eq!(made.display, None);
    assert_eq!(Action::OpenBackgroundSettings.label(), "Open Settings");

    // (problem, check, setting, text, action)
    let mut rows: Vec<(Problem, Check, Setting, &str, Option<Action>)> = vec![
        (
            Problem::ThemeNotApplied,
            Check::Theme,
            Setting::Schedule,
            "Couldn't switch the theme. YAW will try again at the next check.",
            None,
        ),
        (
            Problem::StartWithWindowsFailed,
            Check::StartWithWindows,
            Setting::StartWithWindows,
            "YAW couldn't change whether it starts with Windows.",
            None,
        ),
        (
            Problem::InvalidValue("/light/background/source".to_owned()),
            Check::ConfigValue("/light/background/source".to_owned()),
            Setting::Background(BackgroundSetting {
                theme: Theme::Light,
                display: None,
            }),
            "The value at /light/background/source in config.json isn't valid, so YAW uses its default.",
            None,
        ),
        (
            Problem::SameStartTimes,
            Check::ConfigValue("/schedule".to_owned()),
            Setting::Schedule,
            "In config.json, Light and Dark start at the same time, so YAW uses 07:00 and 19:00.",
            None,
        ),
        (
            Problem::DarkBeforeLight,
            Check::ConfigValue("/schedule".to_owned()),
            Setting::Schedule,
            "In config.json, Dark starts before Light, so YAW uses 07:00 and 19:00.",
            None,
        ),
        (
            Problem::ConfigUnreadable,
            Check::ConfigFile,
            Setting::Window,
            r"YAW couldn't read its settings and started with the defaults. The old file is %LocalAppData%\Yaw\config.broken.json.",
            None,
        ),
        (
            Problem::ConfigFromNewerYaw,
            Check::ConfigFile,
            Setting::Window,
            r"These settings come from a newer version of YAW, so YAW started with the defaults. The old file is %LocalAppData%\Yaw\config.broken.json.",
            None,
        ),
        (
            Problem::StateReset,
            Check::StateFile,
            Setting::Window,
            "YAW couldn't read its saved state, so slideshows start over and any pause or manual switch has ended. Your settings are unchanged.",
            None,
        ),
        (
            Problem::InternalErrorRecovered,
            Check::Recovery,
            Setting::Window,
            "YAW hit an internal error and recovered.",
            None,
        ),
        (
            Problem::FilesNotAccessible,
            Check::Storage,
            Setting::Window,
            r"YAW can't read or save its files in %LocalAppData%\Yaw. It keeps trying.",
            None,
        ),
    ];

    for at in [light(), dark(), on(Theme::Light, "A")] {
        let s = || Setting::Background(at.clone());
        rows.extend([
            (
                Problem::WallpaperNotApplied(at.clone()),
                Check::Wallpaper(at.clone()),
                s(),
                "Couldn't change the background. YAW keeps trying.",
                None,
            ),
            (
                Problem::FolderMissing(at.clone()),
                Check::Folder(at.clone()),
                s(),
                "This folder doesn't exist. The current background stays.",
                None,
            ),
            (
                Problem::FolderUnreadable(at.clone()),
                Check::Folder(at.clone()),
                s(),
                "YAW can't read this folder. The current background stays.",
                None,
            ),
            (
                Problem::FolderEmpty(at.clone()),
                Check::Folder(at.clone()),
                s(),
                "This folder has no pictures YAW can show. The current background stays.",
                None,
            ),
            (
                Problem::PictureMissing(at.clone()),
                Check::Picture(at.clone()),
                s(),
                "This picture doesn't exist. The current background stays.",
                None,
            ),
            (
                Problem::PictureNotApplied(at.clone()),
                Check::Picture(at.clone()),
                s(),
                "Windows can't show this picture. The current background stays.",
                None,
            ),
            (
                Problem::PicturesSkipped(at.clone(), count(1)),
                Check::Picture(at.clone()),
                s(),
                "1 picture skipped",
                None,
            ),
            (
                Problem::PicturesSkipped(at.clone(), count(3)),
                Check::Picture(at.clone()),
                s(),
                "3 pictures skipped",
                None,
            ),
            (
                Problem::HdrNeedsNewerWindows(at.clone(), count(1)),
                Check::Hdr(at.clone()),
                s(),
                "1 HDR picture needs Windows 11 24H2",
                None,
            ),
            (
                Problem::HdrNeedsNewerWindows(at.clone(), count(3)),
                Check::Hdr(at.clone()),
                s(),
                "3 HDR pictures need Windows 11 24H2",
                None,
            ),
            (
                Problem::WebpDecoderMissing(at.clone(), count(1)),
                Check::Webp(at.clone()),
                s(),
                "1 WebP picture needs Windows' WebP decoder. Install WebP Image Extensions from the Microsoft Store.",
                None,
            ),
            (
                Problem::WebpDecoderMissing(at.clone(), count(3)),
                Check::Webp(at.clone()),
                s(),
                "3 WebP pictures need Windows' WebP decoder. Install WebP Image Extensions from the Microsoft Store.",
                None,
            ),
            (
                Problem::WebpDecoderFailsToStart(at.clone(), count(1)),
                Check::Webp(at.clone()),
                s(),
                "1 WebP picture can't be shown because Windows' WebP decoder doesn't start. Update or reinstall WebP Image Extensions from the Microsoft Store.",
                None,
            ),
            (
                Problem::WebpDecoderFailsToStart(at.clone(), count(3)),
                Check::Webp(at.clone()),
                s(),
                "3 WebP pictures can't be shown because Windows' WebP decoder doesn't start. Update or reinstall WebP Image Extensions from the Microsoft Store.",
                None,
            ),
            (
                Problem::SpotlightWasOn(at.clone()),
                Check::OwnBackground(at.clone()),
                s(),
                "Windows spotlight was on. Turn it back on in Settings.",
                Some(Action::OpenBackgroundSettings),
            ),
            (
                Problem::OwnPictureMissing(at.clone()),
                Check::OwnBackground(at.clone()),
                s(),
                "Your own background picture no longer exists, so YAW shows your saved color.",
                None,
            ),
        ]);
    }

    let mut covered = [false; 22];
    for (problem, check, setting, text, action) in &rows {
        assert_eq!(problem.check(), *check, "check of {problem:?}");
        assert_eq!(problem.setting(), *setting, "setting of {problem:?}");
        assert_eq!(problem.text(), *text, "text of {problem:?}");
        assert_eq!(problem.action(), *action, "action of {problem:?}");
        covered[kind_index(problem)] = true;
    }
    assert!(covered.iter().all(|c| *c), "every kind has a row: {covered:?}");
}

#[test]
fn invalid_value_settings_match_whole_pointer_segments() {
    use yaw_core::problems::{Check, Problem, Setting};

    let cases: [(&str, Setting); 16] = [
        ("/schedule", Setting::Schedule),
        ("/schedule/lightStart", Setting::Schedule),
        ("/schedule/", Setting::Schedule),
        ("/startWithWindows", Setting::StartWithWindows),
        ("/light", Setting::Background(light())),
        ("/light/background/picture/fit", Setting::Background(light())),
        ("/light/", Setting::Background(light())),
        ("/dark", Setting::Background(dark())),
        ("/dark/background", Setting::Background(dark())),
        ("/recentColors/2", Setting::Window),
        ("/lightX", Setting::Window),
        ("/darkX", Setting::Window),
        ("/scheduleX", Setting::Window),
        ("/startWithWindows/child", Setting::Window),
        ("", Setting::Window),
        ("/", Setting::Window),
    ];

    for (pointer, setting) in cases {
        let problem = Problem::InvalidValue(pointer.to_owned());
        assert_eq!(problem.setting(), setting, "setting of {pointer:?}");
        assert_eq!(
            problem.check(),
            Check::ConfigValue(pointer.to_owned()),
            "check of {pointer:?}"
        );
        assert_eq!(
            problem.text(),
            format!("The value at {pointer} in config.json isn't valid, so YAW uses its default."),
            "text of {pointer:?}"
        );
        assert_eq!(problem.action(), None);
    }
}

#[test]
fn failure_causes_map_to_folder_and_picture_problems() {
    use yaw_core::problems::Problem;

    for at in [light(), on(Theme::Dark, "A")] {
        let cases = [
            (
                FailureCause::NotFound,
                Problem::FolderMissing(at.clone()),
                Problem::PictureMissing(at.clone()),
            ),
            (
                FailureCause::AccessDenied,
                Problem::FolderUnreadable(at.clone()),
                Problem::PictureNotApplied(at.clone()),
            ),
            (
                FailureCause::Unsupported,
                Problem::FolderUnreadable(at.clone()),
                Problem::PictureNotApplied(at.clone()),
            ),
            (
                FailureCause::NotReady,
                Problem::FolderUnreadable(at.clone()),
                Problem::PictureNotApplied(at.clone()),
            ),
            (
                FailureCause::Other,
                Problem::FolderUnreadable(at.clone()),
                Problem::PictureNotApplied(at.clone()),
            ),
        ];
        for (cause, folder, picture) in cases {
            assert_eq!(
                Problem::folder_failure(at.clone(), cause),
                folder,
                "folder {cause:?} at {at:?}"
            );
            assert_eq!(
                Problem::picture_failure(at.clone(), cause),
                picture,
                "picture {cause:?} at {at:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Thresholds
// ---------------------------------------------------------------------------------------------

#[test]
fn default_and_hidden_failures_have_no_visible_state() {
    use yaw_core::problems::{Problem, Problems, SHORT_LIVED_LIMIT};

    assert_eq!(SHORT_LIVED_LIMIT, 3);

    let mut problems = Problems::default();
    assert_nothing_visible(&mut problems);

    problems.record(Problem::ThemeNotApplied, FailureKind::ShortLived);
    assert_nothing_visible(&mut problems);

    problems.record(Problem::ThemeNotApplied, FailureKind::ShortLived);
    assert_nothing_visible(&mut problems);
}

#[test]
fn short_lived_third_failure_shows_latest_problem() {
    use yaw_core::problems::{Problem, Problems};

    let mut problems = Problems::default();

    problems.record(Problem::FolderUnreadable(light()), FailureKind::ShortLived);
    assert_eq!(shown(&problems), Vec::new());
    assert_eq!(problems.take_notifications(false), Vec::new());

    problems.record(Problem::FolderMissing(light()), FailureKind::ShortLived);
    assert_eq!(shown(&problems), Vec::new());
    assert_eq!(problems.take_notifications(false), Vec::new());

    problems.record(Problem::FolderEmpty(light()), FailureKind::ShortLived);
    assert_eq!(shown(&problems), vec![Problem::FolderEmpty(light())]);
    assert_eq!(problems.len(), 1);
    assert_eq!(
        problems.take_notifications(false),
        vec![Problem::FolderEmpty(light())]
    );

    problems.record(Problem::FolderUnreadable(light()), FailureKind::ShortLived);
    assert_eq!(shown(&problems), vec![Problem::FolderUnreadable(light())]);
    assert_eq!(problems.len(), 1);
    assert_eq!(problems.take_notifications(false), Vec::new());
}

#[test]
fn lasting_failure_is_immediate_and_stays_visible_on_short_lived_update() {
    use yaw_core::problems::{Problem, Problems};

    let mut problems = Problems::default();
    problems.record(Problem::FolderMissing(light()), FailureKind::Lasting);
    assert_eq!(shown(&problems), vec![Problem::FolderMissing(light())]);
    assert_eq!(
        problems.take_notifications(false),
        vec![Problem::FolderMissing(light())]
    );

    problems.record(Problem::FolderUnreadable(light()), FailureKind::ShortLived);
    assert_eq!(shown(&problems), vec![Problem::FolderUnreadable(light())]);
    assert_eq!(problems.take_notifications(false), Vec::new());

    let mut problems = Problems::default();
    problems.record(Problem::ThemeNotApplied, FailureKind::ShortLived);
    assert_eq!(shown(&problems), Vec::new());
    problems.record(Problem::ThemeNotApplied, FailureKind::ShortLived);
    assert_eq!(shown(&problems), Vec::new());
    problems.record(Problem::ThemeNotApplied, FailureKind::Lasting);
    assert_eq!(shown(&problems), vec![Problem::ThemeNotApplied]);
    assert_eq!(problems.take_notifications(false), vec![Problem::ThemeNotApplied]);
}

#[test]
fn clear_is_scoped_and_resets_only_its_failure_count() {
    use yaw_core::problems::{Check, Problem, Problems};

    let mut problems = Problems::default();
    let lasting = [
        Problem::ThemeNotApplied,
        Problem::FolderMissing(light()),
        Problem::PictureMissing(light()),
        Problem::HdrNeedsNewerWindows(light(), count(2)),
        Problem::SpotlightWasOn(light()),
        Problem::FolderMissing(dark()),
        Problem::FolderMissing(on(Theme::Light, "A")),
        Problem::StartWithWindowsFailed,
        Problem::InvalidValue("/light".to_owned()),
    ];
    for problem in &lasting {
        problems.record(problem.clone(), FailureKind::Lasting);
    }
    problems.record(Problem::WallpaperNotApplied(dark()), FailureKind::ShortLived);
    problems.record(Problem::WallpaperNotApplied(dark()), FailureKind::ShortLived);
    assert_eq!(shown(&problems), lasting.to_vec());

    problems.clear(&Check::Folder(light()));
    let mut expected: Vec<Problem> = lasting
        .iter()
        .filter(|p| **p != Problem::FolderMissing(light()))
        .cloned()
        .collect();
    assert_eq!(shown(&problems), expected);

    // The wallpaper's count survived the clear of another check: its third failure shows.
    problems.record(Problem::WallpaperNotApplied(dark()), FailureKind::ShortLived);
    expected.push(Problem::WallpaperNotApplied(dark()));
    assert_eq!(shown(&problems), expected);

    // The cleared check starts again from zero and comes back at the end.
    problems.record(Problem::FolderMissing(light()), FailureKind::ShortLived);
    problems.record(Problem::FolderMissing(light()), FailureKind::ShortLived);
    assert_eq!(shown(&problems), expected);
    problems.record(Problem::FolderUnreadable(light()), FailureKind::ShortLived);
    expected.push(Problem::FolderUnreadable(light()));
    assert_eq!(shown(&problems), expected);

    // Clearing a check that has no entry changes nothing at all.
    let before = problems.clone();
    problems.clear(&Check::StateFile);
    assert_eq!(problems, before);
}

#[test]
fn checks_have_independent_short_lived_thresholds() {
    use yaw_core::problems::{Problem, Problems};

    let failures = [
        Problem::FolderUnreadable(light()),
        Problem::FolderUnreadable(dark()),
        Problem::FolderUnreadable(on(Theme::Light, "A")),
        Problem::FolderUnreadable(on(Theme::Light, "B")),
        Problem::PictureNotApplied(light()),
    ];

    let mut problems = Problems::default();
    for _ in 0..2 {
        for problem in &failures {
            problems.record(problem.clone(), FailureKind::ShortLived);
        }
    }
    assert_eq!(shown(&problems), Vec::new());

    for done in 1..=failures.len() {
        problems.record(failures[done - 1].clone(), FailureKind::ShortLived);
        assert_eq!(
            shown(&problems),
            failures[..done].to_vec(),
            "after the third failure of check {done}"
        );
        assert_eq!(
            problems.take_notifications(false),
            vec![failures[done - 1].clone()]
        );
    }
}

#[test]
fn current_order_and_summary_follow_check_entry_lifetimes() {
    use yaw_core::problems::{Check, Problem, Problems};

    let mut problems = Problems::default();
    problems.record(Problem::ThemeNotApplied, FailureKind::ShortLived);
    problems.record(Problem::FolderMissing(light()), FailureKind::Lasting);
    assert_eq!(shown(&problems), vec![Problem::FolderMissing(light())]);
    assert_eq!(problems.summary(), Some("1 problem".to_owned()));

    // Theme failed first, so it comes first, although Folder showed first.
    problems.record(Problem::ThemeNotApplied, FailureKind::ShortLived);
    problems.record(Problem::ThemeNotApplied, FailureKind::ShortLived);
    assert_eq!(
        shown(&problems),
        vec![Problem::ThemeNotApplied, Problem::FolderMissing(light())]
    );
    assert_eq!(problems.len(), 2);
    assert_eq!(problems.summary(), Some("2 problems".to_owned()));

    // A replacement keeps its place.
    problems.record(Problem::FolderUnreadable(light()), FailureKind::Lasting);
    assert_eq!(
        shown(&problems),
        vec![Problem::ThemeNotApplied, Problem::FolderUnreadable(light())]
    );

    // Clearing ends the entry; failing again starts a new one at the end.
    problems.clear(&Check::Theme);
    problems.record(Problem::ThemeNotApplied, FailureKind::Lasting);
    assert_eq!(
        shown(&problems),
        vec![Problem::FolderUnreadable(light()), Problem::ThemeNotApplied]
    );
    assert_eq!(problems.summary(), Some("2 problems".to_owned()));

    problems.clear(&Check::Theme);
    assert_eq!(problems.summary(), Some("1 problem".to_owned()));
    problems.clear(&Check::Folder(light()));
    assert_eq!(problems.summary(), None);
    assert!(problems.is_empty());
}

// ---------------------------------------------------------------------------------------------
// Notifications
// ---------------------------------------------------------------------------------------------

#[test]
fn notifications_are_once_per_appearance_with_latest_text() {
    use yaw_core::problems::{Check, Problem, Problems};

    let mut problems = Problems::default();
    problems.record(Problem::PicturesSkipped(light(), count(1)), FailureKind::Lasting);
    problems.record(Problem::PicturesSkipped(light(), count(3)), FailureKind::Lasting);
    assert_eq!(
        problems.take_notifications(false),
        vec![Problem::PicturesSkipped(light(), count(3))]
    );
    assert_eq!(problems.take_notifications(false), Vec::new());

    // A new count or another kind on the same check is an update, not a new problem.
    problems.record(Problem::PicturesSkipped(light(), count(5)), FailureKind::Lasting);
    assert_eq!(problems.take_notifications(false), Vec::new());
    problems.record(Problem::PictureNotApplied(light()), FailureKind::Lasting);
    assert_eq!(problems.take_notifications(false), Vec::new());
    assert_eq!(shown(&problems), vec![Problem::PictureNotApplied(light())]);

    // After a clear it is a new appearance.
    problems.clear(&Check::Picture(light()));
    problems.record(Problem::PicturesSkipped(light(), count(2)), FailureKind::Lasting);
    assert_eq!(
        problems.take_notifications(false),
        vec![Problem::PicturesSkipped(light(), count(2))]
    );
    assert_eq!(problems.take_notifications(false), Vec::new());
}

#[test]
fn notifications_are_consumed_while_window_is_open() {
    use yaw_core::problems::{Check, Problem, Problems};

    let mut problems = Problems::default();
    problems.record(Problem::ThemeNotApplied, FailureKind::Lasting);
    problems.record(Problem::FolderMissing(light()), FailureKind::Lasting);
    assert_eq!(problems.take_notifications(true), Vec::new());
    assert_eq!(problems.take_notifications(false), Vec::new());
    assert_eq!(
        shown(&problems),
        vec![Problem::ThemeNotApplied, Problem::FolderMissing(light())]
    );

    problems.record(Problem::FolderUnreadable(light()), FailureKind::Lasting);
    assert_eq!(problems.take_notifications(false), Vec::new());

    problems.clear(&Check::Folder(light()));
    problems.record(Problem::FolderEmpty(light()), FailureKind::Lasting);
    assert_eq!(
        problems.take_notifications(false),
        vec![Problem::FolderEmpty(light())]
    );

    problems.record(Problem::WallpaperNotApplied(dark()), FailureKind::ShortLived);
    assert_eq!(problems.take_notifications(true), Vec::new());
    assert_eq!(problems.take_notifications(false), Vec::new());
}

#[test]
fn clear_cancels_pending_notifications_and_preserves_other_checks() {
    use yaw_core::problems::{Check, Problem, Problems};

    let mut problems = Problems::default();
    problems.record(Problem::ThemeNotApplied, FailureKind::Lasting);
    problems.record(Problem::FolderMissing(light()), FailureKind::Lasting);
    problems.clear(&Check::Theme);
    assert_eq!(
        problems.take_notifications(false),
        vec![Problem::FolderMissing(light())]
    );

    problems.clear(&Check::Folder(light()));
    problems.record(Problem::FolderMissing(light()), FailureKind::Lasting);
    problems.record(Problem::FolderUnreadable(light()), FailureKind::ShortLived);
    assert_eq!(
        problems.take_notifications(false),
        vec![Problem::FolderUnreadable(light())]
    );
    assert_eq!(problems.take_notifications(false), Vec::new());

    problems.record(Problem::PictureMissing(light()), FailureKind::Lasting);
    problems.clear(&Check::StateFile);
    assert_eq!(
        problems.take_notifications(false),
        vec![Problem::PictureMissing(light())]
    );
}

// ---------------------------------------------------------------------------------------------
// Rule conditions
// ---------------------------------------------------------------------------------------------

#[test]
fn rule_conditions_are_immediate_and_spotlight_clears_by_own_background_check() {
    use yaw_core::problems::{Action, Check, Problem, Problems};

    let conditions = [
        Problem::FolderEmpty(light()),
        Problem::PicturesSkipped(light(), count(2)),
        Problem::HdrNeedsNewerWindows(light(), count(1)),
        Problem::OwnPictureMissing(on(Theme::Light, "A")),
        Problem::SpotlightWasOn(light()),
        Problem::SpotlightWasOn(dark()),
        Problem::StateReset,
    ];
    let mut problems = Problems::default();
    for (done, problem) in conditions.iter().enumerate() {
        problems.record(problem.clone(), FailureKind::Lasting);
        assert_eq!(shown(&problems), conditions[..=done].to_vec());
    }
    assert_eq!(problems.take_notifications(false), conditions.to_vec());

    assert_eq!(
        Problem::SpotlightWasOn(light()).action(),
        Some(Action::OpenBackgroundSettings)
    );
    assert_eq!(
        Problem::SpotlightWasOn(light()).text(),
        "Windows spotlight was on. Turn it back on in Settings."
    );

    problems.clear(&Check::OwnBackground(light()));
    let expected = vec![
        Problem::FolderEmpty(light()),
        Problem::PicturesSkipped(light(), count(2)),
        Problem::HdrNeedsNewerWindows(light(), count(1)),
        Problem::OwnPictureMissing(on(Theme::Light, "A")),
        Problem::SpotlightWasOn(dark()),
        Problem::StateReset,
    ];
    assert_eq!(shown(&problems), expected);

    problems.clear(&Check::StateFile);
    assert_eq!(shown(&problems), expected[..5].to_vec());
}

// ---------------------------------------------------------------------------------------------
// config.json
// ---------------------------------------------------------------------------------------------

#[test]
fn config_value_reload_reconciles_without_repeat_notifications() {
    use yaw_core::problems::{Problem, Problems, Setting};

    let mut problems = Problems::default();
    problems.record(Problem::ThemeNotApplied, FailureKind::Lasting);
    problems.record(Problem::WallpaperNotApplied(dark()), FailureKind::ShortLived);
    problems.record(Problem::WallpaperNotApplied(dark()), FailureKind::ShortLived);
    assert_eq!(problems.take_notifications(false), vec![Problem::ThemeNotApplied]);

    let four = r#"{"version":1,"startWithWindows":"bad","light":{"background":{"picture":{"fit":"bad"}}},"dark":42,"recentColors":[42]}"#;
    let loaded = load(four);
    assert_eq!(loaded.outcome, LoadOutcome::Loaded);
    assert_eq!(
        loaded.problems,
        vec![
            invalid("/startWithWindows"),
            invalid("/light/background/picture/fit"),
            invalid("/dark"),
            invalid("/recentColors/0"),
        ]
    );
    reconcile(&mut problems, &loaded);

    let values = vec![
        Problem::InvalidValue("/startWithWindows".to_owned()),
        Problem::InvalidValue("/light/background/picture/fit".to_owned()),
        Problem::InvalidValue("/dark".to_owned()),
        Problem::InvalidValue("/recentColors/0".to_owned()),
    ];
    let settings: Vec<Setting> = values.iter().map(|p| p.setting()).collect();
    assert_eq!(
        settings,
        vec![
            Setting::StartWithWindows,
            Setting::Background(light()),
            Setting::Background(dark()),
            Setting::Window,
        ]
    );
    let mut expected = vec![Problem::ThemeNotApplied];
    expected.extend(values.iter().cloned());
    assert_eq!(shown(&problems), expected);
    assert_eq!(problems.take_notifications(false), values);

    // The same load again: nothing new.
    reconcile(&mut problems, &load(four));
    assert_eq!(shown(&problems), expected);
    assert_eq!(problems.take_notifications(false), Vec::new());

    // Only the light fit is still wrong.
    let loaded = load(r#"{"version":1,"light":{"background":{"picture":{"fit":"bad"}}}}"#);
    assert_eq!(loaded.problems, vec![invalid("/light/background/picture/fit")]);
    reconcile(&mut problems, &loaded);
    assert_eq!(
        shown(&problems),
        vec![
            Problem::ThemeNotApplied,
            Problem::InvalidValue("/light/background/picture/fit".to_owned()),
        ]
    );
    assert_eq!(problems.take_notifications(false), Vec::new());

    // Everything valid.
    let loaded = load(r#"{"version":1}"#);
    assert_eq!(loaded.problems, Vec::new());
    reconcile(&mut problems, &loaded);
    assert_eq!(shown(&problems), vec![Problem::ThemeNotApplied]);
    assert_eq!(problems.take_notifications(false), Vec::new());

    // The wallpaper's two short-lived failures survived every load: the next one is the third.
    problems.record(Problem::WallpaperNotApplied(dark()), FailureKind::ShortLived);
    assert_eq!(
        shown(&problems),
        vec![Problem::ThemeNotApplied, Problem::WallpaperNotApplied(dark())]
    );
    assert_eq!(
        problems.take_notifications(false),
        vec![Problem::WallpaperNotApplied(dark())]
    );
}

#[test]
fn same_start_times_and_invalid_schedule_share_one_check() {
    use yaw_core::problems::{Check, Problem, Problems, Setting};

    let mut problems = Problems::default();
    let loaded = load(r#"{"version":1,"schedule":{"lightStart":"08:00","darkStart":"08:00"}}"#);
    assert_eq!(
        loaded.problems,
        vec![ConfigProblem {
            pointer: "/schedule".to_owned(),
            kind: ConfigProblemKind::SameStartTimes,
        }]
    );
    reconcile(&mut problems, &loaded);
    assert_eq!(shown(&problems), vec![Problem::SameStartTimes]);
    assert_eq!(Problem::SameStartTimes.setting(), Setting::Schedule);
    assert_eq!(
        Problem::SameStartTimes.check(),
        Check::ConfigValue("/schedule".to_owned())
    );
    assert_eq!(problems.take_notifications(false), vec![Problem::SameStartTimes]);

    let loaded = load(r#"{"version":1,"schedule":42}"#);
    assert_eq!(loaded.problems, vec![invalid("/schedule")]);
    reconcile(&mut problems, &loaded);
    assert_eq!(
        shown(&problems),
        vec![Problem::InvalidValue("/schedule".to_owned())]
    );
    assert_eq!(problems.take_notifications(false), Vec::new());

    let loaded = load(r#"{"version":1,"schedule":{"lightStart":"06:30","darkStart":"20:00"}}"#);
    assert_eq!(loaded.problems, Vec::new());
    reconcile(&mut problems, &loaded);
    assert_eq!(shown(&problems), Vec::new());
    assert_eq!(problems.take_notifications(false), Vec::new());
}

#[test]
fn config_file_outcomes_replace_notice_and_clear_stale_values() {
    use yaw_core::problems::{Check, Problem, Problems, Setting};

    let mut problems = Problems::default();
    problems.record(Problem::StateReset, FailureKind::Lasting);
    reconcile(&mut problems, &load(r#"{"version":1,"dark":42}"#));
    assert_eq!(
        shown(&problems),
        vec![Problem::StateReset, Problem::InvalidValue("/dark".to_owned())]
    );
    assert_eq!(problems.take_notifications(false).len(), 2);

    // Unreadable: the file notice replaces the stale value problems.
    let loaded = Config::load(Some(b"{"));
    assert_eq!(loaded.outcome, LoadOutcome::SetAside(SetAsideReason::Unreadable));
    reconcile(&mut problems, &loaded);
    assert_eq!(
        shown(&problems),
        vec![Problem::StateReset, Problem::ConfigUnreadable]
    );
    assert_eq!(Problem::ConfigUnreadable.check(), Check::ConfigFile);
    assert_eq!(Problem::ConfigUnreadable.setting(), Setting::Window);
    assert_eq!(
        Problem::ConfigUnreadable.text(),
        r"YAW couldn't read its settings and started with the defaults. The old file is %LocalAppData%\Yaw\config.broken.json."
    );
    assert_eq!(
        problems.take_notifications(false),
        vec![Problem::ConfigUnreadable]
    );

    reconcile(&mut problems, &Config::load(Some(b"{")));
    assert_eq!(
        shown(&problems),
        vec![Problem::StateReset, Problem::ConfigUnreadable]
    );
    assert_eq!(problems.take_notifications(false), Vec::new());

    // Newer: the same file check, updated without a second notification.
    let loaded = load(r#"{"version":2}"#);
    assert_eq!(
        loaded.outcome,
        LoadOutcome::SetAside(SetAsideReason::Newer { version: 2 })
    );
    reconcile(&mut problems, &loaded);
    assert_eq!(
        shown(&problems),
        vec![Problem::StateReset, Problem::ConfigFromNewerYaw]
    );
    assert_eq!(problems.take_notifications(false), Vec::new());

    // A good load clears the file notice; the state notice stays.
    reconcile(&mut problems, &load(r#"{"version":1}"#));
    assert_eq!(shown(&problems), vec![Problem::StateReset]);
    assert_eq!(problems.take_notifications(false), Vec::new());

    // A newer file seen first is a new appearance.
    let mut fresh = Problems::default();
    reconcile(&mut fresh, &load(r#"{"version":2}"#));
    assert_eq!(shown(&fresh), vec![Problem::ConfigFromNewerYaw]);
    assert_eq!(fresh.take_notifications(false), vec![Problem::ConfigFromNewerYaw]);
    assert_eq!(fresh.take_notifications(false), Vec::new());
}

#[test]
fn first_run_clears_config_checks_including_hidden_values() {
    use yaw_core::problems::{Problem, Problems};

    let first_run = Config::load(None);
    assert_eq!(first_run.outcome, LoadOutcome::FirstRun);
    assert_eq!(first_run.problems, Vec::new());
    let mut fresh = Problems::default();
    reconcile(&mut fresh, &first_run);
    assert_nothing_visible(&mut fresh);

    let mut problems = Problems::default();
    problems.record(Problem::ThemeNotApplied, FailureKind::Lasting);
    problems.record(Problem::ConfigUnreadable, FailureKind::Lasting);
    problems.record(Problem::InvalidValue("/dark".to_owned()), FailureKind::Lasting);
    problems.record(
        Problem::InvalidValue("/light".to_owned()),
        FailureKind::ShortLived,
    );
    problems.record(
        Problem::InvalidValue("/light".to_owned()),
        FailureKind::ShortLived,
    );
    assert_eq!(
        shown(&problems),
        vec![
            Problem::ThemeNotApplied,
            Problem::ConfigUnreadable,
            Problem::InvalidValue("/dark".to_owned()),
        ]
    );

    reconcile(&mut problems, &first_run);
    assert_eq!(shown(&problems), vec![Problem::ThemeNotApplied]);
    assert_eq!(problems.take_notifications(false), vec![Problem::ThemeNotApplied]);

    // The hidden value's two failures went with it: it needs three again.
    problems.record(
        Problem::InvalidValue("/light".to_owned()),
        FailureKind::ShortLived,
    );
    problems.record(
        Problem::InvalidValue("/light".to_owned()),
        FailureKind::ShortLived,
    );
    assert_eq!(shown(&problems), vec![Problem::ThemeNotApplied]);
    problems.record(
        Problem::InvalidValue("/light".to_owned()),
        FailureKind::ShortLived,
    );
    assert_eq!(
        shown(&problems),
        vec![
            Problem::ThemeNotApplied,
            Problem::InvalidValue("/light".to_owned()),
        ]
    );
}
