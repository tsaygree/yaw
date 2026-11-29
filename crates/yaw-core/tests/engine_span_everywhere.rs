#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! The one Span call (DESIGN.md §5.3): while Span works, the engine sets the one picture on every
//! display with one `set_picture_everywhere` call, after the fit and the color, and then sets Span
//! again: at a start, a step, Next, the Fit change to Span and a display joining. A lasting failure of
//! that call skips the picture like a failed per-display call, a short-lived one leaves the displays
//! unfinished and is retried. A failure of that second fit call leaves the displays unfinished, and the
//! next message applies them again. The Span barrier, Span shown as Fill beside own settings and every
//! other fit keep per-display calls.
//!
//! The engine runs on the world's FakeWallpaper itself, so the fake's own one-call picture is used.
//! The engine is imported inside each test (its macros too). All data is synthetic; the fake drawing
//! writes nothing.

#[macro_use]
mod engine_support;
mod drawn_support;

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::num::NonZeroU32;
use std::path::Path;
use std::rc::Rc;

use drawn_support::*;
use engine_support::*;
use yaw_core::appearance::{Color, Fit, Theme};
use yaw_core::config::{Background, Config, Spread};
use yaw_core::fakes::{Call, CallLog, FakeWallpaper, Op};
use yaw_core::interfaces::{DisplayNames, DisplayPlace, Failure, FailureCause, Wallpaper};
use yaw_core::problems::Problem;
use yaw_core::state::{DisplayKey, OwnBackground, State, WindowsRotation};

