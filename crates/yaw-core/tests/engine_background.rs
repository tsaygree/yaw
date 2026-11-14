#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! The engine's backgrounds (DESIGN.md §5.2, §5.4, §6.2, §6.5, §6.6): the order of the wallpaper
//! calls, the snapshot and the unfinished marks written before any change, the user's background
//! saved and restored ("Don't change"), partial applies that never lose the user's background, a
//! missing own picture that comes back, settings changes, and the background problems.
//!
//! The engine is imported inside each test (its macros too). All data is synthetic.

#[macro_use]
mod engine_support;

use std::collections::{BTreeMap, BTreeSet};

use engine_support::*;
use serde_json::Value;
use yaw_core::appearance::{Color, Fit, Theme};
use yaw_core::config::Config;
use yaw_core::fakes::{Call, Op};
use yaw_core::interfaces::{Failure, FailureCause, PictureFormat, StoreFile};
use yaw_core::manual_control::{Action, PauseKind};
use yaw_core::problems::{Action as ProblemAction, Check, Problem};
use yaw_core::state::{AppliedBackground, OwnBackground, State, WindowsRotation};

fn short() -> Failure {
    Failure::short_lived(FailureCause::Other)
}

fn picture_applied() -> AppliedBackground {
    AppliedBackground::Picture {
        path: path(P),
        fit: PIC_FIT,
        fill: PIC_FILL,
    }
}

/// The State write that precedes call `before`, the last one if several.
fn state_before(world: &World, before: usize) -> State {
    world
        .state_writes()
        .into_iter()
        .rev()
        .find(|(index, _)| *index < before)
        .map(|(_, state)| state)
        .unwrap_or_else(|| panic!("a state write before call {before}"))
}

/// YAW showed the solid color C_OTHER on A over the saved `snapshot`; Light is "Don't change".
fn seeded_own(snapshot: OwnBackground) -> World {
    let mut state = State {
        own_background: Some(snapshot),
        ..State::default()
    };
    state.last_applied.theme = Some(Theme::Light);
    state
        .last_applied
        .backgrounds
        .insert(a(), AppliedBackground::Color { value: C_OTHER });
    let screen = OwnBackground {
        pictures: BTreeMap::from([(a(), None)]),
        fit: PIC_FIT,
        color: C_OTHER,
        rotation: None,
    };
    let cfg = set_bg(config(), Theme::Dark, color_bg(C_DARK));
    World::seeded(&cfg, &state, screen)
}

fn rotating_snapshot() -> OwnBackground {
    OwnBackground {
        rotation: Some(windows_slideshow()),
        ..original_desktop()
    }
}

/// Light with an invalid color value, and the configuration the loader makes of it.
fn invalid_light_color() -> (Vec<u8>, Config) {
    let valid = set_bg(config(), Theme::Light, color_bg(C_LIGHT));
    let mut json: Value = serde_json::from_slice(&config_bytes(&valid)).unwrap();
    *json.pointer_mut("/light/background/color/value").unwrap() = Value::from("nope");
    let fallback = set_bg(config(), Theme::Light, color_bg(Color::WHITE));
    (serde_json::to_vec_pretty(&json).unwrap(), fallback)
}

// ---------------------------------------------------------------------------------------------
// Order of the calls
// ---------------------------------------------------------------------------------------------

#[test]
fn color_clears_displays_before_setting_global_color() {
    let desktop = OwnBackground {
        pictures: BTreeMap::from([(b(), Some(path(U2))), (a(), Some(path(U)))]),
        ..original_desktop()
    };
    let world = World::new(
        Some(&set_bg(config(), Theme::Light, color_bg(C_LIGHT))),
        Some(&State::default()),
        desktop,
    );
    let _engine = start!(world, at("12:00"));

    let calls = world.calls();
    assert_eq!(
        mutations(&calls),
        vec![clear_picture(&a()), clear_picture(&b()), Call::SetColor(C_LIGHT)]
    );
    let state = world.state_on_disk();
    assert_eq!(
        state.last_applied.backgrounds,
        BTreeMap::from([
            (a(), AppliedBackground::Color { value: C_LIGHT }),
            (b(), AppliedBackground::Color { value: C_LIGHT }),
        ])
    );
    assert_eq!(state.own_background, Some(two_displays()));
}

#[test]
fn picture_sets_fit_fill_then_displays() {
    let world = World::new(
        Some(&set_bg(config(), Theme::Light, picture_bg(P))),
        Some(&State::default()),
        two_displays(),
    );
    let _engine = start!(world, at("12:00"));

    let calls = world.calls();
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(PIC_FIT),
            Call::SetColor(PIC_FILL),
            set_picture(&a(), &path(P)),
            set_picture(&b(), &path(P)),
        ]
    );
    assert_in_order(
        &calls,
        &[
            Call::Displays,
            Call::Check(path(P)),
            Call::Current,
            Call::Write(StoreFile::State),
            Call::SetFit(PIC_FIT),
            Call::SetColor(PIC_FILL),
            set_picture(&a(), &path(P)),
            set_picture(&b(), &path(P)),
            Call::ApplyTheme(Theme::Light),
        ],
    );
    assert!(index(&calls, &Call::Check(path(P))) < first_mutation(&calls).unwrap());
    assert!(last_mutation(&calls).unwrap() < index(&calls, &Call::ApplyTheme(Theme::Light)));
    assert_eq!(
        world.state_on_disk().last_applied.backgrounds,
        BTreeMap::from([(a(), picture_applied()), (b(), picture_applied())])
    );
}

