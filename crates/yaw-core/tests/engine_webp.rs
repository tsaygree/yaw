#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! The engine and Windows' WebP decoder (DESIGN.md §6.3, §6.6): while the decoder is missing or
//! fails to start, a folder's WebP pictures are left out before any header check and counted in
//! their own problem, and a WebP single picture isn't applied; the engine asks Windows at most once
//! per message and only while WebP pictures are involved, keeps the last answer when asking fails,
//! and lets the WebP pictures back once the decoder works. A selection change clears the problem.
//!
//! The engine and the new API are imported inside each test (its macros too). All data is
//! synthetic: placeholder paths never touched on disk.

#[macro_use]
mod engine_support;

use std::num::NonZeroU32;

use engine_support::*;
use yaw_core::appearance::Theme;
use yaw_core::config::{Config, Interval};
use yaw_core::fakes::{Call, Op};
use yaw_core::interfaces::{Failure, FailureCause, PictureFormat};
use yaw_core::problems::Problem;

/// A single WebP picture, its extension in mixed case.
const SINGLE_WEBP: &str = "C:/Users/you/Pictures/Single/leaf.WebP";

/// Start an engine like `start!`, with the shell's WebP decoder state `webp`.
macro_rules! start_with {
    ($world:expr, $webp:expr, $now:expr) => {{
        use yaw_core::engine::{Capabilities, Engine, Platform};
        Engine::start(
            Platform {
                theme: $world.theme.clone(),
                wallpaper: $world.wallpaper.clone(),
                folder: $world.folder.clone(),
                store: $world.store.clone(),
                autostart: Box::new(yaw_core::fakes::FakeAutostart::new()),
            },
            $world.random.clone(),
            Capabilities {
                hdr: $world.hdr,
                webp: $webp,
            },
            &$now,
        )
    }};
}

fn n(count: u32) -> NonZeroU32 {
    NonZeroU32::new(count).unwrap()
}

/// Light: a five-minute picture slideshow of DAY; Dark: "Don't change".
fn slides() -> Config {
    set_bg(config(), Theme::Light, slides_bg(DAY))
}

/// The same with a one-day interval, so no deadline passes during a test.
fn long_slides() -> Config {
    let mut background = slides_bg(DAY);
    background.picture_slideshow.interval_minutes = Interval::new(1440).unwrap();
    set_bg(config(), Theme::Light, background)
}

/// Light: the single WebP picture.
fn single_webp() -> Config {
    set_bg(config(), Theme::Light, picture_bg(SINGLE_WEBP))
}

fn shown_on_a(world: &World) -> Option<std::path::PathBuf> {
    world.desktop().pictures[&a()].clone()
}

/// Header checks of `.webp` files (extension in any case), written here independently.
fn checks_of_webp(calls: &[Call]) -> usize {
    calls
        .iter()
        .filter(|call| match call {
            Call::Check(picture) => picture
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| extension.eq_ignore_ascii_case("webp")),
            _ => false,
        })
        .count()
}

// ---------------------------------------------------------------------------------------------
// Problems
// ---------------------------------------------------------------------------------------------

