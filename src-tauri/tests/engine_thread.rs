#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(windows)]

//! The engine thread (DESIGN.md §4.2): one worker that enters the COM apartment first, builds the
//! platform there, handles every input through one inbox, ticks on its own when the engine's next
//! check (at most a minute away) comes, resets the time-zone cache before a clock change is
//! handled, starts the system-event source after the first report and restarts it on its own
//! one-minute cadence, and stops and joins on request.
//!
//! The thread's API is imported inside each test (and inside the macros). The factory builds the
//! core's Rc fakes on the worker; the controller sees the worker only through channels: reports,
//! probe events and a controlled clock. Waits are bounded and only fail a test; nothing sleeps to
//! show that something does not happen. No real desktop, theme or system events are used.

#[macro_use]
mod support;

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::{self, ThreadId};
use std::time::Duration;

use jiff::SignedDuration;
use jiff::tz::{self, TimeZone};
use support::*;
use yaw_core::config::TimeOfDay;
use yaw_core::engine::Message;
use yaw_core::fakes::CallLog;

/// Start the engine thread with the test clock and event-source starter (needs `test_clock!()` and
/// `test_source!()`); the returned guard stops it if the test fails before it does.
macro_rules! spawn_worker {
    (make: $make:expr, report: $report:expr, control: $control:expr, script: $script:expr, events: $events:expr, apartment: $apartment:expr $(,)?) => {{
        let worker = yaw_shell::engine_thread::spawn(yaw_shell::engine_thread::Setup {
            make: $make,
            capabilities: yaw_core::engine::Capabilities::default(),
            report: $report,
            clock: TestClock($control.clone()),
            events: starter!($script, $control, $events),
            apartment: $apartment,
        })
        .expect("the engine thread starts");
        crate::support::OnDrop::new(worker, |worker: yaw_shell::engine_thread::EngineThread| {
            let _ = worker.stop();
        })
    }};
}

/// Send `count` Ticks at once (so the inbox stays ready), then take their `count` reports; returns the
/// clock reads at the last report.
macro_rules! drive {
    ($inbox:expr, $reports:expr, $count:expr) => {{
        for _ in 0..$count {
            assert!(
                $inbox.send(yaw_core::engine::Message::Tick),
                "the inbox accepts input"
            );
        }
        let mut reads = 0;
        for _ in 0..$count {
            reads = $reports.next_report().1;
        }
        reads
    }};
}

fn secs(seconds: i64) -> SignedDuration {
    SignedDuration::from_secs(seconds)
}

fn is_attempt_at(event: &Event, instant: jiff::Timestamp) -> bool {
    matches!(event, Event::Attempt { at, .. } if *at == instant)
}

/// The final disposal on the worker: the held source (if any), then the platform, then the apartment.
fn assert_disposed_in_order(events: &[Event], worker: ThreadId, held_source: bool) {
    let last = |wanted: Event| {
        events
            .iter()
            .rposition(|event| *event == wanted)
            .unwrap_or_else(|| panic!("missing {wanted:?}"))
    };
    let apartment = last(Event::ApartmentReleased(worker));
    let platform = last(Event::PlatformDropped(worker));
    assert!(
        platform < apartment,
        "the platform is dropped before the apartment is released"
    );
    if held_source {
        let source = last(Event::SourceDropped(worker));
        assert!(source < platform, "the event source is dropped first");
    }
    for event in events {
        if let Event::Built(thread)
        | Event::PlatformDropped(thread)
        | Event::ApartmentReleased(thread)
        | Event::SourceDropped(thread) = event
        {
            assert_eq!(*thread, worker, "{event:?} happens on the engine thread");
        }
    }
}

/// The calling thread's COM apartment: (APTTYPE, APTTYPEQUALIFIER), or None without COM.
fn apartment() -> Option<(i32, i32)> {
    use windows::Win32::System::Com::{APTTYPE, APTTYPEQUALIFIER, CoGetApartmentType};
    let mut kind = APTTYPE::default();
    let mut qualifier = APTTYPEQUALIFIER::default();
    // SAFETY: both pointers point to live locals for the duration of the call.
    unsafe { CoGetApartmentType(&mut kind, &mut qualifier) }.ok()?;
    Some((kind.0, qualifier.0))
}