#[test]
fn snapshot_and_marks_are_written_before_apply() {
    let world = World::with(&set_bg(config(), Theme::Light, picture_bg(P)));
    world.fail(Op::SetFit, short());
    let _engine = start!(world, at("12:00"));

    let calls = world.calls();
    // The first change fails, so none after it is made.
    assert_eq!(mutations(&calls), vec![Call::SetFit(PIC_FIT)]);
    let before = state_before(&world, index(&calls, &Call::SetFit(PIC_FIT)));
    assert_eq!(before.own_background, Some(original_desktop()));
    assert_eq!(before.last_applied.unfinished, BTreeSet::from([a()]));
    assert!(!before.last_applied.backgrounds.contains_key(&a()));

    // The write after the theme keeps them.
    let theme_at = index(&calls, &Call::ApplyTheme(Theme::Light));
    let (last_index, last) = world.state_writes().last().cloned().unwrap();
    assert!(last_index > theme_at);
    assert_eq!(last.own_background, Some(original_desktop()));
    assert_eq!(last.last_applied.unfinished, BTreeSet::from([a()]));
    assert!(!last.last_applied.backgrounds.contains_key(&a()));
    assert_eq!(last.last_applied.theme, Some(Theme::Light));
}

#[test]
fn failed_snapshot_write_blocks_wallpaper() {
    use yaw_core::engine::Message;

    let world = World::with(&set_bg(config(), Theme::Light, color_bg(C_LIGHT)));
    world.fail_store(Op::Write, StoreFile::State, short());
    let mut engine = start!(world, at("12:00"));

    let calls = world.take();
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(world.desktop(), original_desktop());
    // The snapshot stays in memory for the retry.
    assert_eq!(engine.state().own_background, Some(original_desktop()));
    assert!(!engine.state().last_applied.backgrounds.contains_key(&a()));

    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_eq!(
        mutations(&calls),
        vec![clear_picture(&a()), Call::SetColor(C_LIGHT)]
    );
    let state = world.state_on_disk();
    assert_eq!(state.own_background, Some(original_desktop()));
    assert_eq!(state.last_applied.unfinished, BTreeSet::new());
    assert_eq!(
        state.last_applied.backgrounds,
        BTreeMap::from([(a(), AppliedBackground::Color { value: C_LIGHT })])
    );
}

// ---------------------------------------------------------------------------------------------
// "Don't change": snapshot and restore (§5.4)
// ---------------------------------------------------------------------------------------------

#[test]
fn slideshow_restore_starts_rotation_last() {
    let world = seeded_own(rotating_snapshot());
    let engine = start!(world, at("12:00"));

    let calls = world.calls();
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(ORIG_FIT),
            Call::SetColor(ORIG_COLOR),
            set_picture(&a(), &path(U)),
            Call::StartRotation(windows_slideshow()),
        ]
    );
    let state = world.state_on_disk();
    assert_eq!(
        state.last_applied.backgrounds,
        BTreeMap::from([(a(), AppliedBackground::Own)])
    );
    assert_eq!(state.last_applied.unfinished, BTreeSet::new());
    assert!(state.last_applied.own_missing.is_empty());
    assert_eq!(state.own_background, Some(rotating_snapshot()));
    assert_eq!(world.desktop(), rotating_snapshot());
    assert_eq!(shown!(engine), Vec::<Problem>::new());
}

#[test]
fn own_without_snapshot_never_reads_or_mutates_desktop() {
    let world = World::new(Some(&config()), Some(&State::default()), two_displays());
    let engine = start!(world, at("12:00"));

    let calls = world.calls();
    assert_eq!(count_op(&calls, Op::Current), 0);
    assert_eq!(count_op(&calls, Op::Exists), 0);
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(world.desktop(), two_displays());
    let state = world.state_on_disk();
    assert_eq!(
        state.last_applied.backgrounds,
        BTreeMap::from([(a(), AppliedBackground::Own), (b(), AppliedBackground::Own)])
    );
    assert_eq!(state.own_background, None);
    assert_eq!(shown!(engine), Vec::<Problem>::new());
}

#[test]
fn spotlight_restores_color_and_shows_problem() {
    use yaw_core::engine::Message;

    let spotlight = OwnBackground {
        rotation: Some(WindowsRotation::Spotlight),
        ..original_desktop()
    };
    let world = seeded_own(spotlight);
    let mut engine = start!(world, at("12:00"));

    let calls = world.take();
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(ORIG_FIT),
            Call::SetColor(ORIG_COLOR),
            clear_picture(&a()),
        ]
    );
    assert_eq!(shown!(engine), vec![Problem::SpotlightWasOn(light())]);
    assert_eq!(
        Problem::SpotlightWasOn(light()).action(),
        Some(ProblemAction::OpenBackgroundSettings)
    );
    assert_eq!(notified!(engine), vec![Problem::SpotlightWasOn(light())]);

    // A YAW background (Dark's color) ends Light's "Don't change" period and its problem.
    engine.handle(Message::Tick, &at("17:00"));
    let calls = world.take();
    assert_eq!(
        mutations(&calls),
        vec![clear_picture(&a()), Call::SetColor(C_DARK)]
    );
    assert_eq!(shown!(engine), Vec::<Problem>::new());
}

#[test]
fn new_display_is_saved_before_first_overwrite() {
    use yaw_core::engine::Message;

    let world = World::with(&set_bg(config(), Theme::Light, color_bg(C_LIGHT)));
    let mut engine = start!(world, at("12:00"));
    let mut screen = world.desktop();
    screen.pictures.insert(b(), Some(path(U2)));
    world.set_desktop(screen);
    world.take();

    engine.handle(Message::DisplaysChanged, &at("12:01"));
    let calls = world.calls();
    assert_eq!(
        mutations(&calls),
        vec![clear_picture(&b()), Call::SetColor(C_LIGHT)]
    );
    let before = state_before(&world, index(&calls, &clear_picture(&b())));
    assert_eq!(before.own_background, Some(two_displays()));
    assert_eq!(world.state_on_disk().own_background, Some(two_displays()));
    assert_eq!(
        world.state_on_disk().last_applied.backgrounds,
        BTreeMap::from([
            (a(), AppliedBackground::Color { value: C_LIGHT }),
            (b(), AppliedBackground::Color { value: C_LIGHT }),
        ])
    );
}

