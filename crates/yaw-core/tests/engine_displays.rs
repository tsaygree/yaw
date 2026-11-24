#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Per-display settings in the engine (DESIGN.md §5.3, §6.7): each connected display uses its own
//! settings for the theme when it has them, otherwise the shared ones; the displays are read before
//! any setting is computed; Windows' shared fit and color come from the lead picture (a shared
//! display's first), colors are set natively only when every display shows a color, and a display
//! whose look differs is drawn (engine_drawn*.rs check the drawn files). The snapshot and the unfinished marks
//! are saved before the first change; v1 call sequences stay when all displays share one value.
//!
//! The engine is imported inside each test (its macros too). All data is synthetic.

#[macro_use]
mod engine_support;

use std::collections::BTreeSet;
use std::path::PathBuf;

use engine_support::*;
use yaw_core::appearance::{Color, Fit, Theme};
use yaw_core::config::{Background, Config};
use yaw_core::fakes::{Call, Op};
use yaw_core::interfaces::{Failure, FailureCause, StoreFile};
use yaw_core::problems::Problem;
use yaw_core::state::{AppliedBackground, DisplayKey, State};

const SAMPLE_V1: &[u8] = include_bytes!("samples/config-v1.json");

/// A display's own picture look, distinct from every shared look.
const A_FIT: Fit = Fit::Tile;
const A_FILL: Color = Color::rgb(0x50, 0x51, 0x52);
const C_FIT: Fit = Fit::Span;

/// A folder that doesn't exist.
const MISSING: &str = "C:/Users/you/Pictures/Missing";
/// C's own slideshow folder: one picture and one HDR picture.
const THIRD: &str = "C:/Users/you/Pictures/Third";

fn short() -> Failure {
    Failure::short_lived(FailureCause::Other)
}

fn day_str(name: &str) -> String {
    format!("{DAY}/{name}")
}

/// A single picture with A's own look.
fn own_picture(picture: &str) -> Background {
    let mut background = picture_bg(picture);
    background.picture.fit = A_FIT;
    background.picture.fill = A_FILL;
    background
}

fn last(engine_state: &State, display: &DisplayKey) -> Option<AppliedBackground> {
    last_of(engine_state, display)
}

fn third(name: &str) -> PathBuf {
    path(&format!("{THIRD}/{name}"))
}

#[test]
fn own_settings_resolve_per_theme_on_two_and_three_displays() {
    use yaw_core::engine::Message;

    for desktop in [two_displays(), three_displays()] {
        let keys: Vec<DisplayKey> = desktop.pictures.keys().cloned().collect();
        let with_c = keys.contains(&c());
        // Shared: Light the single picture Day/a.jpg, Dark a color. A: own Light picture P.
        // B: own Dark color. C follows the shared settings.
        let shared = set_bg(
            set_bg(config(), Theme::Light, picture_bg(&day_str("a.jpg"))),
            Theme::Dark,
            color_bg(C_DARK),
        );
        let cfg = set_own(
            set_own(shared, &a(), Theme::Light, Some(own_picture(P))),
            &b(),
            Theme::Dark,
            Some(color_bg(C_NEW)),
        );
        let world = World::new(Some(&cfg), Some(&State::default()), desktop);
        let mut engine = start!(world, at("12:00"));
        let state = engine.state().clone();
        assert_eq!(
            last(&state, &a()),
            Some(applied_picture(&path(P), A_FIT, A_FILL)),
            "A uses its own Light picture"
        );
        let shared_light = applied_picture(&day("a.jpg"), PIC_FIT, PIC_FILL);
        assert_eq!(last(&state, &b()), Some(shared_light.clone()));
        let a_shows = world.desktop().pictures.get(&a()).cloned().flatten();
        assert!(
            a_shows.is_some() && a_shows != Some(path(P)),
            "A's own look differs from Windows' look, so A shows its picture drawn: {a_shows:?}"
        );
        assert_eq!(world.desktop().pictures.get(&b()), Some(&Some(day("a.jpg"))));
        if with_c {
            assert_eq!(last(&state, &c()), Some(shared_light.clone()));
            assert_eq!(world.desktop().pictures.get(&c()), Some(&Some(day("a.jpg"))));
        }

        // Dark: A has no own Dark settings and follows the shared color; B uses its own color.
        engine.handle(Message::Tick, &at("17:00"));
        let state = engine.state().clone();
        assert_eq!(last(&state, &a()), Some(applied_color(C_DARK)));
        assert_eq!(last(&state, &b()), Some(applied_color(C_NEW)));
        if with_c {
            assert_eq!(last(&state, &c()), Some(applied_color(C_DARK)));
        }

        // A command gives A its own Dark color.
        let changed = set_own(
            engine.config().clone(),
            &a(),
            Theme::Dark,
            Some(color_bg(C_OTHER)),
        );
        engine.handle(Message::Settings(changed.clone()), &at("17:01"));
        let state = engine.state().clone();
        assert_eq!(last(&state, &a()), Some(applied_color(C_OTHER)));
        assert_eq!(last(&state, &b()), Some(applied_color(C_NEW)));
        if with_c {
            assert_eq!(last(&state, &c()), Some(applied_color(C_DARK)));
        }

        // A hand edit removes B's own Dark settings: B follows the shared color again.
        let edited = set_own(changed, &b(), Theme::Dark, None);
        world.put_config(&edited);
        engine.handle(Message::Tick, &at("17:02"));
        assert_eq!(engine.config(), &edited);
        let state = engine.state().clone();
        assert_eq!(last(&state, &a()), Some(applied_color(C_OTHER)));
        assert_eq!(last(&state, &b()), Some(applied_color(C_DARK)));
        if with_c {
            assert_eq!(last(&state, &c()), Some(applied_color(C_DARK)));
        }
        assert_eq!(&world.state_on_disk(), engine.state());
    }
}

