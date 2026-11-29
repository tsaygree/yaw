#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! The engine's slideshows (DESIGN.md §6.3, §6.6): when a slideshow moves (its deadline, theme
//! activation, unlock, Next background, settings changes), saved positions and shuffle rounds,
//! nothing chosen yet, folder problems notified once per appearance, pictures skipped when their
//! header check fails or Windows refuses them, and short-lived failures retried with the same item.
//!
//! The engine is imported inside each test (its macros too). All data is synthetic.

#[macro_use]
mod engine_support;

use std::num::NonZeroU32;
use std::path::PathBuf;

use engine_support::*;
use yaw_core::appearance::{Fit, Theme};
use yaw_core::config::{Config, Interval, Mode, Source};
use yaw_core::fakes::{Call, Op};
use yaw_core::interfaces::{Failure, FailureCause, PictureFormat};
use yaw_core::problems::Problem;
use yaw_core::slideshow::{self, Play};
use yaw_core::state::{OwnBackground, Shown, SlideshowState, State};

fn short() -> Failure {
    Failure::short_lived(FailureCause::Other)
}

fn n(count: u32) -> NonZeroU32 {
    NonZeroU32::new(count).unwrap()
}

fn slides() -> Config {
    set_bg(config(), Theme::Light, slides_bg(DAY))
}

fn shown_at(item: PathBuf, time: &str) -> SlideshowState<PathBuf> {
    SlideshowState {
        current: Some(Shown {
            item,
            at: at(time).timestamp(),
        }),
        bag: Vec::new(),
    }
}

fn set_pictures(calls: &[Call]) -> Vec<Call> {
    calls
        .iter()
        .filter(|call| matches!(call, Call::SetPicture { .. }))
        .cloned()
        .collect()
}

fn slide_apply(item: PathBuf) -> Vec<Call> {
    vec![
        Call::SetFit(SLIDE_FIT),
        Call::SetColor(SLIDE_FILL),
        set_picture(&a(), &item),
    ]
}

fn sorted(mut problems: Vec<Problem>) -> Vec<Problem> {
    problems.sort_by_key(|problem| format!("{problem:?}"));
    problems
}

// ---------------------------------------------------------------------------------------------
// When a slideshow moves
// ---------------------------------------------------------------------------------------------

#[test]
fn picture_step_is_inclusive_at_deadline() {
    use yaw_core::engine::Message;

    let world = World::with(&slides());
    let mut engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_in_order(
        &calls,
        &[
            Call::Displays,
            scan(DAY, false),
            Call::Check(day("a.jpg")),
            Call::Current,
            set_picture(&a(), &day("a.jpg")),
        ],
    );
    assert_eq!(
        engine.state().slideshows.shared.light.picture,
        shown_at(day("a.jpg"), "12:00")
    );

    engine.handle(Message::Tick, &at("12:04:59"));
    let calls = world.take();
    assert_eq!(count_op(&calls, Op::Scan), 0);
    assert_eq!(mutations(&calls), Vec::<Call>::new());

    engine.handle(Message::Tick, &at("12:05"));
    let calls = world.take();
    assert_in_order(
        &calls,
        &[
            scan(DAY, false),
            Call::Check(day("b.jpg")),
            set_picture(&a(), &day("b.jpg")),
        ],
    );
    assert_eq!(mutations(&calls), slide_apply(day("b.jpg")));
    let position = shown_at(day("b.jpg"), "12:05");
    assert_eq!(engine.state().slideshows.shared.light.picture, position);
    assert_eq!(world.state_on_disk().slideshows.shared.light.picture, position);
}

#[test]
fn activation_keeps_unexpired_current_item() {
    use yaw_core::engine::Message;

    let mut state = State::default();
    state.slideshows.shared.dark.picture = shown_at(night("d.jpg"), "16:58");
    let cfg = set_bg(config(), Theme::Dark, slides_bg(NIGHT));
    let world = World::seeded(&cfg, &state, original_desktop());
    let mut engine = start!(world, at("16:00"));
    let calls = world.take();
    assert_eq!(count_op(&calls, Op::Scan), 0);

    engine.handle(Message::Tick, &at("17:00"));
    let calls = world.take();
    assert_eq!(count(&calls, &scan(NIGHT, false)), 1);
    assert_eq!(set_pictures(&calls), vec![set_picture(&a(), &night("d.jpg"))]);
    assert_eq!(
        engine.state().slideshows.shared.dark.picture,
        shown_at(night("d.jpg"), "16:58")
    );
    assert_eq!(themes(&calls), vec![Theme::Dark]);
}