#[test]
fn missing_decoder_leaves_webp_pictures_out_with_their_own_problem() {
    use yaw_core::contract::PictureCount;
    use yaw_core::engine::Message;
    use yaw_core::interfaces::WebpDecoder;

    let world = World::with(&slides());
    world.folder.put(
        &path(DAY),
        vec![day("a.jpg"), day("b.webp"), day("c.WEBP"), day("d.png")],
    );
    world.folder.set_webp_decoder(Ok(WebpDecoder::Missing));
    world.set_check(&day("b.webp"), Ok(PictureFormat::Webp));
    world.set_check(&day("c.WEBP"), Ok(PictureFormat::Webp));
    let now = at("12:00");
    let mut engine = start!(world, now);
    let calls = world.take();
    assert_eq!(shown_on_a(&world), Some(day("a.jpg")));
    assert_eq!(count_op(&calls, Op::WebpDecoder), 1, "{calls:?}");
    assert_eq!(checks_of_webp(&calls), 0, "{calls:?}");
    let problem = Problem::WebpDecoderMissing(light(), n(2));
    assert_eq!(shown!(engine), vec![problem.clone()]);
    assert_eq!(notified!(engine), vec![problem.clone()]);
    let snapshot = engine.snapshot(&now);
    assert_eq!(
        snapshot.light.pictures,
        Some(PictureCount { pictures: 2, hdr: 0 })
    );
    assert_eq!(snapshot.capabilities.webp, WebpDecoder::Missing);

    engine.handle(Message::NextBackground, &at("12:01"));
    assert_eq!(shown_on_a(&world), Some(day("d.png")));
    engine.handle(Message::NextBackground, &at("12:02"));
    assert_eq!(shown_on_a(&world), Some(day("a.jpg")));
    let calls = world.take();
    assert_eq!(checks_of_webp(&calls), 0, "{calls:?}");
    assert_eq!(shown!(engine), vec![problem], "no PicturesSkipped");
    assert_eq!(notified!(engine), Vec::<Problem>::new());
}

#[test]
fn failing_decoder_has_its_own_problem() {
    use yaw_core::interfaces::WebpDecoder;

    let world = World::with(&slides());
    world.folder.put(&path(DAY), vec![day("a.jpg"), day("b.webp")]);
    world.folder.set_webp_decoder(Ok(WebpDecoder::FailsToStart));
    let now = at("12:00");
    let engine = start!(world, now);
    let calls = world.take();
    let problem = Problem::WebpDecoderFailsToStart(light(), n(1));
    assert_eq!(shown!(engine), vec![problem.clone()]);
    assert_eq!(
        problem.text(),
        "1 WebP picture can't be shown because Windows' WebP decoder doesn't start. Update or reinstall WebP Image Extensions from the Microsoft Store."
    );
    assert_eq!(shown_on_a(&world), Some(day("a.jpg")));
    assert_eq!(count(&calls, &Call::Check(day("b.webp"))), 0, "{calls:?}");
    assert_eq!(engine.snapshot(&now).capabilities.webp, WebpDecoder::FailsToStart);
}

#[test]
fn single_webp_picture_gets_the_problem_at_its_field() {
    use yaw_core::engine::Message;
    use yaw_core::interfaces::WebpDecoder;

    let world = World::with(&single_webp());
    world.folder.set_webp_decoder(Ok(WebpDecoder::Missing));
    world.set_check(&path(SINGLE_WEBP), Ok(PictureFormat::Webp));
    let mut engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(count_op(&calls, Op::Check), 0, "{calls:?}");
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(count_op(&calls, Op::WebpDecoder), 1, "{calls:?}");
    assert_eq!(
        notified!(engine),
        vec![Problem::WebpDecoderMissing(light(), n(1))],
        "no PictureNotApplied"
    );

    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_eq!(count_op(&calls, Op::WebpDecoder), 1, "asked again: {calls:?}");
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(notified!(engine), Vec::<Problem>::new());

    world.folder.set_webp_decoder(Ok(WebpDecoder::FailsToStart));
    engine.handle(Message::Tick, &at("12:02"));
    assert_eq!(
        shown!(engine),
        vec![Problem::WebpDecoderFailsToStart(light(), n(1))]
    );
    assert_eq!(notified!(engine), Vec::<Problem>::new());
}