#[test]
fn wait_time_clamps_past_subsecond_and_far_deadlines() {
    use jiff::Timestamp;
    use yaw_shell::engine_thread::{SAFETY_CHECK, wait_time};

    assert_eq!(SAFETY_CHECK, Duration::from_secs(60));
    let now = at("12:00").timestamp();
    let plus = |duration: SignedDuration| now.checked_add(duration).unwrap();
    let cases = [
        ("past", plus(secs(-1)), now, Duration::ZERO),
        ("equal", now, now, Duration::ZERO),
        (
            "one nanosecond",
            plus(SignedDuration::from_nanos(1)),
            now,
            Duration::from_nanos(1),
        ),
        (
            "250 ms",
            plus(SignedDuration::from_millis(250)),
            now,
            Duration::from_millis(250),
        ),
        ("59 s", plus(secs(59)), now, Duration::from_secs(59)),
        ("60 s", plus(secs(60)), now, SAFETY_CHECK),
        ("61 s", plus(secs(61)), now, SAFETY_CHECK),
        ("MIN to MAX", Timestamp::MAX, Timestamp::MIN, SAFETY_CHECK),
        ("far future", Timestamp::MAX, now, SAFETY_CHECK),
        ("MAX to MAX", Timestamp::MAX, Timestamp::MAX, Duration::ZERO),
        ("MAX to MIN", Timestamp::MIN, Timestamp::MAX, Duration::ZERO),
    ];
    for (what, next, now, expected) in cases {
        assert_eq!(wait_time(next, now), expected, "{what}");
    }
}

#[test]
fn inbox_dispatches_and_stop_joins() {
    test_clock!();
    test_source!();
    use yaw_shell::runner::Update;

    let control = Control::fixed(at("12:00"));
    let (events, mut log) = event_channel();
    let (reports_tx, reports) = report_channel::<Update>();
    let worker = spawn_worker!(
        make: probe_factory(&colors_config(), &events),
        report: reporter(reports_tx, &control),
        control: control,
        script: SourceScript::default(),
        events: events,
        apartment: test_apartment(&events),
    );

    let (first, _) = reports.next_report();
    assert_eq!(snapshot!(&first).config, colors_config());
    assert!(worker.get().is_running());
    let worker_id = log.worker();
    assert_ne!(
        worker_id,
        thread::current().id(),
        "the engine runs on its own thread"
    );

    // Two clones of the inbox feed the same stream, in the order they send.
    let inbox = worker.get().inbox();
    let other = inbox.clone();
    assert!(inbox.send(Message::Settings(colors_config_with(C_NEW))));
    assert!(other.send(Message::Settings(colors_config_with(C_OTHER))));
    let (second, _) = reports.next_report();
    assert_eq!(snapshot!(&second).config, colors_config_with(C_NEW));
    let (third, _) = reports.next_report();
    assert_eq!(snapshot!(&third).config, colors_config_with(C_OTHER));
    log.wait("the last color", |event| *event == Event::Color(C_OTHER));
    let colors: Vec<Event> = log
        .seen()
        .into_iter()
        .filter(|event| matches!(event, Event::Color(_)))
        .collect();
    assert_eq!(
        colors,
        vec![Event::Color(C_LIGHT), Event::Color(C_NEW), Event::Color(C_OTHER)]
    );

    worker.take().stop().expect("stop joins the engine thread");
    assert!(!inbox.send(Message::Tick), "nothing receives after stop");
    assert!(!other.send(Message::Tick));
    assert_disposed_in_order(&log.seen(), worker_id, true);
}