#[test]
fn activation_advances_due_or_removed_item_once() {
    use yaw_core::engine::Message;

    let items = vec![night("c.jpg"), night("d.jpg")];
    // Overdue, and a current item no longer in the folder (not yet due).
    for saved in [
        shown_at(night("d.jpg"), "16:50"),
        shown_at(night("cc.jpg"), "16:58"),
    ] {
        let play = Play {
            interval: Interval::new(5).unwrap(),
            shuffle: false,
        };
        let expected = slideshow::show(
            &saved,
            &items,
            play,
            at("17:00").timestamp(),
            &mut TestRandom::default(),
        )
        .unwrap();
        assert_eq!(expected.current.as_ref().unwrap().at, at("17:00").timestamp());

        let mut state = State::default();
        state.slideshows.shared.dark.picture = saved.clone();
        let cfg = set_bg(config(), Theme::Dark, slides_bg(NIGHT));
        let world = World::seeded(&cfg, &state, original_desktop());
        let mut engine = start!(world, at("16:00"));
        world.take();

        engine.handle(Message::Tick, &at("17:00"));
        let calls = world.take();
        let item = expected.current.clone().unwrap().item;
        assert_eq!(count_op(&calls, Op::Scan), 1, "{saved:?}");
        assert_eq!(set_pictures(&calls), vec![set_picture(&a(), &item)], "{saved:?}");
        assert_eq!(
            engine.state().slideshows.shared.dark.picture,
            expected,
            "{saved:?}"
        );
    }
}

#[test]
fn lock_defers_step_until_unlock() {
    use yaw_core::engine::Message;

    let world = World::with(&slides());
    let mut engine = start!(world, at("12:00"));
    engine.handle(Message::Locked, &at("12:01"));
    world.take();

    engine.handle(Message::Tick, &at("12:06"));
    let calls = world.take();
    assert_eq!(count_op(&calls, Op::Scan), 0);
    assert_eq!(mutations(&calls), Vec::<Call>::new());

    engine.handle(Message::Unlocked, &at("12:07"));
    let calls = world.take();
    assert_eq!(count_op(&calls, Op::Scan), 1);
    assert_eq!(set_pictures(&calls), vec![set_picture(&a(), &day("b.jpg"))]);
    assert_eq!(
        engine.state().slideshows.shared.light.picture,
        shown_at(day("b.jpg"), "12:07")
    );
}

#[test]
fn locked_activation_shows_new_theme_item() {
    use yaw_core::engine::Message;

    let cfg = set_bg(config(), Theme::Dark, slides_bg(NIGHT));
    let world = World::with(&cfg);
    let mut engine = start!(world, at("16:00"));
    engine.handle(Message::Locked, &at("16:30"));
    world.take();

    engine.handle(Message::Tick, &at("17:00"));
    let calls = world.take();
    assert_eq!(count(&calls, &scan(NIGHT, false)), 1);
    assert_eq!(set_pictures(&calls), vec![set_picture(&a(), &night("c.jpg"))]);
    assert!(
        index(&calls, &set_picture(&a(), &night("c.jpg"))) < index(&calls, &Call::ApplyTheme(Theme::Dark))
    );
    assert_eq!(themes(&calls), vec![Theme::Dark]);
}

#[test]
fn locked_activation_steps_an_overdue_color_slideshow() {
    use yaw_core::engine::Message;

    let cfg = set_bg(config(), Theme::Dark, color_slides_bg(&[C_LIGHT, C_DARK, C_NEW]));
    let mut state = State::default();
    state.slideshows.shared.dark.color = shown_since(C_DARK, &at("15:00"));
    let world = World::seeded(&cfg, &state, original_desktop());
    let mut engine = start!(world, at("16:50"));
    engine.handle(Message::Locked, &at("16:51"));

    engine.handle(Message::Tick, &at("17:00"));
    assert_eq!(
        shared_slot(engine.state(), Theme::Dark).color,
        shown_since(C_NEW, &at("17:00"))
    );
}

#[test]
fn sleep_over_many_intervals_moves_once() {
    use yaw_core::engine::Message;

    let world = World::with(&slides());
    let mut engine = start!(world, at("12:00"));
    world.take();

    engine.handle(Message::Woke, &at("12:16"));
    let calls = world.take();
    assert_eq!(count_op(&calls, Op::Scan), 1);
    assert_eq!(mutations(&calls), slide_apply(day("b.jpg")));
    let position = engine.state().slideshows.shared.light.picture.clone();
    assert_eq!(position, shown_at(day("b.jpg"), "12:16"));
    assert_eq!(
        slideshow::next_change(&position, Interval::new(5).unwrap()),
        Some(at("12:21").timestamp())
    );
    assert_eq!(engine.next_check(), at("12:17").timestamp());
}