#[test]
fn user_background_waits_for_next_desired_change() {
    use yaw_core::engine::Message;

    let world = World::with(&set_bg(config(), Theme::Light, slides_bg(DAY)));
    let mut engine = start!(world, at("12:00"));
    assert_eq!(world.desktop().pictures[&a()], Some(day("a.jpg")));
    // The user picks another picture by hand.
    let mut screen = world.desktop();
    screen.pictures.insert(a(), Some(path(U3)));
    world.set_desktop(screen.clone());
    world.take();

    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_eq!(count_op(&calls, Op::Current), 0);
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(world.desktop(), screen);

    // The next slideshow step saves the user's picture before it changes the display.
    engine.handle(Message::Tick, &at("12:05"));
    let calls = world.calls();
    let set_at = index(&calls, &set_picture(&a(), &day("b.jpg")));
    let before = state_before(&world, set_at);
    assert_eq!(
        before.own_background.unwrap().pictures,
        BTreeMap::from([(a(), Some(path(U3)))])
    );
    assert_eq!(
        world.state_on_disk().own_background.unwrap().pictures,
        BTreeMap::from([(a(), Some(path(U3)))])
    );
}

// ---------------------------------------------------------------------------------------------
// Settings (§6.5)
// ---------------------------------------------------------------------------------------------

#[test]
fn settings_save_before_apply_and_equal_settings_are_inert() {
    use yaw_core::engine::Message;

    let world = World::with(&config());
    let mut engine = start!(world, at("12:00"));
    world.take();

    let new = set_bg(config(), Theme::Light, color_bg(C_NEW));
    engine.handle(Message::Settings(new.clone()), &at("12:01"));
    let calls = world.calls();
    assert_in_order(
        &calls,
        &[
            Call::Write(StoreFile::Config),
            Call::Displays,
            Call::Current,
            Call::Write(StoreFile::State),
            clear_picture(&a()),
            Call::SetColor(C_NEW),
        ],
    );
    assert!(index(&calls, &Call::Write(StoreFile::Config)) < first_mutation(&calls).unwrap());
    let before = state_before(&world, first_mutation(&calls).unwrap());
    assert_eq!(before.own_background, Some(original_desktop()));
    assert_eq!(world.config_on_disk(), new);
    world.take();

    engine.handle(Message::Settings(new), &at("12:02"));
    let calls = world.take();
    assert_eq!(count_op(&calls, Op::Write), 0);
    assert_eq!(mutations(&calls), Vec::<Call>::new());
}

#[test]
fn inactive_settings_are_only_saved() {
    use yaw_core::engine::Message;

    let world = World::with(&colors_config());
    let mut engine = start!(world, at("12:00"));
    world.take();

    let new = set_bg(colors_config(), Theme::Dark, color_bg(C_NEW));
    engine.handle(Message::Settings(new.clone()), &at("12:01"));
    let calls = world.take();
    assert_eq!(count(&calls, &Call::Write(StoreFile::Config)), 1);
    assert_eq!(world.config_on_disk(), new);
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(themes(&calls), Vec::<Theme>::new());
    assert_eq!(world.desktop().color, C_LIGHT);

    engine.handle(Message::Tick, &at("17:00"));
    let calls = world.take();
    assert_eq!(
        mutations(&calls),
        vec![clear_picture(&a()), Call::SetColor(C_NEW)]
    );
    assert_eq!(themes(&calls), vec![Theme::Dark]);
}

#[test]
fn paused_settings_wait_for_resume() {
    use yaw_core::engine::Message;

    let world = World::with(&colors_config());
    let mut engine = start!(world, at("12:00"));
    engine.handle(
        Message::Control(Action::Pause(PauseKind::UntilResumed)),
        &at("12:01"),
    );
    world.take();

    let new = set_bg(colors_config(), Theme::Light, color_bg(C_NEW));
    engine.handle(Message::Settings(new.clone()), &at("12:02"));
    let calls = world.take();
    assert_eq!(count(&calls, &Call::Write(StoreFile::Config)), 1);
    assert_eq!(world.config_on_disk(), new);
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(world.desktop().color, C_LIGHT);

    engine.handle(Message::Control(Action::Resume), &at("12:03"));
    let calls = world.take();
    assert_eq!(
        mutations(&calls),
        vec![clear_picture(&a()), Call::SetColor(C_NEW)]
    );
    assert_eq!(engine.state().pause, None);
}

#[test]
fn successful_settings_write_clears_value_problems_only() {
    use yaw_core::engine::Message;

    // An invalid value and an unrelated notice.
    let (bytes, fallback) = invalid_light_color();
    let world = World::with(&config());
    world.put_config_bytes(&bytes);
    let mut engine = start!(world, at("12:00"));
    engine.record_recovery();
    let invalid = Problem::InvalidValue("/light/background/color/value".to_string());
    assert_eq!(shown!(engine), vec![invalid, Problem::InternalErrorRecovered]);

    let new = set_bg(fallback, Theme::Dark, color_bg(C_NEW));
    engine.handle(Message::Settings(new.clone()), &at("12:01"));
    assert_eq!(world.config_on_disk(), new);
    assert_eq!(shown!(engine), vec![Problem::InternalErrorRecovered]);

    // The set-aside notice stays until config.json next loads.
    let world = World::with(&config());
    world.put_config_bytes(b"{ broken");
    let mut engine = start!(world, at("12:00"));
    engine.record_recovery();
    assert_eq!(
        shown!(engine),
        vec![Problem::ConfigUnreadable, Problem::InternalErrorRecovered]
    );
    let new = set_bg(Config::default(), Theme::Dark, color_bg(C_NEW));
    engine.handle(Message::Settings(new.clone()), &at("12:01"));
    assert_eq!(world.config_on_disk(), new);
    assert_eq!(
        shown!(engine),
        vec![Problem::ConfigUnreadable, Problem::InternalErrorRecovered]
    );
}

