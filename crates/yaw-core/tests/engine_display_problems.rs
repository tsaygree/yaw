#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Problems at the setting a display uses (DESIGN.md §4.5, §6.6, §6.7): a display's own settings
//! get their own folder, picture, HDR, WebP, skipped-picture, wallpaper and "Don't change"
//! problems, shown with the display's key; another setting's success or failure leaves them alone.
//! A change of an own selection clears its checks, removing own settings clears every check of them,
//! and a "Don't change" period lasts while the display's setting is "Don't change": a disconnected
//! display keeps its problem, a paused Next elsewhere ends nothing.
//!
//! The engine is imported inside each test (its macros too). All data is synthetic.

#[macro_use]
mod engine_support;
mod drawn_support;

use std::num::NonZeroU32;
use std::path::PathBuf;

use drawn_support::*;
use engine_support::*;
use yaw_core::appearance::Theme;
use yaw_core::config::{Background, Config, Mode, Source};
use yaw_core::contract::{ProblemKind, ProblemPlace};
use yaw_core::fakes::{Call, Op};
use yaw_core::interfaces::{Failure, FailureCause, PictureFormat, StoreFile, WebpDecoder};
use yaw_core::problems::{BackgroundSetting, Check, Problem, Setting};
use yaw_core::state::{AppliedBackground, DisplayKey, OwnBackground, State, WindowsRotation};

const MISSING: &str = "C:/Users/you/Pictures/Missing";
const MISSING2: &str = "C:/Users/you/Pictures/Missing2";
const EMPTY: &str = "C:/Users/you/Pictures/Empty";
const REFUSED: &str = "C:/Users/you/Pictures/Refused";
const GONE: &str = "C:/Users/you/Pictures/Single/gone.jpg";
const WEBP: &str = "C:/Users/you/Pictures/Single/sun.webp";

fn one() -> NonZeroU32 {
    NonZeroU32::MIN
}

fn short() -> Failure {
    Failure::short_lived(FailureCause::Other)
}

fn lasting() -> Failure {
    Failure::lasting(FailureCause::Other)
}

fn own_a(theme: Theme) -> BackgroundSetting {
    own_setting(&a(), theme)
}

fn refused(name: &str) -> PathBuf {
    path(&format!("{REFUSED}/{name}"))
}

/// Shared Light: YAW's single picture P. A's own Light: `own`.
fn a_own_light(own: Background) -> Config {
    set_own(
        set_bg(config(), Theme::Light, picture_bg(P)),
        &a(),
        Theme::Light,
        Some(own),
    )
}

fn at_shared(problems: &[Problem], theme: Theme) -> Vec<Problem> {
    problems
        .iter()
        .filter(|p| p.setting() == Setting::Background(BackgroundSetting::shared(theme)))
        .cloned()
        .collect()
}

/// REFUSED holds r1 (refused by its header) and r2.
fn put_refused(world: &World) {
    world
        .folder
        .put(&path(REFUSED), vec![refused("r1.jpg"), refused("r2.jpg")]);
    world.set_check(
        &refused("r1.jpg"),
        Err(Failure::lasting(FailureCause::Unsupported)),
    );
}

