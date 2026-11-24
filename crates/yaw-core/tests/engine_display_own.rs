#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! "Don't change" on some displays (DESIGN.md §5.4, §6.7): beside displays YAW changes, a display
//! whose setting is "Don't change" gets just its own saved picture back; Windows' shared fit, color
//! and rotation stay as saved and are never replaced by YAW's. A display whose picture can't be shown
//! (Spotlight, a missing picture, no picture) shows the saved color, drawn: finished for Spotlight
//! and no picture, pending with its marker for a missing picture; and a held display never lets a
//! destructive restore run. When every display is "Don't change" again,
//! v1's group restore applies; when none is, nothing of YAW's look is saved as the user's.
//!
//! The engine is imported inside each test (its macros too). All data is synthetic: existence is
//! scripted on the fake folder.

#[macro_use]
mod engine_support;

use std::collections::BTreeMap;

use engine_support::*;
use yaw_core::appearance::Theme;
use yaw_core::config::{Background, Config};
use yaw_core::fakes::{Call, Op};
use yaw_core::interfaces::{Failure, FailureCause, PictureFormat, WebpDecoder};
use yaw_core::problems::{Check, Problem};
use yaw_core::state::{AppliedBackground, DisplayKey, OwnBackground, OwnFallback, State, WindowsRotation};

const MISSING: &str = "C:/Users/you/Pictures/Missing";
const WEBP: &str = "C:/Users/you/Pictures/Single/sun.webp";
/// A new picture the user set.
const X: &str = "C:/Users/you/Own/new.jpg";

fn q() -> std::path::PathBuf {
    night("c.jpg")
}

fn r() -> std::path::PathBuf {
    night("d.jpg")
}

fn yaw_p() -> AppliedBackground {
    applied_picture(&path(P), PIC_FIT, PIC_FILL)
}

fn yaw_q() -> AppliedBackground {
    applied_picture(&q(), PIC_FIT, PIC_FILL)
}

/// Shared Light `shared`; A's own Light setting is "Don't change".
fn a_own(shared: Background) -> Config {
    set_own(
        set_bg(config(), Theme::Light, shared),
        &a(),
        Theme::Light,
        Some(own_bg()),
    )
}

/// The saved snapshot `saved`, A and B last showing `a_last`/`b_last`, theme Light.
fn seeded_state(
    saved: Option<OwnBackground>,
    a_last: Option<AppliedBackground>,
    b_last: Option<AppliedBackground>,
) -> State {
    let mut state = State {
        own_background: saved,
        ..State::default()
    };
    state.last_applied.theme = Some(Theme::Light);
    if let Some(value) = a_last {
        state.last_applied.backgrounds.insert(a(), value);
    }
    if let Some(value) = b_last {
        state.last_applied.backgrounds.insert(b(), value);
    }
    state
}

fn screen(a_shows: Option<&std::path::Path>, b_shows: Option<&std::path::Path>) -> OwnBackground {
    OwnBackground {
        pictures: BTreeMap::from([
            (a(), a_shows.map(|p| p.to_path_buf())),
            (b(), b_shows.map(|p| p.to_path_buf())),
        ]),
        fit: PIC_FIT,
        color: PIC_FILL,
        rotation: None,
    }
}

fn spotlight(mut saved: OwnBackground) -> OwnBackground {
    saved.rotation = Some(WindowsRotation::Spotlight);
    saved
}

fn shows(world: &World, display: &DisplayKey) -> Option<std::path::PathBuf> {
    world.desktop().pictures.get(display).cloned().flatten()
}

fn unfinished(engine_state: &State, display: &DisplayKey) -> bool {
    engine_state.last_applied.unfinished.contains(display)
}

fn own_a() -> yaw_core::problems::BackgroundSetting {
    own_setting(&a(), Theme::Light)
}

/// A's saved U is missing (U2 is still there).
fn hide_u(world: &World) {
    world.folder.set_exists(&path(U), Some(false));
}

