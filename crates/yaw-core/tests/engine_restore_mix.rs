#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! The engine restores the "Don't change" group as a whole (DESIGN.md §5.2, §5.4): Windows clears
//! every display's picture to show a color (the fake does the same), so a missing saved picture
//! makes every display show the saved color, and the pictures come back together. A display
//! connected later follows the group; a user's change is never overwritten; every display a group
//! step can change is marked unfinished before the first call and finished only after the last, so
//! failures and restarts repeat the whole step.
//!
//! The engine is imported inside each test (its macros too). All data is synthetic.

#[macro_use]
mod engine_support;

use std::collections::{BTreeMap, BTreeSet};

use engine_support::*;
use yaw_core::appearance::Theme;
use yaw_core::fakes::{Call, Op};
use yaw_core::interfaces::{Failure, FailureCause};
use yaw_core::problems::Problem;
use yaw_core::state::{AppliedBackground, DisplayKey, OwnBackground, OwnFallback, State, WindowsRotation};

fn c() -> DisplayKey {
    key("C")
}

fn short() -> Failure {
    Failure::short_lived(FailureCause::Other)
}

/// A picture Windows remembers and may bring back on a display by itself.
const REMEMBERED: &str = "C:/Users/you/Old/remembered.jpg";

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

/// YAW showed the solid color C_OTHER on `displays` over the saved `snapshot`; Light is "Don't
/// change", Dark a solid color.
fn seeded(snapshot: OwnBackground, displays: &[DisplayKey]) -> World {
    let mut state = State {
        own_background: Some(snapshot),
        ..State::default()
    };
    state.last_applied.theme = Some(Theme::Light);
    for display in displays {
        state
            .last_applied
            .backgrounds
            .insert(display.clone(), AppliedBackground::Color { value: C_OTHER });
    }
    let screen = OwnBackground {
        pictures: displays.iter().map(|display| (display.clone(), None)).collect(),
        fit: PIC_FIT,
        color: C_OTHER,
        rotation: None,
    };
    let cfg = set_bg(config(), Theme::Dark, color_bg(C_DARK));
    World::seeded(&cfg, &state, screen)
}

/// The saved color shown in place of each listed saved picture.
fn fallbacks(entries: &[(DisplayKey, &str)]) -> BTreeMap<DisplayKey, OwnFallback> {
    entries
        .iter()
        .map(|(display, picture)| {
            (
                display.clone(),
                OwnFallback {
                    picture: path(picture),
                    color: ORIG_COLOR,
                },
            )
        })
        .collect()
}

fn own_on(displays: &[DisplayKey]) -> BTreeMap<DisplayKey, AppliedBackground> {
    displays
        .iter()
        .map(|display| (display.clone(), AppliedBackground::Own))
        .collect()
}

/// The user's original fit and color with the given pictures.
fn desktop_with(pictures: &[(DisplayKey, Option<&str>)]) -> OwnBackground {
    OwnBackground {
        pictures: pictures
            .iter()
            .map(|(display, picture)| (display.clone(), picture.map(path)))
            .collect(),
        ..two_displays()
    }
}

/// E1's start: U and U2 saved, U2 missing, "Don't change" begins on A and B. The color shows on
/// both, and both wait for their saved picture.
macro_rules! group_fallback {
    ($world:ident, $engine:ident) => {
        let $world = seeded(two_displays(), &[a(), b()]);
        $world.folder.set_exists(&path(U2), Some(false));
        let mut $engine = start!($world, at("12:00"));
        assert_eq!(
            $world.state_on_disk().last_applied.own_missing,
            fallbacks(&[(a(), U), (b(), U2)]),
            "every display waits for its saved picture"
        );
    };
}

// ---------------------------------------------------------------------------------------------
// A missing saved picture: the color everywhere, the pictures back together
// ---------------------------------------------------------------------------------------------

#[test]
fn missing_picture_shows_the_color_on_every_display() {
    let world = seeded(two_displays(), &[a(), b()]);
    world.folder.set_exists(&path(U2), Some(false));
    let mut engine = start!(world, at("12:00"));

    let calls = world.take();
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(ORIG_FIT),
            Call::SetColor(ORIG_COLOR),
            clear_picture(&a()),
            clear_picture(&b()),
        ]
    );
    assert_eq!(world.desktop(), desktop_with(&[(a(), None), (b(), None)]));
    let state = world.state_on_disk();
    assert_eq!(state.own_background, Some(two_displays()));
    assert_eq!(state.last_applied.backgrounds, own_on(&[a(), b()]));
    assert_eq!(state.last_applied.unfinished, BTreeSet::new());
    assert_eq!(state.last_applied.own_missing, fallbacks(&[(a(), U), (b(), U2)]));
    assert_eq!(notified!(engine), vec![Problem::OwnPictureMissing(light())]);
}