#[test]
fn selection_problems_belong_to_the_resolved_setting() {
    use yaw_core::engine::Message;

    struct Case {
        label: &'static str,
        own: Background,
        arm: fn(&World),
        problem: Problem,
    }
    let own = own_a(Theme::Light);
    let cases = [
        Case {
            label: "folder missing",
            own: slides_bg(MISSING),
            arm: |_| {},
            problem: Problem::FolderMissing(own.clone()),
        },
        Case {
            label: "folder unreadable",
            own: slides_bg(NIGHT),
            arm: |world| world.fail(Op::Scan, Failure::lasting(FailureCause::AccessDenied)),
            problem: Problem::FolderUnreadable(own.clone()),
        },
        Case {
            label: "folder empty",
            own: slides_bg(EMPTY),
            arm: |world| world.folder.put(&path(EMPTY), vec![]),
            problem: Problem::FolderEmpty(own.clone()),
        },
        Case {
            label: "picture missing",
            own: picture_bg("C:/Users/you/Pictures/Single/gone2.jpg"),
            arm: |_| {},
            problem: Problem::PictureMissing(own.clone()),
        },
        Case {
            label: "picture not applied",
            own: picture_bg("C:/Users/you/Pictures/Single/notes.txt"),
            arm: |_| {},
            problem: Problem::PictureNotApplied(own.clone()),
        },
        Case {
            label: "hdr",
            own: picture_bg("C:/Users/you/Pictures/Single/sun.jxr"),
            arm: |_| {},
            problem: Problem::HdrNeedsNewerWindows(own.clone(), one()),
        },
        Case {
            label: "webp",
            own: picture_bg(WEBP),
            arm: |world| world.folder.set_webp_decoder(Ok(WebpDecoder::Missing)),
            problem: Problem::WebpDecoderMissing(own.clone(), one()),
        },
        Case {
            label: "skipped",
            own: slides_bg(REFUSED),
            arm: put_refused,
            problem: Problem::PicturesSkipped(own.clone(), one()),
        },
    ];
    for case in cases {
        let label = case.label;
        let world = World::new(
            Some(&a_own_light(case.own.clone())),
            Some(&State::default()),
            two_displays(),
        );
        (case.arm)(&world);
        let mut engine = start!(world, at("12:00"));
        let shown = shown!(engine);
        assert!(shown.contains(&case.problem), "{label}: {shown:?}");
        assert_eq!(at_shared(&shown, Theme::Light), Vec::<Problem>::new(), "{label}");
        assert_eq!(
            last_of(engine.state(), &b()),
            Some(applied_picture(&path(P), PIC_FIT, PIC_FILL)),
            "{label}: B's setting works, shown with its own look beside held A"
        );

        // The shared setting fails too: each problem stays at its own setting.
        (case.arm)(&world);
        let broken = set_bg(engine.config().clone(), Theme::Light, picture_bg(GONE));
        engine.handle(Message::Settings(broken), &at("12:01"));
        let shown = shown!(engine);
        assert!(shown.contains(&case.problem), "{label}: {shown:?}");
        assert!(
            shown.contains(&Problem::PictureMissing(light())),
            "{label}: {shown:?}"
        );
    }
}

fn shows(world: &World, display: &DisplayKey) -> Option<PathBuf> {
    world.desktop().pictures.get(display).cloned().flatten()
}

#[test]
fn problem_views_include_display_key() {
    let cfg = set_own(
        set_bg(config(), Theme::Light, slides_bg(MISSING2)),
        &a(),
        Theme::Light,
        Some(slides_bg(MISSING)),
    );
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    let engine = start!(world, at("12:00"));
    let views = engine.snapshot(&at("12:00")).problems;
    let folder: Vec<_> = views
        .iter()
        .filter(|view| view.kind == ProblemKind::FolderMissing)
        .map(|view| view.at.clone())
        .collect();
    assert!(
        folder.contains(&ProblemPlace::Background {
            theme: Theme::Light,
            display: Some("A".to_string()),
        }),
        "{folder:?}"
    );
    assert!(folder.contains(&ProblemPlace::Background {
        theme: Theme::Light,
        display: None,
    }));
    assert_eq!(folder.len(), 2);
}

#[derive(Debug, Clone, Copy)]
enum Change {
    Folder,
    Subfolders,
    Mode,
    Source,
    PicturePath,
}