#[test]
fn inactive_selection_change_clears_old_problems() {
    use yaw_core::engine::Message;

    const GONE: &str = "C:/Users/you/Pictures/Gone";
    const MIXED: &str = "C:/Users/you/Pictures/Mixed";
    let bad = path(&format!("{MIXED}/bad.jpg"));
    let good = path(&format!("{MIXED}/good.jpg"));
    let hdr = path(&format!("{MIXED}/x.jxr"));

    for (folder, problems) in [
        (GONE, vec![Problem::FolderMissing(dark())]),
        (
            MIXED,
            vec![
                Problem::HdrNeedsNewerWindows(dark(), std::num::NonZeroU32::new(1).unwrap()),
                Problem::PicturesSkipped(dark(), std::num::NonZeroU32::new(1).unwrap()),
            ],
        ),
    ] {
        let cfg = set_bg(config(), Theme::Dark, slides_bg(folder));
        let world = World::with(&cfg);
        world
            .folder
            .put(&path(MIXED), vec![hdr.clone(), bad.clone(), good.clone()]);
        world.set_check(&bad, Ok(PictureFormat::Other));
        let mut engine = start!(world, at("17:30"));
        let mut before = shown!(engine);
        before.sort_by_key(|problem| format!("{problem:?}"));
        assert_eq!(before, problems, "{folder}");

        // Light is shown: Dark's problems stay while it is inactive.
        engine.handle(Message::Control(Action::SwitchNow(Theme::Light)), &at("17:31"));
        let mut still = shown!(engine);
        still.sort_by_key(|problem| format!("{problem:?}"));
        assert_eq!(still, problems, "{folder}");
        world.take();

        // A new Dark folder: its old problems clear, nothing inactive is scanned or applied.
        let edited = set_bg(config(), Theme::Dark, slides_bg(NIGHT));
        engine.handle(Message::Settings(edited), &at("17:32"));
        let calls = world.take();
        assert_eq!(count_op(&calls, Op::Scan), 0, "{folder}");
        assert_eq!(count_op(&calls, Op::Check), 0, "{folder}");
        assert_eq!(mutations(&calls), Vec::<Call>::new(), "{folder}");
        assert!(
            !shown!(engine).iter().any(|problem| matches!(
                problem.check(),
                Check::Folder(_) | Check::Picture(_) | Check::Hdr(_)
            )),
            "{folder}: {:?}",
            shown!(engine)
        );

        // The old selection again starts fresh: its skipped picture is checked again.
        engine.handle(Message::Settings(cfg.clone()), &at("17:33"));
        engine.handle(Message::Control(Action::BackToSchedule), &at("17:34"));
        let calls = world.take();
        assert_eq!(themes(&calls), vec![Theme::Dark], "{folder}");
        if folder == MIXED {
            engine.handle(Message::NextBackground, &at("17:34:30"));
            let calls = world.take();
            assert_eq!(count(&calls, &Call::Check(bad.clone())), 1);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Single picture and background problems
// ---------------------------------------------------------------------------------------------

#[test]
fn single_picture_header_errors_keep_desktop() {
    use yaw_core::engine::Message;

    let gone = "C:/Users/you/Pictures/Single/gone.jpg";
    let text = "C:/Users/you/Pictures/Single/notes.txt";

    // A missing picture: PictureMissing at once.
    let world = World::with(&set_bg(config(), Theme::Light, picture_bg(gone)));
    let mut engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(count(&calls, &Call::Check(path(gone))), 1);
    assert_eq!(count_op(&calls, Op::Current), 0);
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(notified!(engine), vec![Problem::PictureMissing(light())]);
    assert_eq!(world.desktop(), original_desktop());

    // A container Windows can't show: PictureNotApplied at once.
    let world = World::with(&set_bg(config(), Theme::Light, picture_bg(P)));
    world.set_check(&path(P), Ok(PictureFormat::Other));
    let mut engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(count(&calls, &Call::Check(path(P))), 1);
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(notified!(engine), vec![Problem::PictureNotApplied(light())]);

    // An extension YAW doesn't show: no header check at all.
    let world = World::with(&set_bg(config(), Theme::Light, picture_bg(text)));
    let mut engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(count_op(&calls, Op::Check), 0);
    assert_eq!(count_op(&calls, Op::Current), 0);
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(notified!(engine), vec![Problem::PictureNotApplied(light())]);

    // A short-lived header failure shows at the third in a row.
    let world = World::with(&set_bg(config(), Theme::Light, picture_bg(P)));
    world.set_check(&path(P), Err(Failure::short_lived(FailureCause::NotReady)));
    let mut engine = start!(world, at("12:00"));
    assert_eq!(notified!(engine), Vec::<Problem>::new());
    engine.handle(Message::Tick, &at("12:01"));
    assert_eq!(notified!(engine), Vec::<Problem>::new());
    engine.handle(Message::Tick, &at("12:02"));
    assert_eq!(notified!(engine), vec![Problem::PictureNotApplied(light())]);
    let calls = world.take();
    assert_eq!(count(&calls, &Call::Check(path(P))), 3);
    assert_eq!(count_op(&calls, Op::Current), 0);
    assert_eq!(mutations(&calls), Vec::<Call>::new());
}

#[test]
fn single_hdr_requires_capability() {
    use yaw_core::engine::Message;

    let glow = "C:/Users/you/Pictures/Single/glow.JXR";
    let cfg = set_bg(config(), Theme::Light, picture_bg(glow));

    // Without HDR support: no header check, no change.
    let world = World::with(&cfg);
    let mut engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(count_op(&calls, Op::Check), 0);
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(
        notified!(engine),
        vec![Problem::HdrNeedsNewerWindows(
            light(),
            std::num::NonZeroU32::new(1).unwrap()
        )]
    );

    // With HDR support a JPEG XR picture applies, and the picture's problems clear.
    let mut world = World::with(&cfg);
    world.hdr = true;
    world.set_check(&path(glow), Err(Failure::lasting(FailureCause::Unsupported)));
    let mut engine = start!(world, at("12:00"));
    assert_eq!(shown!(engine), vec![Problem::PictureNotApplied(light())]);
    assert_eq!(mutations(&world.take()), Vec::<Call>::new());
    world.set_check(&path(glow), Ok(PictureFormat::JpegXr));
    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(PIC_FIT),
            Call::SetColor(PIC_FILL),
            set_picture(&a(), &path(glow)),
        ]
    );
    assert_eq!(shown!(engine), Vec::<Problem>::new());
}

#[test]
fn display_and_current_failures_retry() {
    use yaw_core::engine::Message;

    for op in [Op::Displays, Op::Current] {
        let world = World::with(&set_bg(config(), Theme::Light, color_bg(C_LIGHT)));
        for _ in 0..3 {
            world.fail(op, short());
        }
        let mut engine = start!(world, at("12:00"));
        assert_eq!(notified!(engine), Vec::<Problem>::new(), "{op:?}");
        engine.handle(Message::Tick, &at("12:01"));
        assert_eq!(notified!(engine), Vec::<Problem>::new(), "{op:?}");
        engine.handle(Message::Tick, &at("12:02"));
        assert_eq!(
            notified!(engine),
            vec![Problem::WallpaperNotApplied(light())],
            "{op:?}"
        );
        let calls = world.take();
        assert_eq!(count_op(&calls, op), 3, "{op:?}");
        assert_eq!(mutations(&calls), Vec::<Call>::new(), "{op:?}");
        assert_eq!(world.desktop(), original_desktop(), "{op:?}");

        engine.handle(Message::Tick, &at("12:03"));
        let calls = world.take();
        assert_eq!(
            mutations(&calls),
            vec![clear_picture(&a()), Call::SetColor(C_LIGHT)],
            "{op:?}"
        );
        assert_eq!(shown!(engine), Vec::<Problem>::new(), "{op:?}");
    }
}

// ---------------------------------------------------------------------------------------------
// Partial applies never lose the user's background (D12)
// ---------------------------------------------------------------------------------------------

#[test]
fn partial_picture_apply_records_finished_displays_only() {
    use yaw_core::engine::Message;

    let world = World::new(
        Some(&set_bg(config(), Theme::Light, picture_bg(P))),
        Some(&State::default()),
        two_displays(),
    );
    world.fail_set_picture_on(&b(), short());
    let mut engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(PIC_FIT),
            Call::SetColor(PIC_FILL),
            set_picture(&a(), &path(P)),
            set_picture(&b(), &path(P)),
        ]
    );
    let state = world.state_on_disk();
    assert_eq!(
        state.last_applied.backgrounds,
        BTreeMap::from([(a(), picture_applied())])
    );
    assert_eq!(state.last_applied.unfinished, BTreeSet::from([b()]));
    assert_eq!(state.own_background, Some(two_displays()));

    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(PIC_FIT),
            Call::SetColor(PIC_FILL),
            set_picture(&b(), &path(P)),
        ]
    );
    let state = world.state_on_disk();
    assert_eq!(
        state.last_applied.backgrounds,
        BTreeMap::from([(a(), picture_applied()), (b(), picture_applied())])
    );
    assert_eq!(state.last_applied.unfinished, BTreeSet::new());
    assert_eq!(state.own_background, Some(two_displays()));
}