#[test]
fn folder_of_only_webp_is_empty_and_says_why() {
    use yaw_core::contract::PictureCount;
    use yaw_core::engine::Message;
    use yaw_core::interfaces::WebpDecoder;

    let world = World::with(&slides());
    world.folder.put(&path(DAY), vec![day("a.webp"), day("b.webp")]);
    world.folder.set_webp_decoder(Ok(WebpDecoder::Missing));
    world.set_check(&day("a.webp"), Ok(PictureFormat::Webp));
    world.set_check(&day("b.webp"), Ok(PictureFormat::Webp));
    let mut engine = start!(world, at("12:00"));
    let calls = world.take();
    let expected = vec![
        Problem::WebpDecoderMissing(light(), n(2)),
        Problem::FolderEmpty(light()),
    ];
    assert_eq!(shown!(engine), expected);
    assert_eq!(shown_on_a(&world), Some(path(U)));
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(notified!(engine), expected);

    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_eq!(count_op(&calls, Op::Scan), 1, "{calls:?}");
    assert_eq!(count_op(&calls, Op::WebpDecoder), 1, "{calls:?}");
    assert_eq!(count_op(&calls, Op::Check), 0, "{calls:?}");
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(shown!(engine), expected);
    assert_eq!(notified!(engine), Vec::<Problem>::new());

    world.folder.set_webp_decoder(Ok(WebpDecoder::Works));
    let now = at("12:02");
    engine.handle(Message::Tick, &now);
    assert_eq!(shown_on_a(&world), Some(day("a.webp")));
    assert_eq!(shown!(engine), Vec::<Problem>::new());
    assert_eq!(
        engine.snapshot(&now).light.pictures,
        Some(PictureCount { pictures: 2, hdr: 0 })
    );
}

// ---------------------------------------------------------------------------------------------
// The decoder starts working, or stops
// ---------------------------------------------------------------------------------------------

#[test]
fn slideshow_problem_clears_at_the_next_message_once_the_decoder_works() {
    use yaw_core::contract::PictureCount;
    use yaw_core::engine::Message;
    use yaw_core::interfaces::WebpDecoder;

    let world = World::with(&long_slides());
    world.folder.put(&path(DAY), vec![day("a.jpg"), day("b.webp")]);
    world.folder.set_webp_decoder(Ok(WebpDecoder::Missing));
    world.set_check(&day("b.webp"), Ok(PictureFormat::Webp));
    let mut engine = start!(world, at("12:00"));
    world.take();
    assert_eq!(shown_on_a(&world), Some(day("a.jpg")));
    let problem = Problem::WebpDecoderMissing(light(), n(1));
    assert_eq!(shown!(engine), vec![problem.clone()]);

    // Still missing: asked again, but no rescan and no step.
    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_eq!(count_op(&calls, Op::WebpDecoder), 1, "{calls:?}");
    assert_eq!(count_op(&calls, Op::Scan), 0, "{calls:?}");
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(shown!(engine), vec![problem.clone()]);

    // Locked: nothing is asked.
    world.folder.set_webp_decoder(Ok(WebpDecoder::Works));
    engine.handle(Message::Locked, &at("12:02"));
    let calls = world.take();
    assert_eq!(count_op(&calls, Op::WebpDecoder), 0, "{calls:?}");
    assert_eq!(count_op(&calls, Op::Scan), 0, "{calls:?}");
    assert_eq!(shown!(engine), vec![problem]);

    // Unlocked: asked once, works, the folder is rescanned without a step.
    let now = at("12:03");
    engine.handle(Message::Unlocked, &now);
    let calls = world.take();
    assert_eq!(count_op(&calls, Op::WebpDecoder), 1, "{calls:?}");
    assert_eq!(count_op(&calls, Op::Scan), 1, "{calls:?}");
    assert_eq!(mutations(&calls), Vec::<Call>::new(), "no step");
    assert_eq!(shown_on_a(&world), Some(day("a.jpg")));
    assert_eq!(shown!(engine), Vec::<Problem>::new());
    let snapshot = engine.snapshot(&now);
    assert_eq!(
        snapshot.light.pictures,
        Some(PictureCount { pictures: 2, hdr: 0 })
    );
    assert_eq!(snapshot.capabilities.webp, WebpDecoder::Works);

    engine.handle(Message::NextBackground, &at("12:04"));
    let calls = world.take();
    assert_eq!(shown_on_a(&world), Some(day("b.webp")));
    assert_in_order(
        &calls,
        &[Call::Check(day("b.webp")), set_picture(&a(), &day("b.webp"))],
    );
}