#[test]
fn selection_change_and_removal_clear_own_checks() {
    use yaw_core::engine::Message;

    // Active theme: removing A's own settings clears its checks and its playback.
    let world = World::new(
        Some(&a_own_light(slides_bg(REFUSED))),
        Some(&State::default()),
        two_displays(),
    );
    put_refused(&world);
    let mut engine = start!(world, at("12:00"));
    let skipped = Problem::PicturesSkipped(own_a(Theme::Light), one());
    assert!(shown!(engine).contains(&skipped), "{:?}", shown!(engine));
    assert_eq!(
        last_of(engine.state(), &a()),
        Some(applied_picture(&refused("r2.jpg"), SLIDE_FIT, SLIDE_FILL)),
        "A shows r2 with its own look"
    );

    let removed = set_own(engine.config().clone(), &a(), Theme::Light, None);
    engine.handle(Message::Settings(removed), &at("12:01"));
    assert!(!shown!(engine).contains(&skipped));
    assert_eq!(shows(&world, &a()), Some(path(P)));

    // Added again: no stale skipped picture comes back.
    world.set_check(&refused("r1.jpg"), Ok(PictureFormat::Jpeg));
    let again = set_own(
        engine.config().clone(),
        &a(),
        Theme::Light,
        Some(slides_bg(REFUSED)),
    );
    engine.handle(Message::Settings(again), &at("12:02"));
    assert!(
        !shown!(engine)
            .iter()
            .any(|p| p.check() == Check::Picture(own_a(Theme::Light))),
        "{:?}",
        shown!(engine)
    );

    // Inactive theme: a changed own Dark selection clears its checks while Light is active.
    for change in [
        Change::Folder,
        Change::Subfolders,
        Change::Mode,
        Change::Source,
        Change::PicturePath,
    ] {
        let own_dark = match change {
            Change::PicturePath => picture_bg(GONE),
            _ => slides_bg(MISSING),
        };
        let problem = match change {
            Change::PicturePath => Problem::PictureMissing(own_a(Theme::Dark)),
            _ => Problem::FolderMissing(own_a(Theme::Dark)),
        };
        let cfg = set_own(
            set_bg(
                set_bg(config(), Theme::Light, picture_bg(P)),
                Theme::Dark,
                color_bg(C_DARK),
            ),
            &a(),
            Theme::Dark,
            Some(own_dark),
        );
        let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
        let mut engine = start!(world, at("17:00"));
        assert!(
            shown!(engine).contains(&problem),
            "{change:?}: {:?}",
            shown!(engine)
        );
        engine.handle(Message::Tick, &next_day("08:00"));
        assert!(
            shown!(engine).contains(&problem),
            "{change:?}: kept while Light is active"
        );

        let mut changed = engine.config().clone();
        let dark = &mut changed
            .displays
            .get_mut(&a())
            .and_then(|entry| entry.dark.as_mut())
            .unwrap()
            .background;
        match change {
            Change::Folder => dark.picture_slideshow.folder = Some(path(NIGHT)),
            Change::Subfolders => dark.picture_slideshow.include_subfolders = true,
            Change::Mode => dark.mode = Mode::Single,
            Change::Source => dark.source = Source::Color,
            Change::PicturePath => dark.picture.path = Some(path(P)),
        }
        engine.handle(Message::Settings(changed), &next_day("08:01"));
        assert!(
            !shown!(engine).contains(&problem),
            "{change:?}: cleared by the change"
        );
    }

    // Removing own settings clears their wallpaper check.
    let world = World::new(
        Some(&a_own_light(picture_bg(&night("c.jpg").to_string_lossy()))),
        Some(&State::default()),
        two_displays(),
    );
    world.fail_set_picture_on(&a(), lasting());
    let mut engine = start!(world, at("12:00"));
    let wallpaper = Problem::WallpaperNotApplied(own_a(Theme::Light));
    assert!(shown!(engine).contains(&wallpaper), "{:?}", shown!(engine));
    let removed = set_own(engine.config().clone(), &a(), Theme::Light, None);
    engine.handle(Message::Settings(removed), &at("12:01"));
    assert!(!shown!(engine).contains(&wallpaper));

    // ... and their "Don't change" check.
    let mut state = State {
        own_background: Some(OwnBackground {
            rotation: Some(WindowsRotation::Spotlight),
            ..two_displays()
        }),
        ..State::default()
    };
    state.last_applied.theme = Some(Theme::Light);
    for display in [a(), b()] {
        state
            .last_applied
            .backgrounds
            .insert(display, applied_picture(&path(P), PIC_FIT, PIC_FILL));
    }
    let desktop = desktop_of(&[(a(), Some(P)), (b(), Some(P))], PIC_FIT, PIC_FILL);
    let world = World::seeded(&a_own_light(own_bg()), &state, desktop);
    let mut engine = start!(world, at("12:00"));
    let spotlight = Problem::SpotlightWasOn(own_a(Theme::Light));
    assert!(shown!(engine).contains(&spotlight), "{:?}", shown!(engine));
    let removed = set_own(engine.config().clone(), &a(), Theme::Light, None);
    engine.handle(Message::Settings(removed), &at("12:01"));
    assert!(!shown!(engine).contains(&spotlight));
}