/// Every state write before the first desktop change marks `displays` unfinished.
fn assert_marked_before_change(world: &World, displays: &[DisplayKey], label: &str) {
    let calls = world.calls();
    let first = first_mutation(&calls).unwrap_or_else(|| panic!("{label}: a change in {calls:?}"));
    let (_, before) = world
        .state_writes()
        .into_iter()
        .rfind(|(index, _)| *index < first)
        .unwrap_or_else(|| panic!("{label}: a state write before the first change"));
    for display in displays {
        assert!(
            before.last_applied.unfinished.contains(display),
            "{label}: {display:?} marked before the first change"
        );
    }
}

#[test]
fn mixed_restores_only_each_own_picture() {
    let state = seeded_state(Some(two_displays()), Some(yaw_p()), Some(yaw_p()));
    let world = World::seeded(
        &a_own(picture_bg(P)),
        &state,
        screen(Some(&path(P)), Some(&path(P))),
    );
    let engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(
        shows(&world, &a()),
        Some(path(U)),
        "A shows its own picture again"
    );
    assert_eq!(last_of(engine.state(), &a()), Some(AppliedBackground::Own));
    assert!(!unfinished(engine.state(), &a()));
    assert_eq!(set_pictures_of(&calls), vec![set_picture(&a(), &path(U))]);
    assert_eq!(count_op(&calls, Op::ClearPicture), 0);
    assert_eq!(count_op(&calls, Op::StartRotation), 0);
    assert_eq!(engine.state().own_background, Some(two_displays()));
    assert_eq!(shows(&world, &b()), Some(path(P)));
    assert_eq!(last_of(engine.state(), &b()), Some(yaw_p()));
}

#[test]
fn mixed_unshown_shows_the_saved_color() {
    let no_picture = OwnBackground {
        pictures: BTreeMap::from([(a(), None), (b(), None)]),
        ..two_displays()
    };
    let cases = [
        (
            "missing",
            two_displays(),
            true,
            Some(Problem::OwnPictureMissing(own_a())),
        ),
        (
            "spotlight",
            spotlight(two_displays()),
            false,
            Some(Problem::SpotlightWasOn(own_a())),
        ),
        ("no picture", no_picture, false, None),
    ];
    for (label, saved, missing, problem) in cases {
        let state = seeded_state(Some(saved.clone()), Some(yaw_p()), Some(yaw_p()));
        let world = World::seeded(
            &a_own(picture_bg(P)),
            &state,
            screen(Some(&path(P)), Some(&path(P))),
        );
        if missing {
            hide_u(&world);
        }
        let engine = start!(world, at("12:00"));
        let calls = world.take();
        let on_a = calls_on(&calls, &a());
        assert!(
            matches!(on_a.as_slice(), [Call::SetPicture { picture, .. }] if *picture != path(P) && *picture != path(U)),
            "{label}: A shows the saved color, drawn: {on_a:?}"
        );
        assert_eq!(mutations(&calls), on_a, "{label}: one call, on A");
        if missing {
            assert!(unfinished(engine.state(), &a()), "{label}: A stays unfinished");
            assert_eq!(last_of(engine.state(), &a()), None, "{label}");
            assert_eq!(
                engine.state().last_applied.own_missing.get(&a()),
                Some(&OwnFallback {
                    picture: path(U),
                    color: ORIG_COLOR,
                }),
                "{label}: the fallback's marker"
            );
        } else {
            assert!(!unfinished(engine.state(), &a()), "{label}: A is finished");
            assert_eq!(
                last_of(engine.state(), &a()),
                Some(AppliedBackground::Own),
                "{label}"
            );
            assert!(
                !engine.state().last_applied.own_missing.contains_key(&a()),
                "{label}"
            );
        }
        assert_eq!(
            engine.state().own_background,
            Some(saved),
            "{label}: the snapshot stays"
        );
        let at_a: Vec<Problem> = shown!(engine)
            .into_iter()
            .filter(|p| p.check() == Check::OwnBackground(own_a()))
            .collect();
        assert_eq!(at_a, problem.into_iter().collect::<Vec<_>>(), "{label}");
        assert_ne!(shows(&world, &a()), Some(path(P)), "{label}");
    }
}