#[test]
fn pictures_come_back_together() {
    use yaw_core::engine::Message;

    group_fallback!(world, engine);
    notified!(engine);
    world.take();

    // U2 still missing: nothing is read or changed, the problem stays.
    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_eq!(count_op(&calls, Op::Current), 0);
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(shown!(engine), vec![Problem::OwnPictureMissing(light())]);

    // U2 is back: one reading, then both pictures together; no shared call.
    world.folder.set_exists(&path(U2), None);
    engine.handle(Message::Tick, &at("12:02"));
    let calls = world.take();
    assert_eq!(count_op(&calls, Op::Current), 1);
    assert_eq!(
        mutations(&calls),
        vec![set_picture(&a(), &path(U)), set_picture(&b(), &path(U2))]
    );
    let state = world.state_on_disk();
    assert!(state.last_applied.own_missing.is_empty());
    assert_eq!(state.last_applied.unfinished, BTreeSet::new());
    assert_eq!(state.last_applied.backgrounds, own_on(&[a(), b()]));
    assert_eq!(shown!(engine), Vec::<Problem>::new());
    assert_eq!(world.desktop(), two_displays());
}

#[test]
fn display_connected_later_follows_the_group() {
    use yaw_core::engine::Message;

    group_fallback!(world, engine);
    notified!(engine);
    world.take();

    // C, unknown to the snapshot, connects showing no picture: the whole group shows the color,
    // and C waits for the first saved picture, U.
    let mut desktop = world.desktop();
    desktop.pictures.insert(c(), None);
    world.set_desktop(desktop);
    engine.handle(Message::DisplaysChanged, &at("12:01"));
    let calls = world.take();
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(ORIG_FIT),
            Call::SetColor(ORIG_COLOR),
            clear_picture(&a()),
            clear_picture(&b()),
            clear_picture(&c()),
        ]
    );
    let with_c = desktop_with(&[(a(), Some(U)), (b(), Some(U2)), (c(), None)]);
    let state = world.state_on_disk();
    assert_eq!(state.own_background, Some(with_c.clone()));
    assert_eq!(state.last_applied.backgrounds, own_on(&[a(), b(), c()]));
    assert_eq!(state.last_applied.unfinished, BTreeSet::new());
    assert_eq!(
        state.last_applied.own_missing,
        fallbacks(&[(a(), U), (b(), U2), (c(), U)])
    );
    assert_eq!(
        world.desktop(),
        desktop_with(&[(a(), None), (b(), None), (c(), None)])
    );
    assert_eq!(shown!(engine), vec![Problem::OwnPictureMissing(light())]);

    // U2 is back: all three pictures come back together, and the snapshot keeps the originals.
    world.folder.set_exists(&path(U2), None);
    engine.handle(Message::Tick, &at("12:02"));
    let calls = world.take();
    assert_eq!(
        mutations(&calls),
        vec![
            set_picture(&a(), &path(U)),
            set_picture(&b(), &path(U2)),
            set_picture(&c(), &path(U)),
        ]
    );
    let state = world.state_on_disk();
    assert_eq!(state.own_background, Some(with_c));
    assert!(state.last_applied.own_missing.is_empty());
    assert_eq!(state.last_applied.backgrounds, own_on(&[a(), b(), c()]));
    assert_eq!(
        world.desktop(),
        desktop_with(&[(a(), Some(U)), (b(), Some(U2)), (c(), Some(U))])
    );
    assert_eq!(shown!(engine), Vec::<Problem>::new());
}

#[test]
fn user_change_in_the_group_is_kept() {
    use yaw_core::engine::Message;

    group_fallback!(world, engine);
    notified!(engine);
    world.take();

    // The user puts U3 on A; then U2 comes back. Only B gets its picture back.
    world.set_desktop(desktop_with(&[(a(), Some(U3)), (b(), None)]));
    world.folder.set_exists(&path(U2), None);
    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_eq!(mutations(&calls), vec![set_picture(&b(), &path(U2))]);
    assert_eq!(world.desktop(), desktop_with(&[(a(), Some(U3)), (b(), Some(U2))]));
    let state = world.state_on_disk();
    assert!(state.last_applied.own_missing.is_empty());
    assert_eq!(state.last_applied.unfinished, BTreeSet::new());
    assert_eq!(state.last_applied.backgrounds, own_on(&[a(), b()]));
    assert_eq!(shown!(engine), Vec::<Problem>::new());
}