#[test]
fn connect_disconnect_preserves_other_settings() {
    use yaw_core::engine::Message;

    // A's own picture has the shared slideshow's look: every picture is set natively, so this test
    // stays about connections (redraws: engine_drawn_redraw.rs).
    let mut own_p = picture_bg(P);
    own_p.picture.fit = SLIDE_FIT;
    own_p.picture.fill = SLIDE_FILL;
    let cfg = set_own(
        set_own(
            set_bg(config(), Theme::Light, slides_bg(DAY)),
            &a(),
            Theme::Light,
            Some(own_p),
        ),
        &c(),
        Theme::Light,
        Some(slides_bg(THIRD)),
    );
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    world
        .folder
        .put(&path(THIRD), vec![third("e.jpg"), third("f.jxr")]);
    let mut engine = start!(world, at("12:00"));
    assert_eq!(
        last(engine.state(), &a()),
        Some(applied_picture(&path(P), SLIDE_FIT, SLIDE_FILL)),
        "A uses its own picture"
    );
    assert_eq!(
        last(engine.state(), &b()),
        Some(applied_picture(&day("a.jpg"), SLIDE_FIT, SLIDE_FILL))
    );
    let shared = shared_slot(engine.state(), Theme::Light);
    assert_eq!(shared.picture, shown_since(day("a.jpg"), &at("12:00")));
    world.take();

    // C connects: only C changes, to its own slideshow.
    let mut desktop = world.desktop();
    desktop.pictures.insert(c(), Some(path(U3)));
    world.set_desktop(desktop.clone());
    engine.handle(Message::DisplaysChanged, &at("12:01"));
    let calls = world.take();
    assert_eq!(set_pictures_of(&calls), vec![set_picture(&c(), &third("e.jpg"))]);
    let c_slot = picture_slot(engine.state(), &c(), Theme::Light);
    assert_eq!(c_slot, Some(shown_since(third("e.jpg"), &at("12:01"))));
    let hdr = Problem::HdrNeedsNewerWindows(own_setting(&c(), Theme::Light), std::num::NonZeroU32::MIN);
    assert!(shown!(engine).contains(&hdr), "{:?}", shown!(engine));
    assert_eq!(shared_slot(engine.state(), Theme::Light), shared);
    assert_eq!(
        last(engine.state(), &a()),
        Some(applied_picture(&path(P), SLIDE_FIT, SLIDE_FILL))
    );

    // C disconnects: nothing changes; its position and problem stay.
    desktop.pictures.remove(&c());
    world.set_desktop(desktop);
    engine.handle(Message::DisplaysChanged, &at("12:02"));
    let calls = world.take();
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(picture_slot(engine.state(), &c(), Theme::Light), c_slot);
    assert!(shown!(engine).contains(&hdr));
    assert_eq!(shared_slot(engine.state(), Theme::Light), shared);
}