#[test]
fn timer_tick_loads_hand_edit_without_inbox_input() {
    test_clock!();
    test_source!();
    use yaw_shell::runner::Update;
    use yaw_shell::store::FileStore;

    let dir = TempDir::new();
    let folder = dir.join("Yaw");
    std::fs::create_dir_all(&folder).unwrap();
    let target = folder.join("config.json");
    std::fs::write(&target, config_bytes(&colors_config())).unwrap();
    std::fs::write(
        folder.join("state.json"),
        state_bytes(&yaw_core::state::State::default()),
    )
    .unwrap();

    // Every clock read is 61 s after the previous one (a few times, then it holds), so each wait is
    // zero and the thread ticks on its own.
    let control = Control::stepping(at("12:00"), 61, 4);
    let (events, mut log) = event_channel();
    let (reports_tx, reports) = report_channel::<Update>();
    let (gate, gate_rx) = mpsc::channel::<()>();
    let make = {
        let (folder, events) = (folder.clone(), events.clone());
        move || {
            let _ = events.send(Event::Built(thread::current().id()));
            probe_platform(&CallLog::new(), FileStore::new(folder.clone()), &events)
        }
    };
    let worker = spawn_worker!(
        make: make,
        report: gated_reporter(reports_tx, &control, gate_rx),
        control: control,
        script: SourceScript::default(),
        events: events,
        apartment: test_apartment(&events),
    );

    // While the first report waits, the user edits config.json by hand.
    let (first, _) = reports.next_report();
    assert_eq!(snapshot!(&first).config, colors_config());
    let edited = colors_config_with(C_NEW);
    let stored = mtime(&target);
    std::fs::write(&target, config_bytes(&edited)).unwrap();
    set_mtime(
        &target,
        stored.checked_sub(SignedDuration::from_hours(1)).unwrap(),
    );
    gate.send(()).unwrap();

    // No input is sent: only the thread's own Tick can load the edit.
    let mut loaded = false;
    for _ in 0..20 {
        let (update, _) = reports.next_report();
        if snapshot!(&update).config == edited {
            loaded = true;
            break;
        }
    }
    assert!(loaded, "a timer tick loads the edited config.json");
    log.wait("the edited color on the desktop", |event| {
        *event == Event::Color(C_NEW)
    });

    let worker_id = log.worker();
    worker.take().stop().expect("stop joins the engine thread");
    assert_disposed_in_order(&log.seen(), worker_id, true);
}

#[test]
fn production_apartment_precedes_factory_and_outlives_objects() {
    test_clock!();
    test_source!();
    use windows::Win32::System::Com::{APTTYPE_MTA, APTTYPEQUALIFIER_NONE};
    use yaw_shell::engine_thread::ComApartment;
    use yaw_shell::runner::Update;

    let control = Control::fixed(at("12:00"));
    let (events, mut log) = event_channel();
    let (reports_tx, reports) = report_channel::<Update>();
    let make = {
        let events = events.clone();
        let config = colors_config();
        move || {
            let thread = thread::current().id();
            let (kind, qualifier) = apartment().unwrap_or((-1, -1));
            let _ = events.send(Event::Built(thread));
            let _ = events.send(Event::Apartment {
                thread,
                kind,
                qualifier,
            });
            let log = CallLog::new();
            let (mut platform, random) = probe_platform(&log, fake_store(&log, &config), &events);
            let at_drop = events.clone();
            platform.wallpaper.on_drop = Some(Box::new(move || {
                let (kind, qualifier) = apartment().unwrap_or((-1, -1));
                let _ = at_drop.send(Event::ApartmentAtDrop {
                    thread: thread::current().id(),
                    kind,
                    qualifier,
                });
            }));
            (platform, random)
        }
    };
    let worker = spawn_worker!(
        make: make,
        report: reporter(reports_tx, &control),
        control: control,
        script: SourceScript::default(),
        events: events,
        apartment: ComApartment::enter,
    );
    reports.next_report();
    let worker_id = log.worker();
    assert_ne!(worker_id, thread::current().id());
    worker.take().stop().expect("stop joins the engine thread");

    let seen = log.seen();
    let explicit_mta = |thread: ThreadId| {
        vec![
            Event::Apartment {
                thread,
                kind: APTTYPE_MTA.0,
                qualifier: APTTYPEQUALIFIER_NONE.0,
            },
            Event::ApartmentAtDrop {
                thread,
                kind: APTTYPE_MTA.0,
                qualifier: APTTYPEQUALIFIER_NONE.0,
            },
        ]
    };
    let apartments: Vec<Event> = seen
        .iter()
        .filter(|event| matches!(event, Event::Apartment { .. } | Event::ApartmentAtDrop { .. }))
        .cloned()
        .collect();
    assert_eq!(
        apartments,
        explicit_mta(worker_id),
        "the factory and the platform's drop both run in the worker's own multithreaded apartment"
    );
    assert!(seen.contains(&Event::PlatformDropped(worker_id)));
}