#[test]
fn next_background_restarts_interval() {
    use yaw_core::engine::Message;

    let world = World::with(&slides());
    let mut engine = start!(world, at("12:00"));
    world.take();

    engine.handle(Message::NextBackground, &at("12:02"));
    let calls = world.take();
    assert_eq!(count_op(&calls, Op::Scan), 1);
    assert_eq!(mutations(&calls), slide_apply(day("b.jpg")));
    assert_eq!(
        engine.state().slideshows.shared.light.picture,
        shown_at(day("b.jpg"), "12:02")
    );

    // The old deadline no longer moves it.
    engine.handle(Message::Tick, &at("12:05"));
    let calls = world.take();
    assert_eq!(count_op(&calls, Op::Scan), 0);
    assert_eq!(mutations(&calls), Vec::<Call>::new());

    engine.handle(Message::Tick, &at("12:07"));
    let calls = world.take();
    assert_eq!(set_pictures(&calls), vec![set_picture(&a(), &day("a.jpg"))]);
}

#[test]
fn color_position_is_saved_and_resumed() {
    use yaw_core::engine::Message;

    let cfg = set_bg(
        config(),
        Theme::Light,
        color_slides_bg(&[C_LIGHT, C_NEW, C_OTHER]),
    );
    let world = World::with(&cfg);
    let mut engine = start!(world, at("12:00"));
    assert_eq!(
        mutations(&world.take()),
        vec![clear_picture(&a()), Call::SetColor(C_LIGHT)]
    );

    engine.handle(Message::Tick, &at("12:05"));
    let calls = world.take();
    assert_eq!(count_op(&calls, Op::Scan), 0);
    assert_eq!(
        mutations(&calls),
        vec![clear_picture(&a()), Call::SetColor(C_NEW)]
    );
    let position = SlideshowState {
        current: Some(Shown {
            item: C_NEW,
            at: at("12:05").timestamp(),
        }),
        bag: Vec::new(),
    };
    assert_eq!(world.state_on_disk().slideshows.shared.light.color, position);
    drop(engine);

    // A restart before the deadline keeps the color: no change, no write.
    let engine = start!(world, at("12:07"));
    let calls = world.take();
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(count_op(&calls, Op::Write), 0);
    assert_eq!(engine.state().slideshows.shared.light.color, position);
}

#[test]
fn shuffle_consumes_saved_bag() {
    use yaw_core::engine::Message;

    let mut background = slides_bg(DAY);
    background.picture_slideshow.shuffle = true;
    let cfg = set_bg(config(), Theme::Light, background);
    let mut state = State::default();
    state.slideshows.shared.light.picture = SlideshowState {
        current: Some(Shown {
            item: day("a.jpg"),
            at: at("11:00").timestamp(),
        }),
        bag: vec![day("c.jpg"), day("b.jpg")],
    };
    let mut world = World::seeded(&cfg, &state, original_desktop());
    world
        .folder
        .put(&path(DAY), vec![day("a.jpg"), day("b.jpg"), day("c.jpg")]);
    let seeds = [u64::MAX / 3, 7, u64::MAX];
    world.random = TestRandom::new(&seeds);

    // The saved round is used first, without drawing.
    let mut engine = start!(world, at("12:00"));
    assert_eq!(
        set_pictures(&world.take()),
        vec![set_picture(&a(), &day("c.jpg"))]
    );
    let position = engine.state().slideshows.shared.light.picture.clone();
    assert_eq!(position.bag, vec![day("b.jpg")]);
    assert_eq!(world.state_on_disk().slideshows.shared.light.picture, position);

    engine.handle(Message::Tick, &at("12:05"));
    assert_eq!(
        set_pictures(&world.take()),
        vec![set_picture(&a(), &day("b.jpg"))]
    );
    let position = engine.state().slideshows.shared.light.picture.clone();
    assert_eq!(position, shown_at(day("b.jpg"), "12:05"));

    // A new round, drawn from the engine's generator.
    let play = Play {
        interval: Interval::new(5).unwrap(),
        shuffle: true,
    };
    let expected = slideshow::step(
        &position,
        &[day("a.jpg"), day("b.jpg"), day("c.jpg")],
        play,
        at("12:10").timestamp(),
        &mut TestRandom::new(&seeds),
    )
    .unwrap();
    let next = expected.current.clone().unwrap().item;
    assert_ne!(next, day("b.jpg"));
    engine.handle(Message::Tick, &at("12:10"));
    assert_eq!(set_pictures(&world.take()), vec![set_picture(&a(), &next)]);
    assert_eq!(engine.state().slideshows.shared.light.picture, expected);
    assert_eq!(world.state_on_disk().slideshows.shared.light.picture, expected);
}