#[test]
fn fallback_displays_keep_their_saved_pictures_at_the_next_takeover() {
    use yaw_core::engine::Message;

    let world = seeded(two_displays(), &[a(), b()]);
    world.folder.set_exists(&path(U2), Some(false));
    let mut engine = start!(world, at("12:00"));
    world.take();

    // Dark shows a color: the snapshot written before its first change still has U and U2.
    engine.handle(Message::Tick, &at("17:00"));
    let calls = world.calls();
    let first = first_mutation(&calls).expect("Dark changes the desktop");
    let before = state_before(&world, first);
    assert_eq!(before.own_background, Some(two_displays()));
}

#[test]
fn color_plan_clears_a_display_restored_earlier() {
    use yaw_core::engine::Message;

    // Only A is connected when the period starts: it gets U.
    let world = seeded(two_displays(), &[a()]);
    world.folder.set_exists(&path(U2), Some(false));
    let mut engine = start!(world, at("12:00"));
    assert_eq!(world.desktop().pictures, BTreeMap::from([(a(), Some(path(U)))]));
    world.take();

    // B, whose saved U2 is missing, connects again showing U2: the color on both.
    let mut desktop = world.desktop();
    desktop.pictures.insert(b(), Some(path(U2)));
    world.set_desktop(desktop);
    engine.handle(Message::DisplaysChanged, &at("12:01"));
    let calls = world.take();
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(ORIG_FIT),
            Call::SetColor(ORIG_COLOR),
            clear_picture(&a()),
            clear_picture(&b()),
        ]
    );
    let state = world.state_on_disk();
    assert_eq!(state.last_applied.own_missing, fallbacks(&[(a(), U), (b(), U2)]));
    assert_eq!(state.last_applied.backgrounds, own_on(&[a(), b()]));
    assert_eq!(state.own_background, Some(two_displays()));
    assert_eq!(world.desktop(), desktop_with(&[(a(), None), (b(), None)]));
    assert!(shown!(engine).contains(&Problem::OwnPictureMissing(light())));
}

#[test]
fn user_change_defers_the_group() {
    use yaw_core::engine::Message;

    // What the user changes on A's restored desktop, and what the next snapshot then saves.
    type Change = fn(&mut OwnBackground);
    type Saved = fn(&OwnBackground) -> bool;
    let cases: [(&str, Change, Saved); 4] = [
        (
            "picture",
            |desktop| {
                desktop.pictures.insert(a(), Some(path(U3)));
            },
            |snapshot| snapshot.pictures.get(&a()) == Some(&Some(path(U3))),
        ),
        (
            "color",
            |desktop| desktop.color = C_NEW,
            |snapshot| snapshot.color == C_NEW,
        ),
        (
            "Windows' slideshow",
            |desktop| desktop.rotation = Some(windows_slideshow()),
            |snapshot| snapshot.rotation == Some(windows_slideshow()),
        ),
        (
            "Spotlight",
            |desktop| desktop.rotation = Some(WindowsRotation::Spotlight),
            |snapshot| snapshot.rotation == Some(WindowsRotation::Spotlight),
        ),
    ];
    for (label, change, saved) in cases {
        let world = seeded(two_displays(), &[a()]);
        world.folder.set_exists(&path(U2), Some(false));
        let mut engine = start!(world, at("12:00"));
        world.take();

        // The user changes A's background; B, whose U2 is missing, connects showing U2.
        let mut user = world.desktop();
        change(&mut user);
        user.pictures.insert(b(), Some(path(U2)));
        world.set_desktop(user.clone());

        // Clearing B would wipe the user's change: YAW waits, quietly, at this check and the next.
        engine.handle(Message::DisplaysChanged, &at("12:01"));
        assert_eq!(mutations(&world.take()), Vec::<Call>::new(), "{label}");
        engine.handle(Message::Tick, &at("12:02"));
        assert_eq!(mutations(&world.take()), Vec::<Call>::new(), "{label}");
        assert_eq!(world.desktop(), user, "{label}");
        let state = world.state_on_disk();
        assert_eq!(state.own_background, Some(two_displays()), "{label}");
        assert!(!state.last_applied.backgrounds.contains_key(&b()), "{label}");
        assert!(!state.last_applied.unfinished.contains(&b()), "{label}");
        assert!(state.last_applied.own_missing.is_empty(), "{label}");
        assert_eq!(shown!(engine), Vec::<Problem>::new(), "{label}");

        // When the period ends, the user's change becomes the snapshot.
        engine.handle(Message::Tick, &at("17:00"));
        let calls = world.calls();
        let first = first_mutation(&calls).expect("Dark changes the desktop");
        let before = state_before(&world, first);
        let snapshot = before.own_background.expect("a snapshot");
        assert!(saved(&snapshot), "{label}: {snapshot:?}");
    }
}