/// A and B "Don't change" (own Light settings) beside C on YAW's P; Light shared P, Dark a color.
fn two_own_beside_yaw(spotlight: bool) -> World {
    let cfg = set_own(
        set_own(
            set_bg(
                set_bg(config(), Theme::Light, picture_bg(P)),
                Theme::Dark,
                color_bg(C_DARK),
            ),
            &a(),
            Theme::Light,
            Some(own_bg()),
        ),
        &b(),
        Theme::Light,
        Some(own_bg()),
    );
    let mut state = State::default();
    let mut saved = three_displays();
    if spotlight {
        saved.rotation = Some(WindowsRotation::Spotlight);
    }
    state.own_background = Some(saved);
    state.last_applied.theme = Some(Theme::Light);
    for display in [a(), b(), c()] {
        state
            .last_applied
            .backgrounds
            .insert(display, applied_picture(&path(P), PIC_FIT, PIC_FILL));
    }
    let desktop = desktop_of(
        &[(a(), Some(P)), (b(), Some(P)), (c(), Some(P))],
        PIC_FIT,
        PIC_FILL,
    );
    let world = World::seeded(&cfg, &state, desktop);
    if !spotlight {
        world.folder.set_exists(&path(U), Some(false));
        world.folder.set_exists(&path(U2), Some(false));
    }
    world
}