#[test]
fn unshown_old_yaw_picture_never_becomes_user_snapshot() {
    use yaw_core::engine::Message;

    // A showed YAW's P, which no setting names any more; its saved U is missing. B shows Q.
    let state = seeded_state(Some(two_displays()), Some(yaw_p()), Some(yaw_q()));
    let cfg = a_own(picture_bg(&q().to_string_lossy()));
    let world = World::seeded(&cfg, &state, screen(Some(&path(P)), Some(&q())));
    hide_u(&world);
    let mut engine = start!(world, at("12:00"));
    assert!(unfinished(engine.state(), &a()), "A waits for its picture");
    let saved_a = |engine_state: &State| {
        engine_state
            .own_background
            .as_ref()
            .and_then(|s| s.pictures.get(&a()).cloned())
    };
    assert_eq!(saved_a(engine.state()), Some(Some(path(U))));
    world.take();

    let changed = set_bg(
        engine.config().clone(),
        Theme::Light,
        picture_bg(&r().to_string_lossy()),
    );
    engine.handle(Message::Settings(changed), &at("12:01"));
    let calls = world.take();
    assert_eq!(set_pictures_of(&calls), vec![set_picture(&b(), &r())]);
    assert_eq!(
        saved_a(engine.state()),
        Some(Some(path(U))),
        "P is never saved as A's"
    );
    assert!(unfinished(engine.state(), &a()));
    drop(engine);

    let engine = start!(world, at("12:02"));
    let calls = world.take();
    assert_eq!(saved_a(engine.state()), Some(Some(path(U))));
    assert!(
        !engine
            .state()
            .own_background
            .as_ref()
            .unwrap()
            .pictures
            .values()
            .any(|p| p.as_deref() == Some(path(P).as_path())),
        "P never captured"
    );
    assert!(unfinished(engine.state(), &a()));
    assert_eq!(calls_on(&calls, &a()), Vec::<Call>::new());
}

#[test]
fn pending_reason_is_rederived_without_rewriting_state() {
    use yaw_core::engine::Message;

    let state = seeded_state(Some(two_displays()), Some(yaw_p()), Some(yaw_p()));
    let world = World::seeded(
        &a_own(picture_bg(P)),
        &state,
        screen(Some(&path(P)), Some(&path(P))),
    );
    hide_u(&world);
    let engine = start!(world, at("12:00"));
    assert!(unfinished(engine.state(), &a()), "A waits for its picture");
    let before = engine.state().clone();
    drop(engine);
    world.take();

    // A restart with nothing changed: the problem is back, nothing is called or written.
    let mut engine = start!(world, at("12:01"));
    let calls = world.take();
    assert!(shown!(engine).contains(&Problem::OwnPictureMissing(own_a())));
    assert_eq!(count_op(&calls, Op::Current), 0, "no reading just for A");
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(world.state_writes(), Vec::new());
    assert_eq!(engine.state(), &before);

    engine.handle(Message::Tick, &at("12:02"));
    let calls = world.take();
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(world.state_writes(), Vec::new());
    assert!(shown!(engine).contains(&Problem::OwnPictureMissing(own_a())));
}

#[test]
fn returning_saved_picture_restores_pending_target() {
    use yaw_core::engine::Message;

    // B follows a shared slideshow whose folder is missing: B is held and shows YAW's Q.
    let state = seeded_state(
        Some(two_displays()),
        Some(yaw_p()),
        Some(applied_picture(&q(), SLIDE_FIT, SLIDE_FILL)),
    );
    let mut desktop = screen(Some(&path(P)), Some(&q()));
    desktop.fit = SLIDE_FIT;
    desktop.color = SLIDE_FILL;
    let world = World::seeded(&a_own(slides_bg(MISSING)), &state, desktop);
    hide_u(&world);
    let mut engine = start!(world, at("12:00"));
    assert!(unfinished(engine.state(), &a()), "A waits for its picture");
    let calls = world.take();
    let on_a = calls_on(&calls, &a());
    assert!(
        matches!(on_a.as_slice(), [Call::SetPicture { picture, .. }] if *picture != path(P)),
        "A shows the saved color meanwhile: {on_a:?}"
    );
    assert_eq!(
        mutations(&calls),
        on_a,
        "only A, and no fit or color while B is held"
    );
    assert_eq!(
        engine.state().last_applied.own_missing.get(&a()),
        Some(&OwnFallback {
            picture: path(U),
            color: ORIG_COLOR,
        })
    );

    world.folder.set_exists(&path(U), None);
    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_eq!(
        mutations(&calls),
        vec![set_picture(&a(), &path(U))],
        "pictures only, B's look stays"
    );
    assert_eq!(last_of(engine.state(), &a()), Some(AppliedBackground::Own));
    assert!(!unfinished(engine.state(), &a()));
    assert_eq!(engine.state().own_background, Some(two_displays()));
    assert!(!shown!(engine).contains(&Problem::OwnPictureMissing(own_a())));
    assert_eq!(shows(&world, &b()), Some(q()));
    assert_eq!(
        (world.desktop().fit, world.desktop().color),
        (SLIDE_FIT, SLIDE_FILL)
    );
}