#[test]
fn different_slideshow_problem_clears_at_the_next_message_once_the_decoder_works() {
    use yaw_core::engine::Message;
    use yaw_core::interfaces::WebpDecoder;
    use yaw_core::state::State;

    // Two displays share the Different slideshow: each display shows its own card.
    let world = World::new(Some(&long_slides()), Some(&State::default()), two_displays());
    world
        .folder
        .put(&path(DAY), vec![day("a.jpg"), day("b.webp"), day("c.jpg")]);
    world.folder.set_webp_decoder(Ok(WebpDecoder::Missing));
    world.set_check(&day("b.webp"), Ok(PictureFormat::Webp));
    let mut engine = start!(world, at("12:00"));
    world.take();
    assert_eq!(
        picture_slot(engine.state(), &a(), Theme::Light),
        Some(shown_since(day("a.jpg"), &at("12:00")))
    );
    assert_eq!(
        picture_slot(engine.state(), &b(), Theme::Light),
        Some(shown_since(day("c.jpg"), &at("12:00")))
    );
    assert_eq!(shown!(engine), vec![Problem::WebpDecoderMissing(light(), n(1))]);

    // Still missing: asked again, but no rescan.
    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_eq!(count_op(&calls, Op::WebpDecoder), 1, "missing: asked {calls:?}");
    assert_eq!(count_op(&calls, Op::Scan), 0, "missing: no rescan {calls:?}");

    // Locked: nothing is asked.
    world.folder.set_webp_decoder(Ok(WebpDecoder::Works));
    engine.handle(Message::Locked, &at("12:02"));
    let calls = world.take();
    assert_eq!(
        count_op(&calls, Op::WebpDecoder),
        0,
        "locked: not asked {calls:?}"
    );
    assert_eq!(count_op(&calls, Op::Scan), 0, "locked: no rescan {calls:?}");

    // Unlocked: asked once, works, the folder is rescanned without a step.
    engine.handle(Message::Unlocked, &at("12:03"));
    let calls = world.take();
    assert_eq!(count_op(&calls, Op::WebpDecoder), 1, "unlocked: asked {calls:?}");
    assert_eq!(count_op(&calls, Op::Scan), 1, "unlocked: rescan {calls:?}");
    assert_eq!(mutations(&calls), Vec::<Call>::new(), "no step");
    assert_eq!(shown!(engine), Vec::<Problem>::new(), "problem cleared");
}

#[test]
fn single_problem_clears_once_the_decoder_works() {
    use yaw_core::engine::Message;
    use yaw_core::interfaces::WebpDecoder;

    let world = World::with(&single_webp());
    world.folder.set_webp_decoder(Ok(WebpDecoder::Missing));
    let mut engine = start_with!(world, WebpDecoder::Works, at("12:00"));
    world.take();
    assert_eq!(
        engine.snapshot(&at("12:00")).capabilities.webp,
        WebpDecoder::Missing,
        "the engine's answer replaced the shell's"
    );
    assert_eq!(shown!(engine), vec![Problem::WebpDecoderMissing(light(), n(1))]);

    world.folder.set_webp_decoder(Ok(WebpDecoder::Works));
    world.set_check(&path(SINGLE_WEBP), Ok(PictureFormat::Webp));
    let now = at("12:01");
    engine.handle(Message::Tick, &now);
    let calls = world.take();
    assert_eq!(
        count(&calls, &set_picture(&a(), &path(SINGLE_WEBP))),
        1,
        "{calls:?}"
    );
    assert_eq!(shown_on_a(&world), Some(path(SINGLE_WEBP)));
    assert_eq!(shown!(engine), Vec::<Problem>::new());
    assert_eq!(engine.snapshot(&now).capabilities.webp, WebpDecoder::Works);
}