#[test]
fn disconnected_period_stays_until_genuine_end() {
    use yaw_core::engine::Message;

    for spotlight in [true, false] {
        let label = if spotlight { "spotlight" } else { "missing" };
        let problem = |display: &DisplayKey| {
            let at = own_setting(display, Theme::Light);
            if spotlight {
                Problem::SpotlightWasOn(at)
            } else {
                Problem::OwnPictureMissing(at)
            }
        };
        let world = two_own_beside_yaw(spotlight);
        let mut engine = start!(world, at("12:00"));
        assert!(
            shown!(engine).contains(&problem(&a())),
            "{label}: {:?}",
            shown!(engine)
        );
        assert!(shown!(engine).contains(&problem(&b())), "{label}");

        // A disconnects: its period isn't evaluated and stays.
        let mut desktop = world.desktop();
        desktop.pictures.remove(&a());
        world.set_desktop(desktop);
        engine.handle(Message::DisplaysChanged, &at("12:01"));
        assert!(shown!(engine).contains(&problem(&a())), "{label}");
        assert!(shown!(engine).contains(&problem(&b())), "{label}");

        // Removing A's settings ends it, though A is disconnected.
        let removed = set_own(engine.config().clone(), &a(), Theme::Light, None);
        engine.handle(Message::Settings(removed), &at("12:02"));
        assert!(!shown!(engine).contains(&problem(&a())), "{label}");
        assert!(shown!(engine).contains(&problem(&b())), "{label}");

        // The theme switch ends B's Light period.
        engine.handle(Message::Tick, &at("17:00"));
        assert!(!shown!(engine).contains(&problem(&b())), "{label}");
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum End {
    Apply,
    Removal,
}

#[test]
fn paused_next_keeps_held_own_problems() {
    use yaw_core::engine::Message;
    use yaw_core::manual_control::{Action, PauseKind};

    for pending in [false, true] {
        for spotlight in [true, false] {
            for end in [End::Apply, End::Removal] {
                let label = format!("pending {pending}, spotlight {spotlight}, {end:?}");
                let problem = if spotlight {
                    Problem::SpotlightWasOn(own_a(Theme::Light))
                } else {
                    Problem::OwnPictureMissing(own_a(Theme::Light))
                };
                let mut saved = two_displays();
                if spotlight {
                    saved.rotation = Some(WindowsRotation::Spotlight);
                }
                let mut state = State {
                    own_background: Some(saved),
                    ..State::default()
                };
                state.last_applied.theme = Some(Theme::Light);
                for display in [a(), b()] {
                    state
                        .last_applied
                        .backgrounds
                        .insert(display, applied_picture(&path(P), PIC_FIT, PIC_FILL));
                }
                // Pending: B follows the shared slideshow from the start, A waits. Finished: every
                // display is "Don't change" first (v1 restore), then B gets its own slideshow.
                let shared = if pending { slides_bg(DAY) } else { own_bg() };
                let cfg = set_own(
                    set_bg(config(), Theme::Light, shared),
                    &a(),
                    Theme::Light,
                    Some(own_bg()),
                );
                let desktop = desktop_of(&[(a(), Some(P)), (b(), Some(P))], PIC_FIT, PIC_FILL);
                let world = World::seeded(&cfg, &state, desktop);
                if !spotlight {
                    world.folder.set_exists(&path(U), Some(false));
                }
                let mut engine = start!(world, at("12:00"));
                assert!(shown!(engine).contains(&problem), "{label}: {:?}", shown!(engine));
                if !pending {
                    let b_own = set_own(engine.config().clone(), &b(), Theme::Light, Some(slides_bg(DAY)));
                    engine.handle(Message::Settings(b_own), &at("12:01"));
                    assert_eq!(shows(&world, &b()), Some(day("a.jpg")), "{label}");
                }
                assert!(shown!(engine).contains(&problem), "{label}");
                let marker = |state: &State| {
                    (
                        state.last_applied.backgrounds.get(&a()).cloned(),
                        state.last_applied.unfinished.contains(&a()),
                    )
                };
                let a_marker = marker(engine.state());
                // Spotlight shows the saved color and finishes.
                if pending && !spotlight {
                    assert_eq!(a_marker, (None, true), "{label}");
                } else {
                    assert_eq!(a_marker, (Some(AppliedBackground::Own), false), "{label}");
                }
                notified!(engine);
                world.take();

                engine.handle(
                    Message::Control(Action::Pause(PauseKind::UntilResumed)),
                    &at("12:02"),
                );
                engine.handle(Message::NextBackground, &at("12:03"));
                let calls = world.take();
                assert_eq!(
                    set_pictures_of(&calls),
                    vec![set_picture(&b(), &day("b.jpg"))],
                    "{label}: B moves"
                );
                assert_eq!(calls_on(&calls, &a()), Vec::<Call>::new(), "{label}");
                assert!(shown!(engine).contains(&problem), "{label}: the period goes on");
                assert_eq!(
                    notified!(engine),
                    Vec::<Problem>::new(),
                    "{label}: no new notification"
                );
                assert_eq!(marker(engine.state()), a_marker, "{label}");

                engine.handle(Message::Control(Action::Resume), &at("12:04"));
                assert!(
                    shown!(engine).contains(&problem),
                    "{label}: still \"Don't change\""
                );
                assert_eq!(calls_on(&world.take(), &a()), Vec::<Call>::new(), "{label}");

                let ended = match end {
                    End::Apply => set_own(engine.config().clone(), &a(), Theme::Light, Some(picture_bg(P))),
                    End::Removal => set_own(engine.config().clone(), &a(), Theme::Light, None),
                };
                engine.handle(Message::Settings(ended), &at("12:05"));
                assert!(!shown!(engine).contains(&problem), "{label}: the period ended");
            }
        }
    }
}

#[test]
fn wallpaper_failures_are_per_affected_setting() {
    use yaw_core::engine::Message;

    let cfg = a_own_light(picture_bg(&night("c.jpg").to_string_lossy()));
    let own_failed = Problem::WallpaperNotApplied(own_a(Theme::Light));
    let shared_failed = Problem::WallpaperNotApplied(light());

    // A failure that concerns every display: each changed display's setting.
    for op in [Op::Current, Op::SetFit, Op::SetColor] {
        let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
        world.fail(op, lasting());
        let mut engine = start!(world, at("12:00"));
        assert!(
            shown!(engine).contains(&own_failed),
            "{op:?}: {:?}",
            shown!(engine)
        );
        assert!(shown!(engine).contains(&shared_failed), "{op:?}");

        engine.handle(Message::Tick, &at("12:01"));
        assert!(
            !shown!(engine).contains(&own_failed),
            "{op:?}: cleared on success"
        );
        assert!(!shown!(engine).contains(&shared_failed), "{op:?}");
    }

    // The state write before the changes fails: no change, both displays stay marked (v1).
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    world.fail_store(Op::Write, StoreFile::State, lasting());
    let engine = start!(world, at("12:00"));
    assert_eq!(mutations(&world.take()), Vec::<Call>::new());
    assert!(engine.state().last_applied.unfinished.contains(&a()));
    assert!(engine.state().last_applied.unfinished.contains(&b()));
    assert!(shown!(engine).contains(&Problem::FilesNotAccessible));

    // B's own call fails: only B's setting; A's change completes.
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    world.fail_set_picture_on(&b(), lasting());
    let mut engine = start!(world, at("12:00"));
    assert!(shown!(engine).contains(&shared_failed), "{:?}", shown!(engine));
    assert!(!shown!(engine).contains(&own_failed));
    assert_eq!(
        last_of(engine.state(), &a()),
        Some(applied_picture(&night("c.jpg"), PIC_FIT, PIC_FILL))
    );
    engine.handle(Message::Tick, &at("12:01"));
    assert!(!shown!(engine).contains(&shared_failed));
    assert!(!shown!(engine).contains(&own_failed));

    // Short-lived failures of B show at the third in a row, at B's setting only.
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    world.fail_set_picture_on(&b(), short());
    let mut engine = start!(world, at("12:00"));
    for (index, time) in ["12:01", "12:02"].into_iter().enumerate() {
        assert!(!shown!(engine).contains(&shared_failed), "#{index}");
        world.fail_set_picture_on(&b(), short());
        engine.handle(Message::Tick, &at(time));
    }
    assert!(shown!(engine).contains(&shared_failed));
    assert!(!shown!(engine).contains(&own_failed));
}

#[test]
fn independent_checks_clear_on_recovery_only() {
    use yaw_core::engine::Message;

    // A and C have own folders that are missing; B follows the shared picture and works.
    let cfg = set_own(
        a_own_light(slides_bg(MISSING)),
        &c(),
        Theme::Light,
        Some(slides_bg(MISSING2)),
    );
    let world = World::new(Some(&cfg), Some(&State::default()), three_displays());
    let mut engine = start!(world, at("12:00"));
    let a_missing = Problem::FolderMissing(own_a(Theme::Light));
    let c_missing = Problem::FolderMissing(own_setting(&c(), Theme::Light));
    assert!(shown!(engine).contains(&a_missing), "{:?}", shown!(engine));
    assert!(shown!(engine).contains(&c_missing));
    let notified = notified!(engine);
    assert_eq!(notified.iter().filter(|p| **p == a_missing).count(), 1);
    assert_eq!(
        last_of(engine.state(), &b()),
        Some(applied_picture(&path(P), PIC_FIT, PIC_FILL)),
        "B shows P with its own look beside held A and C"
    );

    // C disconnects; a working B never clears A's problem.
    let mut desktop = world.desktop();
    desktop.pictures.remove(&c());
    world.set_desktop(desktop);
    engine.handle(Message::DisplaysChanged, &at("12:01"));
    engine.handle(Message::Tick, &at("12:02"));
    assert!(shown!(engine).contains(&a_missing));
    assert!(
        shown!(engine).contains(&c_missing),
        "disconnected C keeps its problem"
    );
    assert_eq!(notified!(engine), Vec::<Problem>::new(), "no second notification");

    // A's folder returns: only A's problem clears.
    world
        .folder
        .put(&path(MISSING), vec![path(&format!("{MISSING}/x.jpg"))]);
    engine.handle(Message::Tick, &at("12:03"));
    assert!(!shown!(engine).contains(&a_missing));
    assert!(shown!(engine).contains(&c_missing));
    assert_eq!(notified!(engine), Vec::<Problem>::new());

    // A WebP problem clears when the decoder works again.
    let world = World::new(
        Some(&a_own_light(picture_bg(WEBP))),
        Some(&State::default()),
        two_displays(),
    );
    world.folder.put(&path(SINGLE), vec![path(P), path(WEBP)]);
    world.folder.set_webp_decoder(Ok(WebpDecoder::Missing));
    let mut engine = start!(world, at("12:00"));
    let webp = Problem::WebpDecoderMissing(own_a(Theme::Light), one());
    assert!(shown!(engine).contains(&webp), "{:?}", shown!(engine));
    world.folder.set_webp_decoder(Ok(WebpDecoder::Works));
    engine.handle(Message::Tick, &at("12:01"));
    assert!(!shown!(engine).contains(&webp));
    assert_eq!(shows(&world, &a()), Some(path(WEBP)));
}

#[test]
fn an_output_failure_shows_only_on_the_setting_that_changes() {
    use yaw_core::engine::Message;

    // Shared Light C_LIGHT, set natively on two displays: A reads Nothing, so a preservation draws it.
    let cfg = set_bg(config(), Theme::Light, color_bg(C_LIGHT));
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    let mut engine = start!(world, at("12:00"));
    assert_eq!(world.desktop().pictures.get(&a()), Some(&None));
    world.take();

    // B gets its own single picture; every drawing output fails.
    let edited = set_own(
        engine.config().clone(),
        &b(),
        Theme::Light,
        Some(picture_bg(&format!("{NIGHT}/c.jpg"))),
    );
    world.fail(Op::Draw, lasting());
    engine.handle(Message::Settings(edited), &at("12:01"));
    let calls = world.take();
    assert_eq!(draws(&calls), vec![draw(&a(), drawn_color(C_LIGHT), None)]);
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    let shown = shown!(engine);
    assert!(
        shown.contains(&Problem::WallpaperNotApplied(own_setting(&b(), Theme::Light))),
        "{shown:?}"
    );
    assert!(
        !shown.contains(&Problem::WallpaperNotApplied(light())),
        "only the setting that changes: {shown:?}"
    );
}

#[test]
fn a_setter_failure_shows_only_on_the_setting_that_changes() {
    use yaw_core::engine::Message;

    // Shared Light C_LIGHT, set natively on two displays: A reads Nothing, so a preservation draws it.
    let cfg = set_bg(config(), Theme::Light, color_bg(C_LIGHT));
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    let mut engine = start!(world, at("12:00"));
    assert_eq!(world.desktop().pictures.get(&a()), Some(&None));
    world.take();

    // B gets its own single picture; every SetFit fails.
    let edited = set_own(
        engine.config().clone(),
        &b(),
        Theme::Light,
        Some(picture_bg(&format!("{NIGHT}/c.jpg"))),
    );
    world.fail(Op::SetFit, lasting());
    engine.handle(Message::Settings(edited), &at("12:01"));
    let shown = shown!(engine);
    assert!(
        shown.contains(&Problem::WallpaperNotApplied(own_setting(&b(), Theme::Light))),
        "{shown:?}"
    );
    assert!(
        !shown.contains(&Problem::WallpaperNotApplied(light())),
        "only the setting that changes: {shown:?}"
    );
}