#[test]
fn partial_color_retry_and_restore_preserve_snapshot() {
    use yaw_core::engine::Message;

    let original = rotating_snapshot();
    let world = World::new(
        Some(&set_bg(config(), Theme::Light, color_bg(C_LIGHT))),
        Some(&State::default()),
        original.clone(),
    );
    world.fail(Op::SetColor, short());
    let mut engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(
        mutations(&calls),
        vec![clear_picture(&a()), Call::SetColor(C_LIGHT)]
    );
    let state = world.state_on_disk();
    assert_eq!(state.last_applied.unfinished, BTreeSet::from([a()]));
    assert!(!state.last_applied.backgrounds.contains_key(&a()));
    assert_eq!(state.own_background, Some(original.clone()));

    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_eq!(
        mutations(&calls),
        vec![clear_picture(&a()), Call::SetColor(C_LIGHT)]
    );
    let state = world.state_on_disk();
    assert_eq!(state.own_background, Some(original.clone()));
    assert_eq!(state.last_applied.unfinished, BTreeSet::new());

    // "Don't change" brings back the user's picture, fit, color and rotation.
    engine.handle(Message::Settings(config()), &at("12:02"));
    let calls = world.take();
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(ORIG_FIT),
            Call::SetColor(ORIG_COLOR),
            set_picture(&a(), &path(U)),
            Call::StartRotation(windows_slideshow()),
        ]
    );
    assert_eq!(world.desktop(), original);
}