#[test]
fn failed_apartment_returns_error_without_starting_anything() {
    test_clock!();
    test_source!();
    use yaw_shell::engine_thread::{Setup, spawn};
    use yaw_shell::runner::Update;

    let control = Control::fixed(at("12:00"));
    let (events, mut log) = event_channel();
    let made = Arc::new(AtomicU32::new(0));
    let reported = Arc::new(AtomicU32::new(0));
    let setup = Setup {
        make: {
            let made = made.clone();
            move || -> (ProbePlatform<yaw_core::fakes::FakeStore>, TestRandom) {
                made.fetch_add(1, Ordering::SeqCst);
                panic!("the factory must not run without an apartment");
            }
        },
        capabilities: yaw_core::engine::Capabilities::default(),
        report: {
            let reported = reported.clone();
            move |_: Update| {
                reported.fetch_add(1, Ordering::SeqCst);
            }
        },
        clock: TestClock(control.clone()),
        events: starter!(SourceScript::default(), control, events),
        apartment: || -> std::io::Result<ApartmentGuard> {
            Err(std::io::Error::other("synthetic apartment failure"))
        },
    };

    // spawn runs on a helper thread, so a hang fails the test instead of blocking it.
    let (done, result) = mpsc::channel();
    thread::spawn(move || {
        let _ = done.send(spawn(setup));
    });
    match result.recv_timeout(DEADLINE).expect("spawn returns") {
        Ok(worker) => {
            let _ = worker.stop();
            panic!("spawn succeeded without an apartment");
        }
        Err(error) => assert_eq!(error.kind(), std::io::ErrorKind::Other),
    }

    assert_eq!(made.load(Ordering::SeqCst), 0, "no factory call");
    assert_eq!(reported.load(Ordering::SeqCst), 0, "no report");
    assert_eq!(control.reads(), 0, "no clock read");
    assert_eq!(control.zone_changes(), 0);
    assert_eq!(
        log.count(|event| matches!(event, Event::Attempt { .. })),
        0,
        "no event source"
    );
    assert_eq!(log.count(|event| matches!(event, Event::Built(_))), 0);
}

#[test]
fn clock_changed_resets_zone_before_message_time() {
    test_clock!();
    test_source!();
    use yaw_shell::runner::Update;

    // After zone_changed the same instants read two hours ahead.
    let control = Control::fixed(at("12:00")).zone_on_change(TimeZone::fixed(tz::offset(2)));
    let (events, mut log) = event_channel();
    let (reports_tx, reports) = report_channel::<Update>();
    let worker = spawn_worker!(
        make: probe_factory(&colors_config(), &events),
        report: reporter(reports_tx, &control),
        control: control,
        script: SourceScript::default(),
        events: events,
        apartment: test_apartment(&events),
    );
    let (first, _) = reports.next_report();
    assert_eq!(snapshot!(&first).time, TimeOfDay::new(12, 0).unwrap());

    assert!(worker.get().inbox().send(Message::ClockChanged));
    let (changed, _) = reports.next_report();
    assert_eq!(
        snapshot!(&changed).time,
        TimeOfDay::new(14, 0).unwrap(),
        "the clock change is handled at the new local time"
    );

    let worker_id = log.worker();
    let clock = control.events();
    let reset = clock
        .iter()
        .position(|event| matches!(event, ClockEvent::ZoneChanged { .. }))
        .expect("the zone cache is reset");
    assert!(
        clock[reset..]
            .iter()
            .any(|event| matches!(event, ClockEvent::Now { at, .. } if at.offset() == tz::offset(2))),
        "the time is read after the reset"
    );
    for event in &clock {
        let thread = match event {
            ClockEvent::Now { thread, .. } | ClockEvent::ZoneChanged { thread } => *thread,
        };
        assert_eq!(thread, worker_id, "the clock is used on the engine thread");
    }
    worker.take().stop().expect("stop joins the engine thread");
}