// ---------------------------------------------------------------------------------------------
// Failures and restarts repeat the whole step
// ---------------------------------------------------------------------------------------------

/// U and U2 with Windows' slideshow saved.
fn rotating_two() -> OwnBackground {
    OwnBackground {
        rotation: Some(windows_slideshow()),
        ..two_displays()
    }
}

/// The color step for A and B under the saved slideshow.
fn rotating_color_step() -> Vec<Call> {
    vec![
        Call::SetFit(ORIG_FIT),
        Call::SetColor(ORIG_COLOR),
        clear_picture(&a()),
        clear_picture(&b()),
        Call::StartRotation(windows_slideshow()),
    ]
}

/// E8's start: A restored under the saved slideshow; then B connects with its U2 missing, and the
/// slideshow fails to start after both clears. Before the first change both A and B are marked.
macro_rules! marked_failure {
    ($world:ident, $engine:ident) => {
        let $world = seeded(rotating_two(), &[a()]);
        let mut $engine = start!($world, at("12:00"));
        $world.take();

        $world.folder.set_exists(&path(U2), Some(false));
        let mut desktop = $world.desktop();
        desktop.pictures.insert(b(), Some(path(U2)));
        $world.set_desktop(desktop);
        $world.fail(Op::StartRotation, short());
        $engine.handle(yaw_core::engine::Message::DisplaysChanged, &at("12:01"));

        let calls = $world.calls();
        let first = first_mutation(&calls).expect("the group step changes the desktop");
        let before = state_before(&$world, first);
        assert_eq!(
            before.last_applied.unfinished,
            BTreeSet::from([a(), b()]),
            "every display the step can change is marked before the first call"
        );
        assert!(!before.last_applied.backgrounds.contains_key(&a()));
        assert!(!before.last_applied.backgrounds.contains_key(&b()));
        assert_eq!(before.own_background, Some(rotating_two()));
    };
}

#[test]
fn failure_after_the_clears_marks_every_affected_display() {
    use yaw_core::engine::Message;

    marked_failure!(world, engine);
    let calls = world.take();
    assert_eq!(mutations(&calls), rotating_color_step());
    let state = world.state_on_disk();
    assert_eq!(state.last_applied.unfinished, BTreeSet::from([a(), b()]));
    assert!(!state.last_applied.backgrounds.contains_key(&a()));
    assert!(!state.last_applied.backgrounds.contains_key(&b()));
    assert_eq!(state.own_background, Some(rotating_two()));
    let shown = shown!(engine);
    assert!(
        !shown.contains(&Problem::WallpaperNotApplied(light())),
        "one short-lived failure shows nothing yet: {shown:?}"
    );

    // The next check repeats the whole step and finishes both.
    engine.handle(Message::Tick, &at("12:02"));
    let calls = world.take();
    assert_eq!(mutations(&calls), rotating_color_step());
    let state = world.state_on_disk();
    assert_eq!(state.last_applied.unfinished, BTreeSet::new());
    assert_eq!(state.last_applied.backgrounds, own_on(&[a(), b()]));
    assert!(state.last_applied.own_missing.is_empty());
    assert_eq!(state.own_background, Some(rotating_two()));
    assert_eq!(
        world.desktop(),
        OwnBackground {
            rotation: Some(windows_slideshow()),
            ..desktop_with(&[(a(), None), (b(), None)])
        }
    );
}

#[test]
fn restart_resumes_the_marked_step() {
    marked_failure!(world, engine);
    world.take();
    drop(engine);

    // A new engine on the same files repeats the step from the marks and the intact snapshot.
    let _engine = start!(world, at("12:02"));
    let calls = world.take();
    assert_eq!(mutations(&calls), rotating_color_step());
    let state = world.state_on_disk();
    assert_eq!(state.last_applied.unfinished, BTreeSet::new());
    assert_eq!(state.last_applied.backgrounds, own_on(&[a(), b()]));
    assert_eq!(state.own_background, Some(rotating_two()));
}