#[test]
fn interrupted_restore_keeps_original_rotation() {
    use yaw_core::engine::Message;

    let world = seeded_own(rotating_snapshot());
    world.fail(Op::StartRotation, short());
    let mut engine = start!(world, at("12:00"));
    let restore = vec![
        Call::SetFit(ORIG_FIT),
        Call::SetColor(ORIG_COLOR),
        set_picture(&a(), &path(U)),
        Call::StartRotation(windows_slideshow()),
    ];
    assert_eq!(mutations(&world.take()), restore);
    let state = world.state_on_disk();
    assert_eq!(state.last_applied.unfinished, BTreeSet::from([a()]));
    assert!(!state.last_applied.backgrounds.contains_key(&a()));
    assert_eq!(state.own_background, Some(rotating_snapshot()));

    engine.handle(Message::Tick, &at("12:01"));
    assert_eq!(mutations(&world.take()), restore);
    let state = world.state_on_disk();
    assert_eq!(state.last_applied.unfinished, BTreeSet::new());
    assert_eq!(
        state.last_applied.backgrounds,
        BTreeMap::from([(a(), AppliedBackground::Own)])
    );
    assert_eq!(state.own_background, Some(rotating_snapshot()));
    assert_eq!(world.desktop(), rotating_snapshot());
}

#[test]
fn restart_retries_unfinished_without_resnapshotting() {
    let world = World::with(&set_bg(config(), Theme::Light, color_bg(C_LIGHT)));
    world.fail(Op::SetColor, short());
    drop(start!(world, at("12:00")));
    assert_eq!(
        world.state_on_disk().last_applied.unfinished,
        BTreeSet::from([a()])
    );
    world.take();

    // A rebuilt engine whose retry fails again keeps the mark and the snapshot.
    world.fail(Op::SetColor, short());
    drop(start!(world, at("12:01")));
    let calls = world.take();
    assert_eq!(
        mutations(&calls),
        vec![clear_picture(&a()), Call::SetColor(C_LIGHT)]
    );
    let state = world.state_on_disk();
    assert_eq!(state.last_applied.unfinished, BTreeSet::from([a()]));
    assert_eq!(state.own_background, Some(original_desktop()));

    // The next one finishes; the mark clears only now.
    drop(start!(world, at("12:02")));
    let calls = world.take();
    assert_eq!(
        mutations(&calls),
        vec![clear_picture(&a()), Call::SetColor(C_LIGHT)]
    );
    let state = world.state_on_disk();
    assert_eq!(state.last_applied.unfinished, BTreeSet::new());
    assert_eq!(state.own_background, Some(original_desktop()));
    assert_eq!(
        state.last_applied.backgrounds,
        BTreeMap::from([(a(), AppliedBackground::Color { value: C_LIGHT })])
    );
}

#[test]
fn settings_over_unfinished_work_keep_original_snapshot() {
    use yaw_core::engine::Message;

    let world = World::with(&set_bg(config(), Theme::Light, color_bg(C_LIGHT)));
    world.fail(Op::SetColor, short());
    let mut engine = start!(world, at("12:00"));
    world.take();

    engine.handle(
        Message::Settings(set_bg(config(), Theme::Light, picture_bg(P))),
        &at("12:01"),
    );
    let calls = world.take();
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(PIC_FIT),
            Call::SetColor(PIC_FILL),
            set_picture(&a(), &path(P)),
        ]
    );
    let state = world.state_on_disk();
    assert_eq!(state.own_background, Some(original_desktop()));
    assert_eq!(state.last_applied.unfinished, BTreeSet::new());
    assert_eq!(
        state.last_applied.backgrounds,
        BTreeMap::from([(a(), picture_applied())])
    );

    engine.handle(Message::Settings(config()), &at("12:02"));
    let calls = world.take();
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(ORIG_FIT),
            Call::SetColor(ORIG_COLOR),
            set_picture(&a(), &path(U)),
        ]
    );
    assert_eq!(world.desktop(), original_desktop());
}

#[test]
fn settled_user_change_is_saved_while_other_display_unfinished() {
    // A is unfinished (YAW's picture may be half applied); B was settled with YAW's picture and the
    // user has since put another picture on it and changed the shared fit and color.
    let mut state = State {
        own_background: Some(two_displays()),
        ..State::default()
    };
    state.last_applied.theme = Some(Theme::Light);
    state.last_applied.backgrounds.insert(b(), picture_applied());
    state.last_applied.unfinished.insert(a());
    let screen = OwnBackground {
        pictures: BTreeMap::from([(a(), Some(path(P))), (b(), Some(path(U3)))]),
        fit: Fit::Tile,
        color: C_OTHER,
        rotation: None,
    };
    let world = World::seeded(&set_bg(config(), Theme::Light, picture_bg(P)), &state, screen);
    let _engine = start!(world, at("12:00"));

    let calls = world.calls();
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(PIC_FIT),
            Call::SetColor(PIC_FILL),
            set_picture(&a(), &path(P)),
        ]
    );
    let expected = OwnBackground {
        pictures: BTreeMap::from([(a(), Some(path(U))), (b(), Some(path(U3)))]),
        fit: ORIG_FIT,
        color: ORIG_COLOR,
        rotation: None,
    };
    let before = state_before(&world, first_mutation(&calls).unwrap());
    assert_eq!(before.own_background, Some(expected.clone()));
    let state = world.state_on_disk();
    assert_eq!(state.own_background, Some(expected));
    assert_eq!(state.last_applied.unfinished, BTreeSet::new());
    assert_eq!(world.desktop().pictures[&b()], Some(path(U3)));
}