#[test]
fn all_own_displays_do_not_compute_shared() {
    let cfg = set_own(
        set_own(
            set_bg(config(), Theme::Light, slides_bg(MISSING)),
            &a(),
            Theme::Light,
            Some(picture_bg(P)),
        ),
        &b(),
        Theme::Light,
        Some(color_bg(C_NEW)),
    );
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    let engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(
        count(&calls, &scan(MISSING, false)),
        0,
        "the shared slideshow isn't computed"
    );
    assert_eq!(count_op(&calls, Op::Scan), 0);
    assert_eq!(
        last(engine.state(), &a()),
        Some(applied_picture(&path(P), PIC_FIT, PIC_FILL))
    );
    assert_eq!(last(engine.state(), &b()), Some(applied_color(C_NEW)));
    // A picture next to a color: the picture is set natively with Windows' look, the color is drawn.
    let changes = mutations(&calls);
    assert_eq!(changes.first(), Some(&Call::SetFit(PIC_FIT)), "{changes:?}");
    assert_eq!(changes.last(), Some(&set_picture(&a(), &path(P))), "{changes:?}");
    assert!(changes.contains(&Call::SetColor(PIC_FILL)), "{changes:?}");
    let on_b = calls_on(&calls, &b());
    assert!(
        matches!(on_b.as_slice(), [Call::SetPicture { picture, .. }] if *picture != path(U2)),
        "B's color is drawn: {on_b:?}"
    );
    assert_eq!(shared_slot(engine.state(), Theme::Light), Default::default());
    assert!(
        !shown!(engine).contains(&Problem::FolderMissing(light())),
        "{:?}",
        shown!(engine)
    );
}

#[test]
fn displays_failure_precedes_scan_and_step() {
    use yaw_core::engine::Message;

    let world = World::with(&set_bg(config(), Theme::Light, slides_bg(DAY)));
    world.fail(Op::Displays, short());
    let mut engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(
        count_op(&calls, Op::Scan),
        0,
        "no scan before the displays are known"
    );
    assert_eq!(count_op(&calls, Op::Check), 0);
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(shared_slot(engine.state(), Theme::Light), Default::default());

    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_eq!(count(&calls, &scan(DAY, false)), 1);
    assert_eq!(set_pictures_of(&calls), vec![set_picture(&a(), &day("a.jpg"))]);
    assert_eq!(
        shared_slot(engine.state(), Theme::Light).picture,
        shown_since(day("a.jpg"), &at("12:01")),
        "the first item, once"
    );
}