#[test]
fn active_playback_setting_change_refreshes() {
    use yaw_core::engine::Message;

    type Edit = fn(&mut yaw_core::config::Background);
    let cases: [(&str, Edit, bool, Vec<Call>); 5] = [
        (
            "interval",
            |b| b.picture_slideshow.interval_minutes = Interval::new(10).unwrap(),
            false,
            vec![],
        ),
        (
            "fit",
            |b| b.picture_slideshow.fit = Fit::Tile,
            false,
            vec![
                Call::SetFit(Fit::Tile),
                Call::SetColor(SLIDE_FILL),
                set_picture(&a(), &day("a.jpg")),
            ],
        ),
        (
            "fill",
            |b| b.picture_slideshow.fill = C_NEW,
            false,
            vec![
                Call::SetFit(SLIDE_FIT),
                Call::SetColor(C_NEW),
                set_picture(&a(), &day("a.jpg")),
            ],
        ),
        ("shuffle", |b| b.picture_slideshow.shuffle = true, false, vec![]),
        (
            "subfolders",
            |b| b.picture_slideshow.include_subfolders = true,
            true,
            vec![],
        ),
    ];
    for (name, edit, subfolders, expected) in cases {
        let world = World::with(&slides());
        world
            .folder
            .put(&path(DAY), vec![day("a.jpg"), day("b.jpg"), day("sub/e.jpg")]);
        let mut engine = start!(world, at("12:00"));
        world.take();

        let mut background = slides_bg(DAY);
        edit(&mut background);
        let edited = set_bg(config(), Theme::Light, background);
        engine.handle(Message::Settings(edited), &at("12:02"));
        let calls = world.take();
        let scans: Vec<Call> = calls
            .iter()
            .filter(|call| call.op() == Op::Scan)
            .cloned()
            .collect();
        assert_eq!(scans, vec![scan(DAY, subfolders)], "{name}");
        assert_eq!(mutations(&calls), expected, "{name}");
        assert_eq!(
            engine.state().slideshows.shared.light.picture,
            shown_at(day("a.jpg"), "12:00"),
            "{name}"
        );

        // A check at the same time refreshes nothing more.
        engine.handle(Message::Tick, &at("12:02"));
        let calls = world.take();
        assert_eq!(count_op(&calls, Op::Scan), 0, "{name}");
        assert_eq!(mutations(&calls), Vec::<Call>::new(), "{name}");
    }
}

// ---------------------------------------------------------------------------------------------
// Problems
// ---------------------------------------------------------------------------------------------

#[test]
fn unchosen_sources_or_empty_colors_have_no_problem() {
    let mut no_picture = own_bg();
    no_picture.source = Source::Picture;
    no_picture.mode = Mode::Single;
    no_picture.picture.path = None;
    let mut no_folder = slides_bg(DAY);
    no_folder.picture_slideshow.folder = None;
    let no_colors = color_slides_bg(&[]);

    for background in [no_picture, no_folder, no_colors] {
        let world = World::with(&set_bg(config(), Theme::Light, background.clone()));
        let mut engine = start!(world, at("12:00"));
        let calls = world.calls();
        assert_eq!(count_op(&calls, Op::Check), 0, "{background:?}");
        assert_eq!(count_op(&calls, Op::Scan), 0, "{background:?}");
        assert_eq!(count_op(&calls, Op::Displays), 0, "{background:?}");
        assert_eq!(count_op(&calls, Op::Current), 0, "{background:?}");
        assert_eq!(mutations(&calls), Vec::<Call>::new(), "{background:?}");
        assert_eq!(themes(&calls), vec![Theme::Light], "{background:?}");
        assert_eq!(shown!(engine), Vec::<Problem>::new(), "{background:?}");
        assert_eq!(notified!(engine), Vec::<Problem>::new(), "{background:?}");
        assert_eq!(world.desktop(), original_desktop());
    }
}

#[test]
fn missing_folder_is_retried_and_clears() {
    use yaw_core::engine::Message;

    let world = World::with(&slides());
    world.folder.remove(&path(DAY));
    let mut engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(count(&calls, &scan(DAY, false)), 1);
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(notified!(engine), vec![Problem::FolderMissing(light())]);
    assert_eq!(engine.next_check(), at("12:01").timestamp());

    world.folder.put(&path(DAY), vec![day("a.jpg"), day("b.jpg")]);
    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_eq!(count(&calls, &scan(DAY, false)), 1);
    assert_eq!(mutations(&calls), slide_apply(day("a.jpg")));
    assert_eq!(shown!(engine), Vec::<Problem>::new());
}