#[test]
fn mixed_to_all_own_uses_group_fallback_and_rotation() {
    use yaw_core::engine::Message;

    // Missing U: every display falls back to the saved color.
    let state = seeded_state(Some(two_displays()), Some(yaw_p()), Some(yaw_p()));
    let world = World::seeded(
        &a_own(picture_bg(P)),
        &state,
        screen(Some(&path(P)), Some(&path(P))),
    );
    hide_u(&world);
    let mut engine = start!(world, at("12:00"));
    assert!(
        unfinished(engine.state(), &a()),
        "missing: A waits for its picture"
    );
    world.take();
    let all_own = set_bg(engine.config().clone(), Theme::Light, own_bg());
    engine.handle(Message::Settings(all_own), &at("12:01"));
    let calls = world.calls();
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(ORIG_FIT),
            Call::SetColor(ORIG_COLOR),
            clear_picture(&a()),
            clear_picture(&b()),
        ]
    );
    assert_marked_before_change(&world, &[a(), b()], "missing");
    let state = engine.state();
    assert!(state.last_applied.unfinished.is_empty());
    assert_eq!(last_of(state, &a()), Some(AppliedBackground::Own));
    assert_eq!(last_of(state, &b()), Some(AppliedBackground::Own));
    assert_eq!(
        state.last_applied.own_missing,
        BTreeMap::from([
            (
                a(),
                OwnFallback {
                    picture: path(U),
                    color: ORIG_COLOR,
                },
            ),
            (
                b(),
                OwnFallback {
                    picture: path(U2),
                    color: ORIG_COLOR,
                },
            ),
        ])
    );
    assert!(shown!(engine).contains(&Problem::OwnPictureMissing(own_a())));
    assert!(shown!(engine).contains(&Problem::OwnPictureMissing(light())));

    // Spotlight: both show the saved color; no rotation can be started.
    let state = seeded_state(Some(spotlight(two_displays())), Some(yaw_p()), Some(yaw_p()));
    let world = World::seeded(
        &a_own(picture_bg(P)),
        &state,
        screen(Some(&path(P)), Some(&path(P))),
    );
    let mut engine = start!(world, at("12:00"));
    assert_eq!(
        last_of(engine.state(), &a()),
        Some(AppliedBackground::Own),
        "spotlight: A shows the saved color, finished"
    );
    world.take();
    let all_own = set_bg(engine.config().clone(), Theme::Light, own_bg());
    engine.handle(Message::Settings(all_own), &at("12:01"));
    let calls = world.calls();
    // A is already "Don't change".
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(ORIG_FIT),
            Call::SetColor(ORIG_COLOR),
            clear_picture(&b()),
        ]
    );
    assert_marked_before_change(&world, &[b()], "spotlight");
    assert!(engine.state().last_applied.unfinished.is_empty());
    assert_eq!(last_of(engine.state(), &a()), Some(AppliedBackground::Own));
    assert_eq!(last_of(engine.state(), &b()), Some(AppliedBackground::Own));
    assert!(shown!(engine).contains(&Problem::SpotlightWasOn(own_a())));
    assert!(shown!(engine).contains(&Problem::SpotlightWasOn(light())));

    // Windows' own slideshow: A got U back alone; then B joins and the rotation restarts.
    let mut rotating = two_displays();
    rotating.rotation = Some(windows_slideshow());
    let state = seeded_state(Some(rotating.clone()), Some(yaw_p()), Some(yaw_p()));
    let world = World::seeded(
        &a_own(picture_bg(P)),
        &state,
        screen(Some(&path(P)), Some(&path(P))),
    );
    let mut engine = start!(world, at("12:00"));
    assert_eq!(
        last_of(engine.state(), &a()),
        Some(AppliedBackground::Own),
        "rotation: A restored"
    );
    world.take();
    let all_own = set_bg(engine.config().clone(), Theme::Light, own_bg());
    engine.handle(Message::Settings(all_own), &at("12:01"));
    let calls = world.calls();
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(ORIG_FIT),
            Call::SetColor(ORIG_COLOR),
            set_picture(&b(), &path(U2)),
            Call::StartRotation(windows_slideshow()),
        ]
    );
    assert_marked_before_change(&world, &[b()], "rotation");
    assert!(engine.state().last_applied.unfinished.is_empty());
    assert_eq!(last_of(engine.state(), &b()), Some(AppliedBackground::Own));
    assert_eq!(engine.state().own_background, Some(rotating));
}