#[test]
fn native_lead_picture_uses_shared_follower() {
    // A has its own picture and look; B (and C) follow the shared picture.
    let shared = set_bg(config(), Theme::Light, picture_bg(&day_str("a.jpg")));
    let own_a = set_own(shared.clone(), &a(), Theme::Light, Some(own_picture(P)));
    let world = World::new(Some(&own_a), Some(&State::default()), two_displays());
    let engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(
        last(engine.state(), &a()),
        Some(applied_picture(&path(P), A_FIT, A_FILL)),
        "A records its requested picture and look"
    );
    let changes = mutations(&calls);
    assert_eq!(
        changes.get(..2),
        Some(&[Call::SetFit(PIC_FIT), Call::SetColor(PIC_FILL)][..]),
        "Windows' look comes from the shared picture: {changes:?}"
    );
    let pictures = set_pictures_of(&calls);
    assert_eq!(pictures.len(), 2, "{pictures:?}");
    assert!(
        pictures.contains(&set_picture(&b(), &day("a.jpg"))),
        "{pictures:?}"
    );
    assert!(
        !pictures.contains(&set_picture(&a(), &path(P))),
        "A's own look is drawn, not shown with Windows' look: {pictures:?}"
    );
    assert_eq!(
        last(engine.state(), &b()),
        Some(applied_picture(&day("a.jpg"), PIC_FIT, PIC_FILL))
    );
    assert_eq!((world.desktop().fit, world.desktop().color), (PIC_FIT, PIC_FILL));

    // Three displays: C has its own picture and look too.
    let mut c_own = picture_bg(&format!("{NIGHT}/c.jpg"));
    c_own.picture.fit = C_FIT;
    c_own.picture.fill = C_OTHER;
    let cfg = set_own(own_a, &c(), Theme::Light, Some(c_own));
    let world = World::new(Some(&cfg), Some(&State::default()), three_displays());
    let engine = start!(world, at("12:00"));
    let calls = world.take();
    let changes = mutations(&calls);
    assert_eq!(
        changes.get(..2),
        Some(&[Call::SetFit(PIC_FIT), Call::SetColor(PIC_FILL)][..]),
        "{changes:?}"
    );
    assert!(changes.contains(&set_picture(&b(), &day("a.jpg"))), "{changes:?}");
    let state = engine.state();
    assert_eq!(last(state, &a()), Some(applied_picture(&path(P), A_FIT, A_FILL)));
    assert_eq!(
        last(state, &b()),
        Some(applied_picture(&day("a.jpg"), PIC_FIT, PIC_FILL))
    );
    assert_eq!(
        last(state, &c()),
        Some(applied_picture(&night("c.jpg"), Fit::Fill, C_OTHER)),
        "an own Span shows as Fill beside own settings"
    );

    // No shared display: the first target's picture leads.
    let mut b_own = picture_bg(&format!("{NIGHT}/c.jpg"));
    b_own.picture.fit = C_FIT;
    b_own.picture.fill = C_OTHER;
    let cfg = set_own(
        set_own(shared, &a(), Theme::Light, Some(own_picture(P))),
        &b(),
        Theme::Light,
        Some(b_own),
    );
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    let engine = start!(world, at("12:00"));
    let calls = world.take();
    let changes = mutations(&calls);
    assert_eq!(
        changes.get(..3),
        Some(
            &[
                Call::SetFit(A_FIT),
                Call::SetColor(A_FILL),
                set_picture(&a(), &path(P))
            ][..]
        ),
        "{changes:?}"
    );
    assert_eq!(changes.len(), 4, "{changes:?}");
    assert!(
        !changes.contains(&set_picture(&b(), &night("c.jpg"))),
        "{changes:?}"
    );
    assert_eq!(
        last(engine.state(), &b()),
        Some(applied_picture(&night("c.jpg"), Fit::Fill, C_OTHER))
    );
}

#[test]
fn colors_beside_other_values_are_drawn() {
    // One color on every display: clear each changed display, then set Windows' color.
    let cfg = set_own(
        set_bg(config(), Theme::Light, color_bg(C_LIGHT)),
        &a(),
        Theme::Light,
        Some(color_bg(C_LIGHT)),
    );
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    let _engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(
        mutations(&calls),
        vec![clear_picture(&a()), clear_picture(&b()), Call::SetColor(C_LIGHT),]
    );

    // Different colors: each display's color is drawn.
    let cfg = set_own(
        set_bg(config(), Theme::Light, color_bg(C_LIGHT)),
        &a(),
        Theme::Light,
        Some(color_bg(C_NEW)),
    );
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    let engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(
        last(engine.state(), &a()),
        Some(applied_color(C_NEW)),
        "A's own color"
    );
    assert_eq!(last(engine.state(), &b()), Some(applied_color(C_LIGHT)));
    assert!(
        global_calls(&calls).is_empty(),
        "different colors are drawn, never Windows' one color: {:?}",
        global_calls(&calls)
    );
    assert_eq!(set_pictures_of(&calls).len(), 2, "{calls:?}");

    // A color next to a picture: the color is drawn.
    let cfg = set_own(
        set_bg(config(), Theme::Light, picture_bg(&day_str("a.jpg"))),
        &a(),
        Theme::Light,
        Some(color_bg(C_NEW)),
    );
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    let engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(
        last(engine.state(), &a()),
        Some(applied_color(C_NEW)),
        "A's own color"
    );
    assert!(
        mutations(&calls).contains(&set_picture(&b(), &day("a.jpg"))),
        "{calls:?}"
    );
    let on_a = calls_on(&calls, &a());
    assert!(
        matches!(on_a.as_slice(), [Call::SetPicture { picture, .. }] if *picture != path(U)),
        "A's color is drawn: {on_a:?}"
    );
    assert!(engine.state().last_applied.unfinished.is_empty());
    assert_ne!(world.desktop().pictures.get(&a()), Some(&Some(path(U))));

    // A color next to "Don't change": A's color is drawn; B keeps the user's picture.
    let cfg = set_own(config(), &a(), Theme::Light, Some(color_bg(C_NEW)));
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    let engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(
        last(engine.state(), &a()),
        Some(applied_color(C_NEW)),
        "A's own color"
    );
    assert_eq!(last(engine.state(), &b()), Some(AppliedBackground::Own));
    let on_a = calls_on(&calls, &a());
    assert!(
        matches!(on_a.as_slice(), [Call::SetPicture { picture, .. }] if *picture != path(U)),
        "A's color is drawn beside the user's picture: {on_a:?}"
    );
    assert_eq!(calls_on(&calls, &b()), Vec::<Call>::new());
    assert_eq!(engine.state().own_background, Some(two_displays()));
    assert!(engine.state().last_applied.unfinished.is_empty());
}