#[test]
fn disconnected_unfinished_display_retries_on_return() {
    use yaw_core::engine::Message;

    let world = World::new(
        Some(&set_bg(config(), Theme::Light, picture_bg(P))),
        Some(&State::default()),
        two_displays(),
    );
    world.fail_set_picture_on(&b(), short());
    let mut engine = start!(world, at("12:00"));
    assert_eq!(
        world.state_on_disk().last_applied.unfinished,
        BTreeSet::from([b()])
    );

    // B is disconnected: its mark and its saved picture stay, nothing addresses it.
    let mut screen = world.desktop();
    let b_picture = screen.pictures.remove(&b()).unwrap();
    world.set_desktop(screen.clone());
    world.take();
    engine.handle(Message::DisplaysChanged, &at("12:01"));
    let calls = world.take();
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    let state = world.state_on_disk();
    assert_eq!(state.last_applied.unfinished, BTreeSet::from([b()]));
    assert_eq!(state.own_background, Some(two_displays()));

    // B is back: YAW finishes it with the original snapshot intact.
    screen.pictures.insert(b(), b_picture);
    world.set_desktop(screen);
    engine.handle(Message::DisplaysChanged, &at("12:02"));
    let calls = world.take();
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(PIC_FIT),
            Call::SetColor(PIC_FILL),
            set_picture(&b(), &path(P)),
        ]
    );
    let state = world.state_on_disk();
    assert_eq!(state.last_applied.unfinished, BTreeSet::new());
    assert_eq!(state.own_background, Some(two_displays()));
}

// ---------------------------------------------------------------------------------------------
// A missing own picture (D13)
// ---------------------------------------------------------------------------------------------

/// "Don't change" restores the saved color because U is missing. Returns the started engine.
macro_rules! own_fallback {
    ($world:ident, $engine:ident) => {
        let $world = seeded_own(original_desktop());
        $world.folder.set_exists(&path(U), Some(false));
        let mut $engine = start!($world, at("12:00"));
    };
}

#[test]
fn missing_own_picture_recovers_without_global_changes() {
    use yaw_core::engine::Message;
    use yaw_core::state::OwnFallback;

    own_fallback!(world, engine);
    let calls = world.take();
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(ORIG_FIT),
            Call::SetColor(ORIG_COLOR),
            clear_picture(&a()),
        ]
    );
    let fallback = BTreeMap::from([(
        a(),
        OwnFallback {
            picture: path(U),
            color: ORIG_COLOR,
        },
    )]);
    assert_eq!(world.state_on_disk().last_applied.own_missing, fallback);
    assert_eq!(notified!(engine), vec![Problem::OwnPictureMissing(light())]);

    // Still missing: the notice stays without notifying again.
    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_eq!(count(&calls, &Call::Exists(path(U))), 1);
    assert_eq!(count_op(&calls, Op::Current), 0);
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(shown!(engine), vec![Problem::OwnPictureMissing(light())]);
    assert_eq!(notified!(engine), Vec::<Problem>::new());

    // Back: only the picture is put back; the shared fit and color are left alone.
    world.folder.set_exists(&path(U), None);
    engine.handle(Message::Tick, &at("12:02"));
    let calls = world.take();
    assert_in_order(
        &calls,
        &[Call::Exists(path(U)), Call::Current, set_picture(&a(), &path(U))],
    );
    assert_eq!(mutations(&calls), vec![set_picture(&a(), &path(U))]);
    assert!(world.state_on_disk().last_applied.own_missing.is_empty());
    assert_eq!(shown!(engine), Vec::<Problem>::new());
    assert_eq!(world.desktop(), original_desktop());
}

#[test]
fn own_recovery_respects_user_picture_color_or_rotation() {
    use yaw_core::engine::Message;

    let user_changes = [
        OwnBackground {
            pictures: BTreeMap::from([(a(), Some(path(U3)))]),
            ..original_desktop()
        },
        OwnBackground {
            pictures: BTreeMap::from([(a(), None)]),
            color: C_NEW,
            ..original_desktop()
        },
        OwnBackground {
            pictures: BTreeMap::from([(a(), Some(path(U3)))]),
            rotation: Some(windows_slideshow()),
            ..original_desktop()
        },
        OwnBackground {
            pictures: BTreeMap::from([(a(), None)]),
            rotation: Some(WindowsRotation::Spotlight),
            ..original_desktop()
        },
    ];
    for user in user_changes {
        own_fallback!(world, engine);
        notified!(engine);
        world.set_desktop(user.clone());
        world.take();

        engine.handle(Message::Tick, &at("12:01"));
        let calls = world.take();
        assert_eq!(mutations(&calls), Vec::<Call>::new(), "{user:?}");
        assert_eq!(
            shown!(engine),
            vec![Problem::OwnPictureMissing(light())],
            "{user:?}"
        );

        world.folder.set_exists(&path(U), None);
        engine.handle(Message::Tick, &at("12:02"));
        let calls = world.take();
        assert_eq!(mutations(&calls), Vec::<Call>::new(), "{user:?}");
        assert_eq!(world.desktop(), user, "{user:?}");
        assert!(
            world.state_on_disk().last_applied.own_missing.is_empty(),
            "{user:?}"
        );
        assert_eq!(shown!(engine), Vec::<Problem>::new(), "{user:?}");
    }
}

#[test]
fn current_error_defers_own_recovery() {
    use yaw_core::engine::Message;

    own_fallback!(world, engine);
    notified!(engine);
    world.take();

    world.folder.set_exists(&path(U), None);
    world.fail(Op::Current, Failure::lasting(FailureCause::Other));
    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_eq!(count_op(&calls, Op::Current), 1);
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert!(world.state_on_disk().last_applied.own_missing.contains_key(&a()));
    let shown = shown!(engine);
    assert!(shown.contains(&Problem::OwnPictureMissing(light())), "{shown:?}");
    assert!(
        shown.contains(&Problem::WallpaperNotApplied(light())),
        "{shown:?}"
    );

    // Readable again and still the fallback: the picture comes back and both problems clear.
    engine.handle(Message::Tick, &at("12:02"));
    let calls = world.take();
    assert_eq!(mutations(&calls), vec![set_picture(&a(), &path(U))]);
    assert!(world.state_on_disk().last_applied.own_missing.is_empty());
    assert_eq!(shown!(engine), Vec::<Problem>::new());
}