#[test]
fn mixed_to_all_yaw_never_saves_yaw_global_values() {
    use yaw_core::engine::Message;

    let state = seeded_state(Some(two_displays()), Some(yaw_p()), Some(yaw_p()));
    let world = World::seeded(
        &a_own(picture_bg(P)),
        &state,
        screen(Some(&path(P)), Some(&path(P))),
    );
    let mut engine = start!(world, at("12:00"));
    assert_eq!(
        shows(&world, &a()),
        Some(path(U)),
        "A shows its own picture again"
    );
    world.take();

    // The user sets another picture on A.
    let mut desktop = world.desktop();
    desktop.pictures.insert(a(), Some(path(X)));
    world.set_desktop(desktop);
    engine.handle(Message::Tick, &at("12:01"));
    assert_eq!(mutations(&world.take()), Vec::<Call>::new());

    // Every display follows YAW's picture again.
    let all_yaw = set_own(engine.config().clone(), &a(), Theme::Light, None);
    engine.handle(Message::Settings(all_yaw), &at("12:02"));
    let calls = world.take();
    assert_eq!(set_pictures_of(&calls), vec![set_picture(&a(), &path(P))]);
    assert_eq!(
        engine.state().own_background,
        Some(OwnBackground {
            pictures: BTreeMap::from([(a(), Some(path(X))), (b(), Some(path(U2)))]),
            fit: ORIG_FIT,
            color: ORIG_COLOR,
            rotation: None,
        }),
        "the user's new picture is saved, YAW's look is not"
    );
}