#[test]
fn transient_scan_failure_notifies_at_third() {
    use yaw_core::engine::Message;

    let world = World::with(&slides());
    for _ in 0..3 {
        world.fail(Op::Scan, short());
    }
    let mut engine = start!(world, at("12:00"));
    assert_eq!(notified!(engine), Vec::<Problem>::new());
    engine.handle(Message::Tick, &at("12:01"));
    assert_eq!(notified!(engine), Vec::<Problem>::new());
    engine.handle(Message::Tick, &at("12:02"));
    assert_eq!(notified!(engine), vec![Problem::FolderUnreadable(light())]);
    let calls = world.take();
    assert_eq!(count_op(&calls, Op::Scan), 3);
    assert_eq!(mutations(&calls), Vec::<Call>::new());

    engine.handle(Message::Tick, &at("12:03"));
    let calls = world.take();
    assert_eq!(mutations(&calls), slide_apply(day("a.jpg")));
    assert_eq!(shown!(engine), Vec::<Problem>::new());
}

#[test]
fn empty_folder_notifies_once_per_appearance() {
    use yaw_core::engine::Message;

    let readme = vec![day("readme.txt")];
    let world = World::with(&slides());
    world.folder.put(&path(DAY), readme.clone());
    let mut engine = start!(world, at("12:00"));
    assert_eq!(notified!(engine), vec![Problem::FolderEmpty(light())]);

    // Three more empty scans: no new notification.
    for time in ["12:01", "12:02", "12:03"] {
        engine.handle(Message::Tick, &at(time));
        assert_eq!(notified!(engine), Vec::<Problem>::new(), "{time}");
    }
    let calls = world.take();
    assert_eq!(count_op(&calls, Op::Scan), 4);
    assert_eq!(mutations(&calls), Vec::<Call>::new());

    // Missing, then empty again: replacements, no notification.
    world.folder.remove(&path(DAY));
    engine.handle(Message::Tick, &at("12:04"));
    assert_eq!(shown!(engine), vec![Problem::FolderMissing(light())]);
    assert_eq!(notified!(engine), Vec::<Problem>::new());
    world.folder.put(&path(DAY), readme.clone());
    engine.handle(Message::Tick, &at("12:05"));
    assert_eq!(shown!(engine), vec![Problem::FolderEmpty(light())]);
    assert_eq!(notified!(engine), Vec::<Problem>::new());

    // A picture: the problem clears. Empty again at the next step: a new appearance.
    world.folder.put(&path(DAY), vec![day("a.jpg")]);
    engine.handle(Message::Tick, &at("12:06"));
    assert_eq!(world.desktop().pictures[&a()], Some(day("a.jpg")));
    assert_eq!(shown!(engine), Vec::<Problem>::new());
    world.folder.put(&path(DAY), readme);
    engine.handle(Message::Tick, &at("12:10"));
    assert_eq!(shown!(engine), Vec::<Problem>::new());
    engine.handle(Message::Tick, &at("12:11"));
    assert_eq!(notified!(engine), vec![Problem::FolderEmpty(light())]);
    assert_eq!(world.desktop().pictures[&a()], Some(day("a.jpg")));
}

#[test]
fn unsupported_headers_skip_to_usable_item() {
    for result in [
        Ok(PictureFormat::Other),
        Err(Failure::lasting(FailureCause::Unsupported)),
    ] {
        let world = World::with(&slides());
        world.set_check(&day("a.jpg"), result);
        let mut engine = start!(world, at("12:00"));
        let calls = world.take();
        assert_eq!(count_op(&calls, Op::Scan), 1, "{result:?}");
        assert_in_order(&calls, &[Call::Check(day("a.jpg")), Call::Check(day("b.jpg"))]);
        assert_eq!(mutations(&calls), slide_apply(day("b.jpg")), "{result:?}");
        assert_eq!(shown!(engine), vec![Problem::PicturesSkipped(light(), n(1))]);
        assert_eq!(notified!(engine), vec![Problem::PicturesSkipped(light(), n(1))]);
        assert_eq!(
            engine.state().slideshows.shared.light.picture,
            shown_at(day("b.jpg"), "12:00")
        );
    }
}