#[test]
fn own_recovery_failure_is_retried_as_unfinished() {
    use yaw_core::engine::Message;

    own_fallback!(world, engine);
    notified!(engine);
    world.take();

    // The recovery marks A unfinished before its call; the call fails, so A stays unfinished and
    // its entry is gone, but the missing-picture problem stays until A is finished.
    world.folder.set_exists(&path(U), None);
    world.fail(Op::SetPicture, short());
    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_eq!(mutations(&calls), vec![set_picture(&a(), &path(U))]);
    let state = world.state_on_disk();
    assert!(state.last_applied.own_missing.is_empty());
    assert_eq!(state.last_applied.unfinished, BTreeSet::from([a()]));
    assert!(!state.last_applied.backgrounds.contains_key(&a()));
    assert!(shown!(engine).contains(&Problem::OwnPictureMissing(light())));

    // The retry is an unfinished restore of A: fit, color and its picture.
    engine.handle(Message::Tick, &at("12:02"));
    let calls = world.take();
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(ORIG_FIT),
            Call::SetColor(ORIG_COLOR),
            set_picture(&a(), &path(U)),
        ]
    );
    let state = world.state_on_disk();
    assert!(state.last_applied.own_missing.is_empty());
    assert_eq!(state.last_applied.unfinished, BTreeSet::new());
    assert_eq!(
        state.last_applied.backgrounds,
        BTreeMap::from([(a(), AppliedBackground::Own)])
    );
    assert_eq!(shown!(engine), Vec::<Problem>::new());
    assert_eq!(world.desktop(), original_desktop());
}

/// The fallback for a missing U, then three short-lived Displays failures: WallpaperNotApplied shows.
macro_rules! fallback_with_wallpaper_problem {
    ($world:ident, $engine:ident) => {
        own_fallback!($world, $engine);
        notified!($engine);
        for time in ["12:01", "12:02", "12:03"] {
            $world.fail(Op::Displays, short());
            $engine.handle(Message::Tick, &at(time));
        }
        assert_eq!(
            shown!($engine),
            vec![
                Problem::OwnPictureMissing(light()),
                Problem::WallpaperNotApplied(light())
            ]
        );
        $world.take();
    };
}

#[test]
fn wallpaper_problem_clears_while_own_picture_stays_missing() {
    use yaw_core::engine::Message;
    use yaw_core::state::OwnFallback;

    fallback_with_wallpaper_problem!(world, engine);

    // Displays works again, nothing changes, U is still missing: the check succeeded.
    engine.handle(Message::Tick, &at("12:04"));
    let calls = world.take();
    assert_eq!(count(&calls, &Call::Exists(path(U))), 1);
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(count(&calls, &Call::Write(StoreFile::State)), 0);
    assert_eq!(
        world.state_on_disk().last_applied.own_missing,
        BTreeMap::from([(
            a(),
            OwnFallback {
                picture: path(U),
                color: ORIG_COLOR,
            },
        )])
    );
    assert_eq!(shown!(engine), vec![Problem::OwnPictureMissing(light())]);
}

#[test]
fn wallpaper_problem_clears_when_own_exists_is_unknown() {
    use yaw_core::engine::Message;

    fallback_with_wallpaper_problem!(world, engine);

    // Whether U exists can't be told: still missing for YAW, and not a wallpaper failure.
    world.fail(Op::Exists, short());
    engine.handle(Message::Tick, &at("12:04"));
    let calls = world.take();
    assert_eq!(count(&calls, &Call::Exists(path(U))), 1);
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert!(world.state_on_disk().last_applied.own_missing.contains_key(&a()));
    assert_eq!(shown!(engine), vec![Problem::OwnPictureMissing(light())]);
}

#[test]
fn own_background_problems_reappear_after_restart() {
    // The missing picture.
    own_fallback!(world, engine);
    assert_eq!(notified!(engine), vec![Problem::OwnPictureMissing(light())]);
    drop(engine);
    world.take();
    let mut engine = start!(world, at("12:01"));
    let calls = world.take();
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(notified!(engine), vec![Problem::OwnPictureMissing(light())]);

    // Spotlight.
    let world = seeded_own(OwnBackground {
        rotation: Some(WindowsRotation::Spotlight),
        ..original_desktop()
    });
    let mut engine = start!(world, at("12:00"));
    assert_eq!(notified!(engine), vec![Problem::SpotlightWasOn(light())]);
    drop(engine);
    world.take();
    let mut engine = start!(world, at("12:01"));
    let calls = world.take();
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(notified!(engine), vec![Problem::SpotlightWasOn(light())]);
}

#[test]
fn identical_check_does_not_rewrite_state() {
    use yaw_core::engine::Message;

    let cfg = set_bg(config(), Theme::Light, color_bg(C_LIGHT));
    let world = World::with(&cfg);
    let mut engine = start!(world, at("12:00"));
    world.take();

    engine.handle(Message::Tick, &at("12:01"));
    engine.handle(Message::Settings(cfg.clone()), &at("12:02"));
    let calls = world.take();
    assert_eq!(count_op(&calls, Op::Write), 0);
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(&world.state_on_disk(), engine.state());
    assert_eq!(engine.config(), &cfg);
}