#[test]
fn shown_single_webp_gets_the_problem_when_the_decoder_stops() {
    use yaw_core::engine::Message;
    use yaw_core::interfaces::WebpDecoder;

    let world = World::with(&single_webp());
    world.set_check(&path(SINGLE_WEBP), Ok(PictureFormat::Webp));
    let mut engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(
        count(&calls, &set_picture(&a(), &path(SINGLE_WEBP))),
        1,
        "{calls:?}"
    );
    assert_eq!(shown!(engine), Vec::<Problem>::new());
    assert_eq!(notified!(engine), Vec::<Problem>::new());

    world.folder.set_webp_decoder(Ok(WebpDecoder::Missing));
    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(shown_on_a(&world), Some(path(SINGLE_WEBP)));
    let problem = Problem::WebpDecoderMissing(light(), n(1));
    assert_eq!(shown!(engine), vec![problem.clone()]);
    assert_eq!(notified!(engine), vec![problem]);

    world.folder.set_webp_decoder(Ok(WebpDecoder::Works));
    engine.handle(Message::Tick, &at("12:02"));
    let calls = world.take();
    assert_eq!(mutations(&calls), Vec::<Call>::new(), "nothing re-applied");
    assert_eq!(shown!(engine), Vec::<Problem>::new());
}

#[test]
fn working_decoder_keeps_webp_pictures() {
    use yaw_core::contract::PictureCount;
    use yaw_core::engine::Message;

    // A WebP picture is checked and shown like any other.
    let world = World::with(&slides());
    world.folder.put(&path(DAY), vec![day("a.jpg"), day("b.webp")]);
    world.set_check(&day("b.webp"), Ok(PictureFormat::Webp));
    let now = at("12:00");
    let mut engine = start!(world, now);
    let calls = world.take();
    assert_eq!(count_op(&calls, Op::WebpDecoder), 1, "{calls:?}");
    assert_eq!(shown!(engine), Vec::<Problem>::new());
    assert_eq!(
        engine.snapshot(&now).light.pictures,
        Some(PictureCount { pictures: 2, hdr: 0 })
    );
    engine.handle(Message::NextBackground, &at("12:01"));
    let calls = world.take();
    assert_eq!(shown_on_a(&world), Some(day("b.webp")));
    assert_in_order(
        &calls,
        &[Call::Check(day("b.webp")), set_picture(&a(), &day("b.webp"))],
    );

    // A broken WebP file while the decoder works is counted as skipped.
    let world = World::with(&slides());
    world.folder.put(&path(DAY), vec![day("a.jpg"), day("b.webp")]);
    world.set_check(&day("b.webp"), Err(Failure::lasting(FailureCause::Unsupported)));
    let mut engine = start!(world, at("12:00"));
    engine.handle(Message::NextBackground, &at("12:01"));
    assert_eq!(
        shown!(engine),
        vec![Problem::PicturesSkipped(light(), n(1))],
        "no WebP problem"
    );
}

// ---------------------------------------------------------------------------------------------
// Asking Windows
// ---------------------------------------------------------------------------------------------