#[test]
fn all_bad_headers_terminate_with_folder_empty() {
    use yaw_core::engine::Message;

    let world = World::with(&slides());
    world.set_check(&day("a.jpg"), Ok(PictureFormat::Other));
    world.set_check(&day("b.jpg"), Ok(PictureFormat::Other));
    let mut engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_eq!(count_op(&calls, Op::Scan), 1);
    assert_eq!(count(&calls, &Call::Check(day("a.jpg"))), 1);
    assert_eq!(count(&calls, &Call::Check(day("b.jpg"))), 1);
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    let expected = sorted(vec![
        Problem::FolderEmpty(light()),
        Problem::PicturesSkipped(light(), n(2)),
    ]);
    assert_eq!(sorted(shown!(engine)), expected);
    assert_eq!(sorted(notified!(engine)), expected);

    engine.handle(Message::Tick, &at("12:01"));
    let calls = world.take();
    assert_eq!(count_op(&calls, Op::Check), 0);
    assert_eq!(mutations(&calls), Vec::<Call>::new());
    assert_eq!(sorted(shown!(engine)), expected);
    assert_eq!(notified!(engine), Vec::<Problem>::new());
}

#[test]
fn hdr_filter_matches_capability() {
    use yaw_core::engine::Message;

    let hdr = day("h.jxr");

    // Without HDR support the JPEG XR picture is left out and counted.
    let world = World::with(&slides());
    world.folder.put(&path(DAY), vec![day("a.jpg"), hdr.clone()]);
    let mut engine = start!(world, at("12:00"));
    assert_eq!(world.desktop().pictures[&a()], Some(day("a.jpg")));
    assert_eq!(shown!(engine), vec![Problem::HdrNeedsNewerWindows(light(), n(1))]);
    world.folder.put(&path(DAY), vec![day("a.jpg"), day("b.jpg")]);
    engine.handle(Message::Tick, &at("12:05"));
    assert_eq!(world.desktop().pictures[&a()], Some(day("b.jpg")));
    assert_eq!(shown!(engine), Vec::<Problem>::new());

    // With HDR support it is shown in turn.
    let mut world = World::with(&slides());
    world.hdr = true;
    world.folder.put(&path(DAY), vec![day("a.jpg"), hdr.clone()]);
    world.set_check(&hdr, Ok(PictureFormat::JpegXr));
    let mut engine = start!(world, at("12:00"));
    assert_eq!(shown!(engine), Vec::<Problem>::new());
    world.take();
    engine.handle(Message::Tick, &at("12:05"));
    let calls = world.take();
    assert_in_order(&calls, &[Call::Check(hdr.clone()), set_picture(&a(), &hdr)]);
    assert_eq!(shown!(engine), Vec::<Problem>::new());
}

#[test]
fn lasting_application_failure_skips_checked_picture() {
    use yaw_core::engine::Message;

    for cause in [FailureCause::Unsupported, FailureCause::AccessDenied] {
        let world = World::with(&slides());
        world.fail(Op::SetPicture, Failure::lasting(cause));
        let mut engine = start!(world, at("12:00"));
        let calls = world.take();
        assert_eq!(count_op(&calls, Op::Scan), 1, "{cause:?}");
        assert_eq!(
            set_pictures(&calls),
            vec![set_picture(&a(), &day("a.jpg")), set_picture(&a(), &day("b.jpg")),],
            "{cause:?}"
        );
        assert_in_order(
            &calls,
            &[
                Call::Check(day("a.jpg")),
                set_picture(&a(), &day("a.jpg")),
                Call::Check(day("b.jpg")),
                set_picture(&a(), &day("b.jpg")),
            ],
        );
        assert_eq!(world.desktop().pictures[&a()], Some(day("b.jpg")));
        assert_eq!(shown!(engine), vec![Problem::PicturesSkipped(light(), n(1))]);
        let state = world.state_on_disk();
        assert_eq!(state.own_background, Some(original_desktop()));
        assert_eq!(
            state.slideshows.shared.light.picture.current.unwrap().item,
            day("b.jpg")
        );

        // The refused picture stays out at the next steps.
        engine.handle(Message::Tick, &at("12:05"));
        engine.handle(Message::Tick, &at("12:10"));
        let calls = world.take();
        assert_eq!(count(&calls, &Call::Check(day("a.jpg"))), 0, "{cause:?}");
        assert_eq!(count(&calls, &set_picture(&a(), &day("a.jpg"))), 0, "{cause:?}");
        assert_eq!(shown!(engine), vec![Problem::PicturesSkipped(light(), n(1))]);
    }
}

#[test]
fn deleted_picture_after_probe_is_skipped() {
    let world = World::with(&slides());
    world.folder.set_exists(&day("a.jpg"), Some(false));
    world.fail(Op::SetPicture, Failure::lasting(FailureCause::NotFound));
    let mut engine = start!(world, at("12:00"));
    let calls = world.take();
    assert_in_order(
        &calls,
        &[
            Call::Check(day("a.jpg")),
            set_picture(&a(), &day("a.jpg")),
            Call::Exists(day("a.jpg")),
            set_picture(&a(), &day("b.jpg")),
        ],
    );
    assert_eq!(world.desktop().pictures[&a()], Some(day("b.jpg")));
    assert_eq!(shown!(engine), vec![Problem::PicturesSkipped(light(), n(1))]);
    assert_eq!(notified!(engine), vec![Problem::PicturesSkipped(light(), n(1))]);
}