#[test]
fn snapshot_and_unfinished_marks_precede_partial_apply() {
    use yaw_core::engine::Message;

    let cfg = set_own(
        set_bg(config(), Theme::Light, picture_bg(&day_str("a.jpg"))),
        &a(),
        Theme::Light,
        Some(picture_bg(P)),
    );
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    world.fail_set_picture_on(&b(), short());
    let engine_start = start!(world, at("12:00"));
    let mut engine = engine_start;
    assert_eq!(
        last(engine.state(), &a()),
        Some(applied_picture(&path(P), PIC_FIT, PIC_FILL)),
        "A completed with its own picture"
    );
    let calls = world.calls();
    let first = first_mutation(&calls).unwrap();
    let writes = world.state_writes();
    let (_, before) = writes
        .iter()
        .rfind(|(index, _)| *index < first)
        .cloned()
        .expect("a state write before the first change");
    assert_eq!(before.own_background, Some(two_displays()));
    assert_eq!(before.last_applied.unfinished, BTreeSet::from([a(), b()]));
    let state = engine.state();
    assert!(!state.last_applied.unfinished.contains(&a()));
    assert!(state.last_applied.unfinished.contains(&b()));
    assert_eq!(last(state, &b()), None);
    assert_eq!(world.desktop().pictures.get(&a()), Some(&Some(path(P))));
    world.take();

    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_eq!(set_pictures_of(&calls), vec![set_picture(&b(), &day("a.jpg"))]);
    assert_eq!(
        last(engine.state(), &b()),
        Some(applied_picture(&day("a.jpg"), PIC_FIT, PIC_FILL))
    );
    assert!(engine.state().last_applied.unfinished.is_empty());
    assert_eq!(
        engine.state().own_background,
        Some(two_displays()),
        "the user's pictures stay saved"
    );
    assert_eq!(&world.state_on_disk(), engine.state());
}