#[test]
fn event_start_follows_first_report_and_sink_only_enqueues() {
    test_clock!();
    test_source!();
    use yaw_shell::runner::Update;

    let control = Control::fixed(at("12:00"));
    let (events, mut log) = event_channel();
    let (reports_tx, reports) = report_channel::<Update>();
    let healthy = flag(true);
    let script = SourceScript::new(vec![
        SourcePlan::run(&healthy).sending(Message::Settings(colors_config_with(C_NEW))),
    ]);
    let worker = spawn_worker!(
        make: probe_factory(&colors_config(), &events),
        report: reporter(reports_tx, &control),
        control: control,
        script: script,
        events: events,
        apartment: test_apartment(&events),
    );
    let inbox = worker.get().inbox();

    let (first, _) = reports.next_report();
    assert_eq!(snapshot!(&first).config, colors_config());
    log.wait("the starter's return", |event| {
        matches!(event, Event::StartEnd { .. })
    });
    let start: Vec<Event> = log
        .seen()
        .into_iter()
        .filter(|event| {
            matches!(
                event,
                Event::Attempt { .. } | Event::Enqueued(_) | Event::StartEnd { .. }
            )
        })
        .collect();
    assert_eq!(
        start,
        vec![
            Event::Attempt {
                at: at("12:00").timestamp(),
                reports: 1
            },
            Event::Enqueued(true),
            Event::StartEnd { reports: 1 },
        ],
        "the source starts after the first report, and its message is not handled inside the start"
    );
    let (second, _) = reports.next_report();
    assert_eq!(
        snapshot!(&second).config,
        colors_config_with(C_NEW),
        "the queued message is handled next"
    );

    drive!(inbox, reports, 2);
    drive!(inbox, reports, 1);
    assert_eq!(
        log.attempts(),
        vec![at("12:00").timestamp()],
        "a healthy source is kept"
    );

    let worker_id = log.worker();
    worker.take().stop().expect("stop joins the engine thread");
    assert_disposed_in_order(&log.seen(), worker_id, true);
}

#[test]
fn failed_source_retries_with_busy_inbox_at_deadline() {
    test_clock!();
    test_source!();
    use yaw_shell::runner::Update;

    let t0 = at("12:00");
    let control = Control::fixed(t0.clone());
    let (events, mut log) = event_channel();
    let (reports_tx, reports) = report_channel::<Update>();
    let healthy = flag(true);
    let script = SourceScript::new(vec![SourcePlan::fail(), SourcePlan::run(&healthy)]);
    let worker = spawn_worker!(
        make: probe_factory(&colors_config(), &events),
        report: reporter(reports_tx, &control),
        control: control,
        script: script,
        events: events,
        apartment: test_apartment(&events),
    );
    let inbox = worker.get().inbox();
    reports.next_report();
    log.wait("the first start", |event| is_attempt_at(event, t0.timestamp()));

    // 30 s later inputs keep the thread busy; the retry is due only 60 s after the failed start.
    control.set(plus_secs(&t0, 30));
    drive!(inbox, reports, 2);
    let reads = drive!(inbox, reports, 1);
    assert_eq!(
        log.attempts(),
        vec![t0.timestamp()],
        "inputs do not start the source early"
    );

    // 61 s: the next input's check retries, with no idle timeout involved.
    control.wait_reads_above(reads);
    let retry = plus_secs(&t0, 61).timestamp();
    control.set(plus_secs(&t0, 61));
    drive!(inbox, reports, 1);
    log.wait("the retry", |event| is_attempt_at(event, retry));
    drive!(inbox, reports, 1);
    assert_eq!(
        log.attempts(),
        vec![t0.timestamp(), retry],
        "inputs did not move the deadline"
    );

    let worker_id = log.worker();
    worker.take().stop().expect("stop joins the engine thread");
    assert_disposed_in_order(&log.seen(), worker_id, true);
}