#[test]
fn existing_picture_notfound_retries_platform() {
    use yaw_core::engine::Message;

    for exists_fails in [false, true] {
        let world = World::with(&slides());
        for _ in 0..3 {
            world.fail(Op::SetPicture, Failure::lasting(FailureCause::NotFound));
            if exists_fails {
                world.fail(Op::Exists, short());
            }
        }
        let mut engine = start!(world, at("12:00"));
        assert_eq!(notified!(engine), Vec::<Problem>::new(), "{exists_fails}");
        engine.handle(Message::Tick, &at("12:01"));
        assert_eq!(notified!(engine), Vec::<Problem>::new(), "{exists_fails}");
        engine.handle(Message::Tick, &at("12:02"));
        assert_eq!(
            notified!(engine),
            vec![Problem::WallpaperNotApplied(light())],
            "{exists_fails}"
        );
        let calls = world.take();
        assert_eq!(
            set_pictures(&calls),
            vec![set_picture(&a(), &day("a.jpg")); 3],
            "{exists_fails}"
        );
        assert_eq!(count(&calls, &Call::Exists(day("a.jpg"))), 3, "{exists_fails}");

        engine.handle(Message::Tick, &at("12:03"));
        let calls = world.take();
        assert_eq!(set_pictures(&calls), vec![set_picture(&a(), &day("a.jpg"))]);
        assert_eq!(world.desktop().pictures[&a()], Some(day("a.jpg")));
        assert_eq!(shown!(engine), Vec::<Problem>::new(), "{exists_fails}");
    }
}

#[test]
fn transient_apply_failure_retries_same_item() {
    use yaw_core::engine::Message;

    let world = World::with(&slides());
    for _ in 0..3 {
        world.fail(Op::SetPicture, short());
    }
    let mut engine = start!(world, at("12:00"));
    assert_eq!(notified!(engine), Vec::<Problem>::new());
    engine.handle(Message::Tick, &at("12:01"));
    assert_eq!(notified!(engine), Vec::<Problem>::new());
    engine.handle(Message::Tick, &at("12:02"));
    assert_eq!(notified!(engine), vec![Problem::WallpaperNotApplied(light())]);
    assert_eq!(shown!(engine), vec![Problem::WallpaperNotApplied(light())]);
    let calls = world.take();
    assert_eq!(set_pictures(&calls), vec![set_picture(&a(), &day("a.jpg")); 3]);
    assert_eq!(count_op(&calls, Op::Exists), 0);

    engine.handle(Message::Tick, &at("12:03"));
    let calls = world.take();
    assert_eq!(set_pictures(&calls), vec![set_picture(&a(), &day("a.jpg"))]);
    assert_eq!(shown!(engine), Vec::<Problem>::new());
    assert_eq!(notified!(engine), Vec::<Problem>::new());
}

#[test]
fn single_application_failure_has_picture_problem() {
    let cases = [
        (
            FailureCause::Unsupported,
            None,
            Problem::PictureNotApplied(light()),
        ),
        (
            FailureCause::AccessDenied,
            None,
            Problem::PictureNotApplied(light()),
        ),
        (
            FailureCause::NotFound,
            Some(false),
            Problem::PictureMissing(light()),
        ),
    ];
    for (cause, exists, problem) in cases {
        let world = World::with(&set_bg(config(), Theme::Light, picture_bg(P)));
        world.folder.set_exists(&path(P), exists);
        world.fail(Op::SetPicture, Failure::lasting(cause));
        let mut engine = start!(world, at("12:00"));
        let calls = world.take();
        assert_eq!(
            mutations(&calls),
            vec![
                Call::SetFit(PIC_FIT),
                Call::SetColor(PIC_FILL),
                set_picture(&a(), &path(P)),
            ],
            "{cause:?}"
        );
        assert_eq!(shown!(engine), vec![problem.clone()], "{cause:?}");
        assert_eq!(notified!(engine), vec![problem], "{cause:?}");
    }
}