#[test]
fn decoder_is_asked_once_and_only_for_webp() {
    use yaw_core::engine::Message;
    use yaw_core::interfaces::WebpDecoder;

    // No WebP picture involved: never asked, the shell's value stays.
    let world = World::with(&slides());
    let mut engine = start_with!(world, WebpDecoder::FailsToStart, at("12:00"));
    engine.handle(Message::NextBackground, &at("12:01"));
    let now = at("12:02");
    engine.handle(Message::Tick, &now);
    let calls = world.take();
    assert_eq!(count_op(&calls, Op::WebpDecoder), 0, "{calls:?}");
    assert_eq!(engine.snapshot(&now).capabilities.webp, WebpDecoder::FailsToStart);
    assert_eq!(shown!(engine), Vec::<Problem>::new());

    // A re-ask and a rescan in one message ask once.
    let world = World::with(&slides());
    world.folder.put(&path(DAY), vec![day("a.jpg"), day("b.webp")]);
    world.folder.set_webp_decoder(Ok(WebpDecoder::Missing));
    let mut engine = start!(world, at("12:00"));
    world.take();
    engine.handle(Message::NextBackground, &at("12:01"));
    let calls = world.take();
    assert_eq!(count_op(&calls, Op::WebpDecoder), 1, "{calls:?}");
    assert_eq!(count_op(&calls, Op::Scan), 1, "{calls:?}");

    // A failed ask keeps the last answer.
    world.folder.set_webp_decoder(Ok(WebpDecoder::Works));
    world.fail(Op::WebpDecoder, Failure::short_lived(FailureCause::NotReady));
    let now = at("12:02");
    engine.handle(Message::Tick, &now);
    let calls = world.take();
    assert_eq!(count_op(&calls, Op::WebpDecoder), 1, "{calls:?}");
    assert_eq!(count_op(&calls, Op::Scan), 0, "{calls:?}");
    assert_eq!(
        shown!(engine),
        vec![Problem::WebpDecoderMissing(light(), n(1))],
        "no other problem"
    );
    assert_eq!(engine.snapshot(&now).capabilities.webp, WebpDecoder::Missing);
    engine.handle(Message::Tick, &at("12:03"));
    assert_eq!(
        shown!(engine),
        Vec::<Problem>::new(),
        "the stored Works is read now"
    );

    // Failed asks from the start keep Works, so the WebP picture is tried like any other. Each
    // message asks once, so the stored Missing would be read at the third message: stop before it.
    let world = World::with(&slides());
    world.folder.put(&path(DAY), vec![day("a.jpg"), day("b.webp")]);
    world.folder.set_webp_decoder(Ok(WebpDecoder::Missing));
    world.fail(Op::WebpDecoder, Failure::short_lived(FailureCause::Other));
    world.fail(Op::WebpDecoder, Failure::short_lived(FailureCause::Other));
    world.set_check(&day("b.webp"), Ok(PictureFormat::Webp));
    let mut engine = start!(world, at("12:00"));
    world.take();
    assert_eq!(shown_on_a(&world), Some(day("a.jpg")));
    assert_eq!(shown!(engine), Vec::<Problem>::new());
    let now = at("12:01");
    engine.handle(Message::NextBackground, &now);
    let calls = world.take();
    assert_eq!(shown_on_a(&world), Some(day("b.webp")));
    assert_in_order(
        &calls,
        &[Call::Check(day("b.webp")), set_picture(&a(), &day("b.webp"))],
    );
    assert_eq!(engine.snapshot(&now).capabilities.webp, WebpDecoder::Works);
}

#[test]
fn selection_change_clears_and_notifies_once() {
    use yaw_core::engine::Message;
    use yaw_core::interfaces::WebpDecoder;

    let world = World::with(&slides());
    world
        .folder
        .put(&path(DAY), vec![day("a.jpg"), day("b.webp"), day("c.webp")]);
    world.folder.set_webp_decoder(Ok(WebpDecoder::Missing));
    let mut engine = start!(world, at("12:00"));
    assert_eq!(
        notified!(engine),
        vec![Problem::WebpDecoderMissing(light(), n(2))]
    );

    // Fewer WebP pictures: the count changes, no new notification.
    world.folder.put(&path(DAY), vec![day("a.jpg"), day("b.webp")]);
    engine.handle(Message::NextBackground, &at("12:01"));
    assert_eq!(shown!(engine), vec![Problem::WebpDecoderMissing(light(), n(1))]);
    assert_eq!(notified!(engine), Vec::<Problem>::new());

    // The decoder now fails to start: the problem is replaced, no new notification.
    world.folder.set_webp_decoder(Ok(WebpDecoder::FailsToStart));
    engine.handle(Message::NextBackground, &at("12:02"));
    let failing = Problem::WebpDecoderFailsToStart(light(), n(1));
    assert_eq!(shown!(engine), vec![failing.clone()]);
    assert_eq!(notified!(engine), Vec::<Problem>::new());

    // Dark ("Don't change") is active: Light's problem stays.
    engine.handle(Message::Tick, &at("17:30"));
    assert!(shown!(engine).contains(&failing), "{:?}", shown!(engine));

    // Light's folder changes while Light is inactive: its WebP problem clears.
    let cfg = set_bg(config(), Theme::Light, slides_bg(NIGHT));
    engine.handle(Message::Settings(cfg), &at("17:31"));
    let shown = shown!(engine);
    assert!(
        !shown.iter().any(|problem| matches!(
            problem,
            Problem::WebpDecoderMissing(..) | Problem::WebpDecoderFailsToStart(..)
        )),
        "{shown:?}"
    );
}