#[test]
fn ended_source_drops_on_worker_and_restarts_at_deadline() {
    test_clock!();
    test_source!();
    use yaw_shell::runner::Update;

    let t0 = at("12:00");
    let control = Control::fixed(t0.clone());
    let (events, mut log) = event_channel();
    let (reports_tx, reports) = report_channel::<Update>();
    let (first, second) = (flag(true), flag(true));
    let script = SourceScript::new(vec![
        SourcePlan::run(&first),
        SourcePlan::run(&second).sending(Message::Locked),
    ]);
    let worker = spawn_worker!(
        make: probe_factory(&colors_config(), &events),
        report: reporter(reports_tx, &control),
        control: control,
        script: script,
        events: events,
        apartment: test_apartment(&events),
    );
    let inbox = worker.get().inbox();
    reports.next_report();
    log.wait("the first start", |event| is_attempt_at(event, t0.timestamp()));
    let worker_id = log.worker();

    // The source's own worker ends; the next checks drop it, but the restart waits for the cadence.
    control.set(plus_secs(&t0, 30));
    first.store(false, Ordering::SeqCst);
    drive!(inbox, reports, 2);
    let dropped = log.wait("the ended source's drop", |event| {
        matches!(event, Event::SourceDropped(_))
    });
    assert_eq!(
        dropped,
        Event::SourceDropped(worker_id),
        "dropped on the engine thread"
    );
    let reads = drive!(inbox, reports, 1);
    assert_eq!(log.attempts(), vec![t0.timestamp()]);

    control.wait_reads_above(reads);
    let restart = plus_secs(&t0, 61).timestamp();
    control.set(plus_secs(&t0, 61));
    drive!(inbox, reports, 1);
    log.wait("the restart", |event| is_attempt_at(event, restart));
    log.wait("the new source's initial lock state", |event| {
        *event == Event::Enqueued(true)
    });
    // That message reaches the runner like any input: one more report with no input sent.
    reports.next_report();

    drive!(inbox, reports, 2);
    drive!(inbox, reports, 1);
    assert_eq!(log.attempts(), vec![t0.timestamp(), restart], "one restart");

    worker.take().stop().expect("stop joins the engine thread");
    let seen = log.seen();
    assert_eq!(
        seen.iter()
            .filter(|event| **event == Event::SourceDropped(worker_id))
            .count(),
        2,
        "both sources are dropped on the engine thread"
    );
    assert_disposed_in_order(&seen, worker_id, true);
}

#[test]
fn source_retry_handles_clock_rollback() {
    test_clock!();
    test_source!();
    use yaw_shell::runner::Update;

    let t0 = at("12:00");
    let control = Control::fixed(t0.clone());
    let (events, mut log) = event_channel();
    let (reports_tx, reports) = report_channel::<Update>();
    let script = SourceScript::new(vec![SourcePlan::fail(), SourcePlan::fail()]);
    let worker = spawn_worker!(
        make: probe_factory(&colors_config(), &events),
        report: reporter(reports_tx, &control),
        control: control,
        script: script,
        events: events,
        apartment: test_apartment(&events),
    );
    let inbox = worker.get().inbox();
    reports.next_report();
    log.wait("the first start", |event| is_attempt_at(event, t0.timestamp()));

    // The clock goes back two minutes, before the last attempt: the next check retries once.
    let back = plus_secs(&t0, -120);
    control.set(back.clone());
    drive!(inbox, reports, 1);
    log.wait("the retry after the rollback", |event| {
        is_attempt_at(event, back.timestamp())
    });
    drive!(inbox, reports, 2);
    drive!(inbox, reports, 1);
    assert_eq!(
        log.attempts(),
        vec![t0.timestamp(), back.timestamp()],
        "no restart storm at the rolled-back time"
    );

    let worker_id = log.worker();
    worker.take().stop().expect("stop joins the engine thread");
    assert_disposed_in_order(&log.seen(), worker_id, false);
}