/// `start!` on the world's FakeWallpaper itself, so the fake's own `set_picture_everywhere` is used.
macro_rules! start_on_fake {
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

/// `start_on_fake!` on another wallpaper that shares the world's log.
macro_rules! start_on {
    ($world:expr, $wallpaper:expr, $now:expr) => {{
        use yaw_core::engine::{Capabilities, Engine, Platform};
        Engine::start(
            Platform {
                theme: $world.theme.clone(),
                wallpaper: $wallpaper,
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

/// The world's FakeWallpaper, whose first `set_fit` after a successful `set_picture_everywhere` fails
/// once with `failure`; the call is still logged, as TestWallpaper's targeted SetPicture failures are.
#[derive(Debug, Clone)]
struct SpanFitFails {
    fake: FakeWallpaper,
    log: CallLog,
    failure: Rc<RefCell<Option<Failure>>>,
    armed: Rc<Cell<bool>>,
}

impl SpanFitFails {
    fn new(world: &World, failure: Failure) -> Self {
        Self {
            fake: world.wallpaper.fake.clone(),
            log: world.log.clone(),
            failure: Rc::new(RefCell::new(Some(failure))),
            armed: Rc::new(Cell::new(false)),
        }
    }
}

impl DisplayNames for SpanFitFails {
    fn display_names(&mut self) -> Result<BTreeMap<DisplayKey, String>, Failure> {
        self.fake.display_names()
    }

    fn display_layout(&mut self) -> Result<Vec<DisplayPlace>, Failure> {
        self.fake.display_layout()
    }
}

impl Wallpaper for SpanFitFails {
    fn displays(&mut self) -> Result<Vec<DisplayKey>, Failure> {
        self.fake.displays()
    }

    fn current(&mut self) -> Result<OwnBackground, Failure> {
        self.fake.current()
    }

    fn set_picture(&mut self, display: &DisplayKey, picture: &Path) -> Result<(), Failure> {
        self.fake.set_picture(display, picture)
    }

    fn clear_picture(&mut self, display: &DisplayKey) -> Result<(), Failure> {
        self.fake.clear_picture(display)
    }

    fn set_fit(&mut self, fit: Fit) -> Result<(), Failure> {
        if self.armed.replace(false)
            && let Some(failure) = self.failure.borrow_mut().take()
        {
            self.log.fail_next(Op::SetFit, failure);
        }
        self.fake.set_fit(fit)
    }

    fn set_color(&mut self, color: Color) -> Result<(), Failure> {
        self.fake.set_color(color)
    }

    fn start_rotation(&mut self, rotation: &WindowsRotation) -> Result<(), Failure> {
        self.fake.start_rotation(rotation)
    }

    fn set_picture_everywhere(&mut self, displays: &[DisplayKey], picture: &Path) -> Result<(), Failure> {
        let result = self.fake.set_picture_everywhere(displays, picture);
        if result.is_ok() && self.failure.borrow().is_some() {
            self.armed.set(true);
        }
        result
    }
}

/// Night/c.jpg.
const X: &str = "C:/Users/you/Pictures/Night/c.jpg";
const MISSING: &str = "C:/Users/you/Pictures/Missing";

/// Desktop changes, the new one-call picture included.
fn changes(calls: &[Call]) -> Vec<Call> {
    calls
        .iter()
        .filter(|c| is_mutation(c) || matches!(c, Call::SetPictureEverywhere { .. }))
        .cloned()
        .collect()
}

fn everywhere(displays: &[DisplayKey], picture: &Path) -> Call {
    Call::SetPictureEverywhere {
        displays: displays.to_vec(),
        picture: picture.to_path_buf(),
    }
}

/// The Day slideshow with fit Span.
fn span_slides() -> Background {
    let mut background = slides_bg(DAY);
    background.picture_slideshow.fit = Fit::Span;
    background
}

/// The Span slideshow as Light, one picture for every display (spread Same).
fn span_same() -> Config {
    set_spread(
        set_bg(config(), Theme::Light, span_slides()),
        Theme::Light,
        Spread::Same,
        Spread::Same,
    )
}

/// The Day slideshow (fit Stretch) as Light, one picture for every display.
fn stretch_same() -> Config {
    set_spread(
        set_bg(config(), Theme::Light, slides_bg(DAY)),
        Theme::Light,
        Spread::Same,
        Spread::Same,
    )
}

/// Displays A (U) and B (U2) under Windows' Span fit.
fn span_desktop() -> OwnBackground {
    desktop_of(&[(a(), Some(U)), (b(), Some(U2))], Fit::Span, ORIG_COLOR)
}

/// Shared Light `shared` and these own Light settings.
fn cfg_of(shared: Background, own: &[(DisplayKey, Background)]) -> Config {
    own.iter().fold(
        set_bg(config(), Theme::Light, shared),
        |config, (display, background)| set_own(config, display, Theme::Light, Some(background.clone())),
    )
}

/// B held: the shared slideshow's folder is missing; A has `own`.
fn b_held(own: Background) -> Config {
    cfg_of(slides_bg(MISSING), &[(a(), own)])
}

/// The one Span call after the fit and the color, then Span again.
fn span_changes(displays: &[DisplayKey], picture: &Path) -> Vec<Call> {
    vec![
        Call::SetFit(Fit::Span),
        Call::SetColor(SLIDE_FILL),
        everywhere(displays, picture),
        Call::SetFit(Fit::Span),
    ]
}

/// A one Span call that fails: the fit, the color and the call, no Span after it.
fn span_attempt(displays: &[DisplayKey], picture: &Path) -> Vec<Call> {
    vec![
        Call::SetFit(Fit::Span),
        Call::SetColor(SLIDE_FILL),
        everywhere(displays, picture),
    ]
}

/// A and B show `picture`, both last applied as the Span look, nothing unfinished.
fn spanned(world: &World, state: &State, picture: &Path, fill: Color) {
    assert_eq!(
        world.desktop().pictures,
        BTreeMap::from([
            (a(), Some(picture.to_path_buf())),
            (b(), Some(picture.to_path_buf()))
        ]),
        "both displays show the picture"
    );
    let span = Some(applied_picture(picture, Fit::Span, fill));
    assert_eq!(last_of(state, &a()), span, "A's last-applied value");
    assert_eq!(last_of(state, &b()), span, "B's last-applied value");
    assert!(
        state.last_applied.unfinished.is_empty(),
        "nothing unfinished: {:?}",
        state.last_applied.unfinished
    );
}

#[test]
fn span_sets_one_picture_with_one_call() {
    use yaw_core::engine::Message;

    let world = World::new(Some(&span_same()), Some(&State::default()), two_displays());
    let mut engine = start_on_fake!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(changes(&calls), span_changes(&[a(), b()], &day("a.jpg")), "start");
    assert_eq!(count_op(&calls, Op::SetPicture), 0, "start");
    spanned(&world, engine.state(), &day("a.jpg"), SLIDE_FILL);

    engine.handle(Message::Tick, &at("12:05"));
    let calls = world.take();
    assert_eq!(changes(&calls), span_changes(&[a(), b()], &day("b.jpg")), "step");
    assert_eq!(count_op(&calls, Op::SetPicture), 0, "step");
    spanned(&world, engine.state(), &day("b.jpg"), SLIDE_FILL);

    engine.handle(Message::NextBackground, &at("12:06"));
    let calls = world.take();
    assert_eq!(changes(&calls), span_changes(&[a(), b()], &day("a.jpg")), "Next");
    assert_eq!(count_op(&calls, Op::SetPicture), 0, "Next");
    spanned(&world, engine.state(), &day("a.jpg"), SLIDE_FILL);
}

#[test]
fn the_fit_change_to_span_sets_one_picture_with_one_call() {
    use yaw_core::engine::Message;

    let world = World::new(Some(&stretch_same()), Some(&State::default()), two_displays());
    let mut engine = start_on_fake!(world, at("12:00"));
    world.take();

    let mut changed = engine.config().clone();
    changed.light.background.picture_slideshow.fit = Fit::Span;
    engine.handle(Message::Settings(changed), &at("12:01"));
    let calls = world.take();
    assert_eq!(changes(&calls), span_changes(&[a(), b()], &day("a.jpg")));
}

#[test]
fn a_display_joining_under_span_gets_one_call() {
    use yaw_core::engine::Message;

    let world = World::new(Some(&span_same()), Some(&State::default()), two_displays());
    let mut engine = start_on_fake!(world, at("12:00"));
    world.take();

    let mut desktop = world.desktop();
    desktop.pictures.insert(c(), Some(path(U3)));
    world.set_desktop(desktop);
    engine.handle(Message::DisplaysChanged, &at("12:01"));
    let calls = world.take();
    assert_eq!(changes(&calls), span_changes(&[c()], &day("a.jpg")));
    assert_eq!(
        world.desktop().pictures,
        BTreeMap::from([
            (a(), Some(day("a.jpg"))),
            (b(), Some(day("a.jpg"))),
            (c(), Some(day("a.jpg"))),
        ]),
        "all three displays show the picture"
    );
    assert_eq!(
        last_of(engine.state(), &c()),
        Some(applied_picture(&day("a.jpg"), Fit::Span, SLIDE_FILL))
    );
}

#[test]
fn a_lasting_failure_of_the_one_call_skips_the_picture() {
    let world = World::new(Some(&span_same()), Some(&State::default()), two_displays());
    world.fail(
        Op::SetPictureEverywhere,
        Failure::lasting(FailureCause::Unsupported),
    );
    let engine = start_on_fake!(world, at("12:00"));
    let calls = world.take();
    let mut expected = span_attempt(&[a(), b()], &day("a.jpg"));
    expected.extend(span_changes(&[a(), b()], &day("b.jpg")));
    assert_eq!(changes(&calls), expected);
    spanned(&world, engine.state(), &day("b.jpg"), SLIDE_FILL);
    assert!(
        shown!(engine).contains(&Problem::PicturesSkipped(light(), NonZeroU32::new(1).unwrap())),
        "{:?}",
        shown!(engine)
    );
}

#[test]
fn a_short_lived_failure_of_the_one_call_is_retried() {
    use yaw_core::engine::Message;

    let world = World::new(Some(&span_same()), Some(&State::default()), two_displays());
    world.fail(
        Op::SetPictureEverywhere,
        Failure::short_lived(FailureCause::NotReady),
    );
    let mut engine = start_on_fake!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(count_op(&calls, Op::SetPictureEverywhere), 1);
    assert_eq!(count_op(&calls, Op::SetPicture), 0);
    assert_eq!(
        changes(&calls),
        span_attempt(&[a(), b()], &day("a.jpg")),
        "no Span after a failed call"
    );
    let unfinished = &engine.state().last_applied.unfinished;
    assert!(unfinished.contains(&a()), "A is unfinished: {unfinished:?}");
    assert!(unfinished.contains(&b()), "B is unfinished: {unfinished:?}");
    assert_eq!(last_of(engine.state(), &a()), None);
    assert_eq!(last_of(engine.state(), &b()), None);
    assert!(
        !shown!(engine).contains(&Problem::WallpaperNotApplied(light())),
        "{:?}",
        shown!(engine)
    );

    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_eq!(changes(&calls), span_changes(&[a(), b()], &day("a.jpg")));
    spanned(&world, engine.state(), &day("a.jpg"), SLIDE_FILL);
}

#[test]
fn a_failed_span_fit_after_the_one_call_is_retried() {
    use yaw_core::engine::Message;

    let world = World::new(Some(&span_same()), Some(&State::default()), two_displays());
    let wallpaper = SpanFitFails::new(&world, Failure::short_lived(FailureCause::NotReady));
    let mut engine = start_on!(world, wallpaper, at("12:00"));
    let calls = world.take();
    assert_eq!(
        changes(&calls),
        span_changes(&[a(), b()], &day("a.jpg")),
        "start: Span again after the one call"
    );
    let unfinished = &engine.state().last_applied.unfinished;
    assert!(unfinished.contains(&a()), "A is unfinished: {unfinished:?}");
    assert!(unfinished.contains(&b()), "B is unfinished: {unfinished:?}");
    assert_eq!(last_of(engine.state(), &a()), None);
    assert_eq!(last_of(engine.state(), &b()), None);
    assert_eq!(
        world.desktop().pictures,
        BTreeMap::from([(a(), Some(day("a.jpg"))), (b(), Some(day("a.jpg")))]),
        "the picture call itself succeeded"
    );
    assert!(
        !shown!(engine).contains(&Problem::WallpaperNotApplied(light())),
        "{:?}",
        shown!(engine)
    );

    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_eq!(changes(&calls), span_changes(&[a(), b()], &day("a.jpg")), "retry");
    spanned(&world, engine.state(), &day("a.jpg"), SLIDE_FILL);
}

#[test]
fn the_barrier_keeps_per_display_calls() {
    let world = World::new(
        Some(&b_held(picture_bg(X))),
        Some(&State::default()),
        span_desktop(),
    );
    let _engine = start_on_fake!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(changes(&calls), vec![set_picture(&a(), &path(X))]);
    assert_eq!(count_op(&calls, Op::SetPictureEverywhere), 0);
}

#[test]
fn span_beside_own_settings_keeps_per_display_calls() {
    use yaw_core::engine::Message;

    let cfg = cfg_of(span_slides(), &[(a(), color_bg(C_NEW))]);
    let world = World::new(Some(&cfg), Some(&State::default()), two_displays());
    let mut engine = start_on_fake!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(
        changes(&calls),
        vec![
            Call::SetFit(Fit::Fill),
            set_picture(&a(), &slot_a(&a())),
            Call::SetColor(SLIDE_FILL),
            set_picture(&b(), &day("a.jpg")),
        ]
    );
    assert_eq!(count_op(&calls, Op::SetPictureEverywhere), 0);

    let removed = set_own(engine.config().clone(), &a(), Theme::Light, None);
    engine.handle(Message::Settings(removed), &at("12:01"));
    let calls = world.take();
    assert_eq!(changes(&calls), span_changes(&[a(), b()], &day("a.jpg")));
}

#[test]
fn other_fits_keep_per_display_calls() {
    use yaw_core::engine::Message;

    let world = World::new(Some(&stretch_same()), Some(&State::default()), two_displays());
    let mut engine = start_on_fake!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(
        changes(&calls),
        vec![
            Call::SetFit(SLIDE_FIT),
            Call::SetColor(SLIDE_FILL),
            set_picture(&a(), &day("a.jpg")),
            set_picture(&b(), &day("a.jpg")),
        ]
    );
    assert_eq!(count_op(&calls, Op::SetPictureEverywhere), 0, "start");

    engine.handle(Message::Tick, &at("12:05"));
    let calls = world.take();
    assert_eq!(
        set_pictures_of(&calls),
        vec![set_picture(&a(), &day("b.jpg")), set_picture(&b(), &day("b.jpg"))]
    );
    assert_eq!(count_op(&calls, Op::SetPictureEverywhere), 0, "step");
}