#[test]
fn raw_look_is_not_the_snapshot_look() {
    // A ("Don't change") restores U; B follows the shared slideshow, which is due; C's own folder is
    // missing, so C is held. The saved look is Center/ORIG_COLOR; Windows shows Fill/white. B's look
    // differs from Windows' look, so B is drawn: the held path rule now applies only under the Span
    // barrier (engine_span.rs).
    let cfg = set_own(
        set_own(
            set_bg(config(), Theme::Light, slides_bg(DAY)),
            &a(),
            Theme::Light,
            Some(own_bg()),
        ),
        &c(),
        Theme::Light,
        Some(slides_bg(MISSING)),
    );
    let mut state = State {
        own_background: Some(three_displays()),
        ..State::default()
    };
    state.last_applied.theme = Some(Theme::Light);
    state
        .last_applied
        .backgrounds
        .insert(a(), applied_picture(&path(P), PIC_FIT, PIC_FILL));
    state
        .last_applied
        .backgrounds
        .insert(b(), applied_picture(&day("a.jpg"), SLIDE_FIT, SLIDE_FILL));
    state
        .last_applied
        .backgrounds
        .insert(c(), applied_picture(&night("c.jpg"), SLIDE_FIT, SLIDE_FILL));
    state.slideshows.shared.light.picture = shown_since(day("a.jpg"), &at("11:50"));
    let screen = desktop_of(
        &[
            (a(), Some(P)),
            (b(), Some(&day_str("a.jpg"))),
            (c(), Some(&format!("{NIGHT}/c.jpg"))),
        ],
        Fit::Fill,
        Color::WHITE,
    );
    let world = World::seeded(&cfg, &state, screen);
    let engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(
        world.desktop().pictures.get(&a()),
        Some(&Some(path(U))),
        "A shows U again"
    );
    assert_eq!(last(engine.state(), &a()), Some(AppliedBackground::Own));
    assert_eq!(
        global_calls(&calls),
        Vec::<Call>::new(),
        "no fit, color, clear or rotation"
    );
    let pictures = set_pictures_of(&calls);
    assert_eq!(pictures.len(), 2, "{pictures:?}");
    assert_eq!(count(&pictures, &set_picture(&a(), &path(U))), 1);
    assert_eq!(
        count(&pictures, &set_picture(&b(), &day("b.jpg"))),
        0,
        "B's look differs from Windows' look: B is drawn"
    );
    assert_eq!(
        last(engine.state(), &b()),
        Some(applied_picture(&day("b.jpg"), SLIDE_FIT, SLIDE_FILL)),
        "B records its own look"
    );
    assert_eq!(
        last(engine.state(), &c()),
        Some(applied_picture(&night("c.jpg"), SLIDE_FIT, SLIDE_FILL))
    );
    let saved = engine.state().own_background.clone().unwrap();
    assert_eq!(
        (saved.fit, saved.color),
        (ORIG_FIT, ORIG_COLOR),
        "the user's look stays saved"
    );
    assert_eq!(saved, three_displays());
    assert_eq!(
        (world.desktop().fit, world.desktop().color),
        (Fit::Fill, Color::WHITE)
    );
    assert!(shown!(engine).contains(&Problem::FolderMissing(own_setting(&c(), Theme::Light))));
}

#[test]
fn guards_v1_same_value_sequences() {
    // GUARD: without display settings, one value on two displays keeps v1's calls.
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
    let first = first_mutation(&calls).unwrap();
    let writes = world.state_writes();
    assert!(
        writes
            .iter()
            .any(|(index, state)| *index < first && state.own_background == Some(two_displays())),
        "the snapshot is saved before the first change"
    );

    let world = World::new(
        Some(&set_bg(config(), Theme::Light, color_bg(C_LIGHT))),
        Some(&State::default()),
        two_displays(),
    );
    let _engine = start!(world, at("12:00"));
    let calls = world.calls();
    assert_eq!(
        mutations(&calls),
        vec![clear_picture(&a()), clear_picture(&b()), Call::SetColor(C_LIGHT),]
    );
    let first = first_mutation(&calls).unwrap();
    assert!(
        world
            .state_writes()
            .iter()
            .any(|(index, state)| *index < first && state.own_background == Some(two_displays()))
    );
}

#[test]
fn guards_no_names_without_entries_or_v1_rewrite() {
    use yaw_core::engine::Message;

    // GUARD: a version 2 file without display entries.
    let cfg: Config = set_bg(config(), Theme::Light, picture_bg(P));
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    let mut engine = start!(world, at("12:00"));
    engine.handle(Message::Tick, &at("12:01"));
    engine.handle(Message::DisplaysChanged, &at("12:02"));
    let calls = world.take();
    assert_eq!(count(&calls, &Call::DisplayNames), 0);
    assert_eq!(count(&calls, &Call::Write(StoreFile::Config)), 0);
    assert_eq!(world.config_content(), Some(config_bytes(&cfg)));

    // GUARD: the historical version 1 sample stays byte for byte.
    let world = World::new(None, Some(&State::default()), two_displays());
    world.put_config_bytes(SAMPLE_V1);
    let mut engine = start!(world, at("12:00"));
    engine.handle(Message::Tick, &at("12:01"));
    engine.handle(Message::DisplaysChanged, &at("12:02"));
    let calls = world.take();
    assert_eq!(count(&calls, &Call::DisplayNames), 0);
    assert_eq!(count(&calls, &Call::Write(StoreFile::Config)), 0);
    assert_eq!(world.config_content(), Some(SAMPLE_V1.to_vec()));
}