#[test]
fn immediately_ended_source_is_rate_limited() {
    test_clock!();
    test_source!();
    use yaw_shell::runner::Update;

    let t0 = at("12:00");
    let control = Control::fixed(t0.clone());
    let (events, mut log) = event_channel();
    let (reports_tx, reports) = report_channel::<Update>();
    // Each start sends its initial lock state and returns a source that has already ended.
    let script = SourceScript::new(vec![
        SourcePlan::run(&flag(false)).sending(Message::Locked),
        SourcePlan::run(&flag(false)).sending(Message::Locked),
    ]);
    let worker = spawn_worker!(
        make: probe_factory(&colors_config(), &events),
        report: reporter(reports_tx, &control),
        control: control,
        script: script,
        events: events,
        apartment: test_apartment(&events),
    );
    let inbox = worker.get().inbox();
    reports.next_report();
    log.wait("the first start", |event| is_attempt_at(event, t0.timestamp()));
    reports.next_report();
    log.wait("the ended source's drop", |event| {
        matches!(event, Event::SourceDropped(_))
    });
    drive!(inbox, reports, 2);
    let reads = drive!(inbox, reports, 1);
    assert_eq!(
        log.attempts(),
        vec![t0.timestamp()],
        "its own message does not restart it at once"
    );

    control.wait_reads_above(reads);
    let retry = plus_secs(&t0, 61).timestamp();
    control.set(plus_secs(&t0, 61));
    drive!(inbox, reports, 1);
    log.wait("the next start", |event| is_attempt_at(event, retry));
    reports.next_report();
    drive!(inbox, reports, 2);
    drive!(inbox, reports, 1);
    assert_eq!(
        log.attempts(),
        vec![t0.timestamp(), retry],
        "exactly one more start"
    );

    let worker_id = log.worker();
    worker.take().stop().expect("stop joins the engine thread");
    let seen = log.seen();
    assert_eq!(
        seen.iter()
            .filter(|event| **event == Event::SourceDropped(worker_id))
            .count(),
        2
    );
    assert_disposed_in_order(&seen, worker_id, false);
}

#[test]
fn stopped_runner_ends_thread_and_disconnects_inbox() {
    test_clock!();
    test_source!();
    use yaw_shell::runner::Update;

    let control = Control::fixed(at("12:00"));
    let (events, mut log) = event_channel();
    let (reports_tx, reports) = report_channel::<Update>();
    let made = Arc::new(AtomicU32::new(0));
    let make = {
        let made = made.clone();
        move || -> (ProbePlatform<yaw_core::fakes::FakeStore>, TestRandom) {
            made.fetch_add(1, Ordering::SeqCst);
            panic!("injected factory panic");
        }
    };
    let worker = spawn_worker!(
        make: make,
        report: reporter(reports_tx, &control),
        control: control,
        script: SourceScript::default(),
        events: events,
        apartment: test_apartment(&events),
    );
    let inbox = worker.get().inbox();

    let (update, _) = reports.next_report();
    assert!(is_stopped_update!(&update), "three failed builds stop the runner");
    worker.take().stop().expect("stop joins the ended engine thread");

    assert!(!inbox.send(Message::Tick), "the inbox is disconnected");
    assert_eq!(made.load(Ordering::SeqCst), 3);
    assert!(reports.queued().is_empty(), "nothing is reported after Stopped");
    assert_eq!(
        log.count(|event| matches!(event, Event::Attempt { .. })),
        0,
        "no event source is started for a stopped runner"
    );
}

#[test]
fn failed_source_retries_on_timer_without_input() {
    test_clock!();
    test_source!();
    use yaw_shell::runner::Update;

    // Every clock read is 61 s after the previous one (a few times), so every deadline is due at once.
    let control = Control::stepping(at("12:00"), 61, 6);
    let (events, mut log) = event_channel();
    let (reports_tx, reports) = report_channel::<Update>();
    let healthy = flag(true);
    let script = SourceScript::new(vec![SourcePlan::fail(), SourcePlan::run(&healthy)]);
    let worker = spawn_worker!(
        make: probe_factory(&colors_config(), &events),
        report: reporter(reports_tx, &control),
        control: control,
        script: script,
        events: events,
        apartment: test_apartment(&events),
    );
    reports.next_report();

    let attempt = |event: &Event| matches!(event, Event::Attempt { .. });
    let Event::Attempt { at: first, .. } = log.wait("the failed start", attempt) else {
        panic!("not an attempt");
    };
    let Event::Attempt { at: second, .. } = log.wait("the retry on the timer", attempt) else {
        panic!("not an attempt");
    };
    assert!(
        second.duration_since(first) >= SignedDuration::from_secs(60),
        "the retry waits a minute of clock time"
    );

    let worker_id = log.worker();
    worker.take().stop().expect("stop joins the engine thread");
    assert_eq!(log.attempts(), vec![first, second], "the healthy source is kept");
    assert_disposed_in_order(&log.seen(), worker_id, true);
}