#[test]
fn partial_recovery_with_a_remembered_picture_is_retried() {
    use yaw_core::engine::Message;

    group_fallback!(world, engine);
    notified!(engine);
    world.take();

    // U2 is back; A gets U, B's call fails. Both stay unfinished; the problem stays.
    world.folder.set_exists(&path(U2), None);
    world.fail_set_picture_on(&b(), short());
    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_eq!(
        mutations(&calls),
        vec![set_picture(&a(), &path(U)), set_picture(&b(), &path(U2))]
    );
    let state = world.state_on_disk();
    assert_eq!(state.last_applied.unfinished, BTreeSet::from([a(), b()]));
    assert!(!state.last_applied.backgrounds.contains_key(&a()));
    assert!(!state.last_applied.backgrounds.contains_key(&b()));
    assert!(state.last_applied.own_missing.is_empty());
    assert!(shown!(engine).contains(&Problem::OwnPictureMissing(light())));

    // Windows brings a remembered picture back on B. It is not the user's: the whole step is
    // repeated as a restore, and the remembered picture never enters the snapshot.
    let mut desktop = world.desktop();
    desktop.pictures.insert(b(), Some(path(REMEMBERED)));
    world.set_desktop(desktop);
    engine.handle(Message::Tick, &at("12:02"));
    let calls = world.take();
    assert_eq!(
        mutations(&calls),
        vec![
            Call::SetFit(ORIG_FIT),
            Call::SetColor(ORIG_COLOR),
            set_picture(&a(), &path(U)),
            set_picture(&b(), &path(U2)),
        ]
    );
    let state = world.state_on_disk();
    assert_eq!(state.last_applied.unfinished, BTreeSet::new());
    assert_eq!(state.last_applied.backgrounds, own_on(&[a(), b()]));
    assert!(state.last_applied.own_missing.is_empty());
    assert_eq!(state.own_background, Some(two_displays()));
    assert_eq!(world.desktop(), two_displays());
    assert_eq!(shown!(engine), Vec::<Problem>::new());
}

// ---------------------------------------------------------------------------------------------
// A failed recovery with own "Don't change" settings
// ---------------------------------------------------------------------------------------------

fn lasting() -> Failure {
    Failure::lasting(FailureCause::Other)
}

/// `seeded(two_displays(), &[a(), b()])` with A's own Light "Don't change" (B's too with
/// `own_b`); U2 missing.
fn own_group(own_b: bool) -> World {
    let mut state = State {
        own_background: Some(two_displays()),
        ..State::default()
    };
    state.last_applied.theme = Some(Theme::Light);
    for display in [a(), b()] {
        state
            .last_applied
            .backgrounds
            .insert(display, AppliedBackground::Color { value: C_OTHER });
    }
    let screen = OwnBackground {
        pictures: BTreeMap::from([(a(), None), (b(), None)]),
        fit: PIC_FIT,
        color: C_OTHER,
        rotation: None,
    };
    let mut cfg = set_own(
        set_bg(config(), Theme::Dark, color_bg(C_DARK)),
        &a(),
        Theme::Light,
        Some(own_bg()),
    );
    if own_b {
        cfg = set_own(cfg, &b(), Theme::Light, Some(own_bg()));
    }
    let world = World::seeded(&cfg, &state, screen);
    world.folder.set_exists(&path(U2), Some(false));
    world
}

#[test]
fn a_failed_mixed_recovery_shows_on_the_own_and_the_shared_setting() {
    use yaw_core::engine::Message;

    let world = own_group(false);
    let mut engine = start!(world, at("12:00"));
    world.take();

    // U2 is back, but reading the desktop fails lastingly.
    world.folder.set_exists(&path(U2), None);
    world.fail(Op::Current, lasting());
    engine.handle(Message::Tick, &at("12:02"));
    let shown = shown!(engine);
    assert!(
        shown.contains(&Problem::WallpaperNotApplied(own_setting(&a(), Theme::Light))),
        "contains own A: {shown:?}"
    );
    assert!(
        shown.contains(&Problem::WallpaperNotApplied(light())),
        "contains shared: {shown:?}"
    );
}

#[test]
fn a_failed_recovery_with_every_display_customized_shows_only_own_settings() {
    use yaw_core::engine::Message;

    let world = own_group(true);
    let mut engine = start!(world, at("12:00"));
    world.take();

    // U2 is back, but reading the desktop fails lastingly.
    world.folder.set_exists(&path(U2), None);
    world.fail(Op::Current, lasting());
    engine.handle(Message::Tick, &at("12:02"));
    let shown = shown!(engine);
    assert!(
        shown.contains(&Problem::WallpaperNotApplied(own_setting(&a(), Theme::Light))),
        "contains own A: {shown:?}"
    );
    assert!(
        shown.contains(&Problem::WallpaperNotApplied(own_setting(&b(), Theme::Light))),
        "contains own B: {shown:?}"
    );
    assert!(
        !shown.contains(&Problem::WallpaperNotApplied(light())),
        "no shared setting: {shown:?}"
    );
}