#[test]
fn exclusions_end_with_membership_or_selection() {
    use yaw_core::engine::Message;

    // The skipped picture leaves the folder: forgotten; back and readable: shown in turn.
    let world = World::with(&slides());
    world.set_check(&day("a.jpg"), Ok(PictureFormat::Other));
    let mut engine = start!(world, at("12:00"));
    assert_eq!(shown!(engine), vec![Problem::PicturesSkipped(light(), n(1))]);
    world.folder.put(&path(DAY), vec![day("b.jpg")]);
    engine.handle(Message::Tick, &at("12:05"));
    assert_eq!(shown!(engine), Vec::<Problem>::new());
    world.folder.put(&path(DAY), vec![day("a.jpg"), day("b.jpg")]);
    world.set_check(&day("a.jpg"), Ok(PictureFormat::Jpeg));
    world.take();
    engine.handle(Message::Tick, &at("12:10"));
    let calls = world.take();
    assert_in_order(
        &calls,
        &[Call::Check(day("a.jpg")), set_picture(&a(), &day("a.jpg"))],
    );
    assert_eq!(world.desktop().pictures[&a()], Some(day("a.jpg")));

    // A selection change forgets the skipped pictures too.
    let world = World::with(&slides());
    world.set_check(&day("a.jpg"), Ok(PictureFormat::Other));
    let mut engine = start!(world, at("12:00"));
    assert_eq!(shown!(engine), vec![Problem::PicturesSkipped(light(), n(1))]);
    world.set_check(&day("a.jpg"), Ok(PictureFormat::Jpeg));
    let mut background = slides_bg(DAY);
    background.picture_slideshow.include_subfolders = true;
    engine.handle(
        Message::Settings(set_bg(config(), Theme::Light, background)),
        &at("12:01"),
    );
    assert_eq!(shown!(engine), Vec::<Problem>::new());
    world.take();
    engine.handle(Message::NextBackground, &at("12:02"));
    let calls = world.take();
    assert_in_order(
        &calls,
        &[Call::Check(day("a.jpg")), set_picture(&a(), &day("a.jpg"))],
    );
}

#[test]
fn transient_probe_does_not_save_failed_position() {
    use yaw_core::engine::Message;

    let world = World::with(&slides());
    let mut engine = start!(world, at("12:00"));
    let saved = shown_at(day("a.jpg"), "12:00");
    world.set_check(&day("b.jpg"), Err(Failure::short_lived(FailureCause::NotReady)));
    world.take();

    for time in ["12:05", "12:06"] {
        engine.handle(Message::Tick, &at(time));
        let calls = world.take();
        assert_eq!(count(&calls, &Call::Check(day("b.jpg"))), 1, "{time}");
        assert_eq!(mutations(&calls), Vec::<Call>::new(), "{time}");
        assert_eq!(engine.state().slideshows.shared.light.picture, saved, "{time}");
        assert_eq!(
            world.state_on_disk().slideshows.shared.light.picture,
            saved,
            "{time}"
        );
        assert_eq!(notified!(engine), Vec::<Problem>::new(), "{time}");
    }
    engine.handle(Message::Tick, &at("12:07"));
    assert_eq!(notified!(engine), vec![Problem::WallpaperNotApplied(light())]);
    world.take();

    world.set_check(&day("b.jpg"), Ok(PictureFormat::Jpeg));
    engine.handle(Message::Tick, &at("12:08"));
    let calls = world.take();
    assert_eq!(set_pictures(&calls), vec![set_picture(&a(), &day("b.jpg"))]);
    assert_eq!(
        engine.state().slideshows.shared.light.picture,
        shown_at(day("b.jpg"), "12:08")
    );
    assert_eq!(shown!(engine), Vec::<Problem>::new());
}

#[test]
fn skipped_current_moves_without_waiting() {
    use yaw_core::engine::Message;

    let world = World::with(&slides());
    let mut engine = start!(world, at("12:00"));
    world.take();

    // The current picture's header now fails, and a new display needs it.
    world.set_check(&day("a.jpg"), Ok(PictureFormat::Other));
    let mut screen: OwnBackground = world.desktop();
    screen.pictures.insert(b(), Some(path(U2)));
    world.set_desktop(screen);
    engine.handle(Message::DisplaysChanged, &at("12:01"));
    let calls = world.take();
    assert_eq!(count_op(&calls, Op::Scan), 1);
    assert_in_order(&calls, &[Call::Check(day("a.jpg")), Call::Check(day("b.jpg"))]);
    assert_eq!(
        set_pictures(&calls),
        vec![set_picture(&a(), &day("b.jpg")), set_picture(&b(), &day("b.jpg")),]
    );
    assert_eq!(
        engine.state().slideshows.shared.light.picture,
        shown_at(day("b.jpg"), "12:01")
    );
    assert_eq!(shown!(engine), vec![Problem::PicturesSkipped(light(), n(1))]);
    assert_eq!(world.desktop().pictures[&b()], Some(day("b.jpg")));
}