#[test]
fn first_mixed_snapshot_leaves_own_displays_untouched() {
    // A shows the user's picture: it stays, finished as "Don't change", without a call.
    let world = World::new(
        Some(&a_own(picture_bg(P))),
        Some(&State::default()),
        two_displays(),
    );
    let engine = start!(world, at("12:00"));
    assert_eq!(
        last_of(engine.state(), &a()),
        Some(AppliedBackground::Own),
        "A untouched"
    );
    let calls = world.calls();
    assert_eq!(calls_on(&calls, &a()), Vec::<Call>::new());
    assert!(!unfinished(engine.state(), &a()));
    assert_eq!(set_pictures_of(&calls), vec![set_picture(&b(), &path(P))]);
    let first = first_mutation(&calls).unwrap();
    assert!(
        world
            .state_writes()
            .iter()
            .any(|(index, s)| *index < first && s.own_background == Some(two_displays())),
        "the original screen is saved before B changes"
    );
    assert_eq!(shows(&world, &a()), Some(path(U)));

    // A shows no picture: it shows the saved color, drawn, and is finished without a problem.
    let bare = OwnBackground {
        pictures: BTreeMap::from([(a(), None), (b(), Some(path(U2)))]),
        ..two_displays()
    };
    let world = World::new(Some(&a_own(picture_bg(P))), Some(&State::default()), bare.clone());
    let engine = start!(world, at("12:00"));
    let calls = world.calls();
    let on_a = calls_on(&calls, &a());
    assert!(
        matches!(on_a.as_slice(), [Call::SetPicture { picture, .. }] if *picture != path(U)),
        "A without a picture shows the saved color, drawn: {on_a:?}"
    );
    assert_eq!(last_of(engine.state(), &a()), Some(AppliedBackground::Own));
    assert!(!unfinished(engine.state(), &a()));
    assert_eq!(engine.state().own_background, Some(bare));
    assert!(
        !shown!(engine)
            .iter()
            .any(|p| p.check() == Check::OwnBackground(own_a())),
        "{:?}",
        shown!(engine)
    );
    let changes = mutations(&calls);
    let color_at = changes
        .iter()
        .position(|call| *call == Call::SetColor(PIC_FILL))
        .expect("Windows' color is set");
    let a_at = changes
        .iter()
        .position(|call| on_a.contains(call))
        .expect("A's call");
    assert!(
        color_at > a_at,
        "A is covered before Windows' color changes: {changes:?}"
    );
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reason {
    Missing,
    Spotlight,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Held {
    Scan,
    Webp,
    Check,
}

#[test]
fn held_failure_cannot_enable_destructive_restore() {
    use yaw_core::engine::Message;

    for reason in [Reason::Missing, Reason::Spotlight] {
        for held in [Held::Scan, Held::Webp, Held::Check] {
            for applied_before in [true, false] {
                let label = format!("{reason:?} {held:?} applied before: {applied_before}");
                let saved = match reason {
                    Reason::Missing => two_displays(),
                    Reason::Spotlight => spotlight(two_displays()),
                };
                let shared = match held {
                    Held::Scan => slides_bg(MISSING),
                    Held::Webp => picture_bg(WEBP),
                    Held::Check => picture_bg(P),
                };
                let (b_last, b_shows) = if applied_before {
                    (Some(yaw_q()), q())
                } else {
                    (None, path(U2))
                };
                let state = seeded_state(Some(saved), Some(yaw_p()), b_last.clone());
                let world = World::seeded(&a_own(shared), &state, screen(Some(&path(P)), Some(&b_shows)));
                world.folder.put(&path(SINGLE), vec![path(P), path(WEBP)]);
                if reason == Reason::Missing {
                    hide_u(&world);
                }
                match held {
                    Held::Scan => {}
                    Held::Webp => world.folder.set_webp_decoder(Ok(WebpDecoder::Missing)),
                    Held::Check => {
                        world.set_check(&path(P), Err(Failure::lasting(FailureCause::Unsupported)))
                    }
                }
                let problem = match reason {
                    Reason::Missing => Problem::OwnPictureMissing(own_a()),
                    Reason::Spotlight => Problem::SpotlightWasOn(own_a()),
                };
                let desktop = world.desktop();

                for (round, time) in ["12:00", "12:01"].into_iter().enumerate() {
                    // The second round is a restart on the same files and desktop.
                    let engine = start!(world, at(time));
                    let calls = world.take();
                    match reason {
                        Reason::Missing => {
                            assert!(unfinished(engine.state(), &a()), "{label} #{round}: A waits")
                        }
                        Reason::Spotlight => assert_eq!(
                            last_of(engine.state(), &a()),
                            Some(AppliedBackground::Own),
                            "{label} #{round}: finished with the saved color"
                        ),
                    }
                    assert!(
                        shown!(engine).contains(&problem),
                        "{label} #{round}: {:?}",
                        shown!(engine)
                    );
                    if round == 0 {
                        let on_a = calls_on(&calls, &a());
                        assert!(
                            matches!(on_a.as_slice(), [Call::SetPicture { picture, .. }] if *picture != path(U) && *picture != path(P)),
                            "{label}: A shows the saved color, drawn: {on_a:?}"
                        );
                        assert_eq!(mutations(&calls), on_a, "{label}: nothing else");
                        let mut expected = desktop.clone();
                        expected.pictures.insert(a(), shows(&world, &a()));
                        assert_eq!(world.desktop(), expected, "{label}: only A changed");
                    } else {
                        assert_eq!(
                            mutations(&calls),
                            Vec::<Call>::new(),
                            "{label} #{round}: a restart makes no call"
                        );
                    }
                    assert_eq!(last_of(engine.state(), &b()), b_last, "{label} #{round}");
                    assert_eq!(
                        engine
                            .state()
                            .own_background
                            .as_ref()
                            .and_then(|s| s.pictures.get(&a()).cloned()),
                        Some(Some(path(U))),
                        "{label} #{round}: U stays saved"
                    );
                }

                // B recovers: the ordinary mixed rules; A still waits.
                let mut engine = start!(world, at("12:02"));
                world.take();
                let b_value = match held {
                    Held::Scan => {
                        world
                            .folder
                            .put(&path(MISSING), vec![path(&format!("{MISSING}/x.jpg"))]);
                        path(&format!("{MISSING}/x.jpg"))
                    }
                    Held::Webp => {
                        world.folder.set_webp_decoder(Ok(WebpDecoder::Works));
                        path(WEBP)
                    }
                    Held::Check => {
                        world.set_check(&path(P), Ok(PictureFormat::Jpeg));
                        path(P)
                    }
                };
                engine.handle(Message::Tick, &at("12:03"));
                let calls = world.take();
                assert_eq!(shows(&world, &b()), Some(b_value), "{label}: B applied");
                assert_eq!(calls_on(&calls, &a()), Vec::<Call>::new(), "{label}");
                assert_eq!(count_op(&calls, Op::ClearPicture), 0, "{label}");
                assert_eq!(count_op(&calls, Op::StartRotation), 0, "{label}");
                match reason {
                    Reason::Missing => assert!(unfinished(engine.state(), &a()), "{label}"),
                    Reason::Spotlight => assert_eq!(
                        last_of(engine.state(), &a()),
                        Some(AppliedBackground::Own),
                        "{label}"
                    ),
                }

                // B's setting becomes "Don't change": v1's restore of every display.
                let all_own = set_bg(engine.config().clone(), Theme::Light, own_bg());
                engine.handle(Message::Settings(all_own), &at("12:04"));
                assert!(engine.state().last_applied.unfinished.is_empty(), "{label}");
                assert_eq!(
                    last_of(engine.state(), &a()),
                    Some(AppliedBackground::Own),
                    "{label}"
                );
                assert_eq!(
                    last_of(engine.state(), &b()),
                    Some(AppliedBackground::Own),
                    "{label}"
                );
                assert_eq!(shows(&world, &a()), None, "{label}: the saved color");
                assert_eq!(shows(&world, &b()), None, "{label}");
                assert_eq!(world.desktop().color, ORIG_COLOR, "{label}");
            }
        }
    }
}

#[test]
fn failed_mixed_restore_keeps_unfinished_snapshot() {
    use yaw_core::engine::Message;

    let state = seeded_state(Some(two_displays()), Some(yaw_p()), Some(yaw_p()));
    let world = World::seeded(
        &a_own(picture_bg(P)),
        &state,
        screen(Some(&path(P)), Some(&path(P))),
    );
    world.fail_set_picture_on(&a(), Failure::lasting(FailureCause::Other));
    let mut engine = start!(world, at("12:00"));
    let failed = Problem::WallpaperNotApplied(own_a());
    assert!(shown!(engine).contains(&failed), "{:?}", shown!(engine));
    assert!(unfinished(engine.state(), &a()));
    assert_eq!(engine.state().own_background, Some(two_displays()));
    assert_eq!(shows(&world, &a()), Some(path(P)));
    world.take();

    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_eq!(set_pictures_of(&calls), vec![set_picture(&a(), &path(U))]);
    assert_eq!(last_of(engine.state(), &a()), Some(AppliedBackground::Own));
    assert!(!unfinished(engine.state(), &a()));
    assert_eq!(
        engine.state().own_background,
        Some(two_displays()),
        "the same snapshot"
    );
    assert!(!shown!(engine).contains(&failed));
}
