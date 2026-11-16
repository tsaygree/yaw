#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(windows)]

//! The webview bridge (DESIGN.md §4.3, §4.6) on Tauri's mock runtime with YAW's real configuration,
//! app manifest and capability: the one `send` command replies with the snapshot after the command
//! and fails with `unavailable` once the engine has stopped; Tauri refuses malformed commands, other
//! windows, remote pages and every other command before they reach the engine; the `snapshot` event
//! goes only to the open settings window; one settings window at a time; navigation only to YAW's own
//! origin.
//!
//! The shell's names and Tauri's test API are imported inside each test (and inside the macros).
//! The engine runs on the core's fakes with the clock fixed at 12:00, so two snapshot reads differ
//! only in their revision: every hand-out gets the next one.
//! Paths and URLs are synthetic.

#[macro_use]
mod support;

use std::fmt::Debug;
use std::path::Path;
use std::sync::mpsc;

use support::*;
use tauri::ipc::{InvokeBody, InvokeResponseBody};
use tauri::{Listener, Manager};
use yaw_core::contract::{Command, Snapshot};

/// The test build's dev origin, which Tauri treats as local.
const LOCAL: &str = "http://localhost:1420/";
const REMOTE: &str = "https://example.com/";
const YAW: &str = "C:/Synthetic/Yaw";

const GET_SNAPSHOT: &str = r#"{"command":{"type":"getSnapshot"}}"#;

/// The mock app with YAW's handler and real configuration (needs nothing else in scope).
macro_rules! mock_app {
    () => {
        tauri::test::mock_builder()
            .invoke_handler(yaw_shell::bridge::handler())
            .build(tauri::generate_context!())
            .expect("the mock app builds")
    };
}

/// One IPC request from `$window` at `$url`: `$cmd` with the JSON body `$json`.
macro_rules! ipc {
    ($window:expr, $cmd:expr, $json:expr, $url:expr) => {{
        let request = tauri::webview::InvokeRequest {
            cmd: $cmd.to_string(),
            callback: tauri::ipc::CallbackFn(0),
            error: tauri::ipc::CallbackFn(1),
            url: $url.parse().expect("a URL"),
            body: body($json),
            headers: Default::default(),
            invoke_key: tauri::test::INVOKE_KEY.to_string(),
        };
        tauri::test::get_ipc_response($window, request)
    }};
}

/// Start the engine thread on fakes holding `colors_config()`, with the clock fixed at 12:00 (needs
/// `test_clock!()` and `test_source!()`); waits for the first report. The returned guard stops it
/// if the test fails before it does.
macro_rules! spawn_worker {
    () => {{
        let control = Control::fixed(at("12:00"));
        let (events, _log) = event_channel();
        let (reports_tx, reports) = report_channel::<yaw_shell::runner::Update>();
        let worker = yaw_shell::engine_thread::spawn(yaw_shell::engine_thread::Setup {
            make: probe_factory(&colors_config(), &events),
            capabilities: yaw_core::engine::Capabilities::default(),
            report: reporter(reports_tx, &control),
            clock: TestClock(control.clone()),
            events: starter!(SourceScript::default(), control, events),
            apartment: test_apartment(&events),
        })
        .expect("the engine thread starts");
        let worker = crate::support::OnDrop::new(worker, |worker: yaw_shell::engine_thread::EngineThread| {
            let _ = worker.stop();
        });
        reports.next_report();
        worker
    }};
}

/// A JSON request body.
fn body(json: &str) -> InvokeBody {
    InvokeResponseBody::from(json.to_string())
        .deserialize()
        .map(InvokeBody::Json)
        .expect("a JSON body")
}

/// The JSON text Tauri sends for a snapshot (replies and event payloads alike).
fn json_of(snapshot: &Snapshot) -> String {
    match tauri::ipc::IpcResponse::body(snapshot.clone()) {
        Ok(InvokeResponseBody::Json(text)) => text,
        _ => panic!("a snapshot serializes to JSON"),
    }
}

/// The JSON text of an accepted IPC reply.
fn ok_json(response: Result<InvokeResponseBody, impl Debug>) -> String {
    match response {
        Ok(InvokeResponseBody::Json(text)) => text,
        Ok(InvokeResponseBody::Raw(_)) => panic!("expected a JSON reply, got raw bytes"),
        Err(error) => panic!("expected a reply, got the error {error:?}"),
    }
}

#[test]
fn bridge_names_and_webview_folder() {
    use yaw_shell::bridge::{Bridge, SETTINGS, UNAVAILABLE};

    assert_eq!(SETTINGS, "settings");
    assert_eq!(UNAVAILABLE, "unavailable");
    assert_eq!(
        Bridge::new(Path::new(YAW)).webview_folder(),
        Path::new(YAW).join("WebView2")
    );
}

#[test]
fn only_yaws_own_pages_are_allowed() {
    use tauri::Url;
    use yaw_shell::bridge::is_own_page;

    let cases: [(bool, bool, &[&str]); 4] = [
        (
            false,
            true,
            &[
                "http://tauri.localhost/",
                "http://tauri.localhost/index.html",
                "http://tauri.localhost/index.html?a=1#b",
                "http://tauri.localhost:80/",
            ],
        ),
        (
            false,
            false,
            &[
                "https://tauri.localhost/",
                "http://tauri.localhost:8080/",
                "http://tauri.localhost.example/",
                "http://example.tauri.localhost/",
                "http://user@tauri.localhost/",
                "http://user:pw@tauri.localhost/",
                "http://tauri.localhost@example.com/",
                "http://localhost:1420/",
                "https://example.com/",
                "file:///C:/Synthetic/page.html",
                "data:text/html,hi",
                "about:blank",
            ],
        ),
        (
            true,
            true,
            &["http://localhost:1420/", "http://localhost:1420/index.html"],
        ),
        (
            true,
            false,
            &[
                "http://localhost:1421/",
                "http://localhost/",
                "http://127.0.0.1:1420/",
                "https://localhost:1420/",
                "ws://localhost:1420/",
                "http://tauri.localhost/",
                "http://user@localhost:1420/",
            ],
        ),
    ];
    for (dev, allowed, urls) in cases {
        for url in urls {
            let parsed = Url::parse(url).expect("a URL");
            assert_eq!(is_own_page(&parsed, dev), allowed, "{url} (dev build: {dev})");
        }
    }
}

#[test]
fn open_creates_one_settings_window() {
    use yaw_shell::bridge::{Bridge, is_open, open};

    let app = mock_app!();
    app.manage(Bridge::new(Path::new(YAW)));

    assert!(!is_open(app.handle()));
    open(app.handle()).expect("the settings window opens");
    assert!(is_open(app.handle()));
    open(app.handle()).expect("opening it again focuses it");
    let labels: Vec<String> = app.webview_windows().into_keys().collect();
    assert_eq!(labels, vec!["settings".to_string()], "one settings window");
}

#[test]
fn open_without_bridge_state_fails_without_panicking() {
    use yaw_shell::bridge::{is_open, open};

    let app = mock_app!();
    assert!(open(app.handle()).is_err());
    assert!(!is_open(app.handle()));
}

#[test]
fn report_sends_snapshots_to_the_open_window_only() {
    use yaw_core::engine::Capabilities;
    use yaw_shell::bridge::{Bridge, open, report};
    use yaw_shell::runner::{Runner, Update};

    let fakes = Fakes::with(&colors_config());
    let reports: Recorder<Update> = Recorder::new();
    let _runner = Runner::start(
        fakes.factory(),
        Capabilities::default(),
        reports.sink(),
        &at("12:00"),
    );
    let snapshot = last_snapshot!(reports);

    let app = mock_app!();
    app.manage(Bridge::new(Path::new(YAW)));
    let (tx, rx) = mpsc::channel::<String>();
    app.listen_any("snapshot", move |event| {
        let _ = tx.send(event.payload().to_string());
    });

    report(app.handle(), &Update::Snapshot(snapshot.clone()));
    assert!(rx.try_recv().is_err(), "nothing while no window is open");

    open(app.handle()).expect("the settings window opens");
    report(app.handle(), &Update::Stopped);
    assert!(rx.try_recv().is_err(), "nothing for Stopped");

    report(app.handle(), &Update::Snapshot(snapshot.clone()));
    let payloads: Vec<String> = rx.try_iter().collect();
    assert_eq!(payloads, vec![json_of(&snapshot)], "one snapshot event");
}

#[test]
fn send_from_the_settings_window_replies_with_the_snapshot() {
    test_clock!();
    test_source!();
    use yaw_shell::bridge::{Bridge, SETTINGS, open};

    let worker = spawn_worker!();
    let inbox = worker.get().inbox();
    let app = mock_app!();
    app.manage(worker.get().inbox());
    app.manage(Bridge::new(Path::new(YAW)));
    open(app.handle()).expect("the settings window opens");
    let settings = app.get_webview_window(SETTINGS).expect("the settings window");

    let reply = ok_json(ipc!(&settings, "send", GET_SNAPSHOT, LOCAL));
    let current = inbox.command(Command::GetSnapshot).expect("a snapshot");
    let (reply_payload, reply_revision) = revisioned(&reply);
    let (current_payload, current_revision) = split(&current);
    assert_eq!(reply_payload, current_payload);
    assert!(
        current_revision > reply_revision,
        "the later read is a later hand-out"
    );

    let switched = ok_json(ipc!(
        &settings,
        "send",
        r#"{"command":{"type":"switchNow","theme":"dark"}}"#,
        LOCAL
    ));
    let after = inbox.command(Command::GetSnapshot).expect("a snapshot");
    assert_eq!(after.status.theme, yaw_core::appearance::Theme::Dark);
    let (switched_payload, switched_revision) = revisioned(&switched);
    let (after_payload, after_revision) = split(&after);
    assert_eq!(switched_payload, after_payload);
    assert!(
        switched_revision > current_revision,
        "the command's reply is later"
    );
    assert!(
        after_revision > switched_revision,
        "the later read is a later hand-out"
    );
}

#[test]
fn the_capability_allows_nothing_else() {
    test_clock!();
    test_source!();
    use yaw_shell::bridge::{Bridge, SETTINGS, is_open, open};

    let worker = spawn_worker!();
    let inbox = worker.get().inbox();
    let app = mock_app!();
    app.manage(worker.get().inbox());
    app.manage(Bridge::new(Path::new(YAW)));
    open(app.handle()).expect("the settings window opens");
    let settings = app.get_webview_window(SETTINGS).expect("the settings window");
    let other = tauri::WebviewWindowBuilder::new(&app, "other", tauri::WebviewUrl::App("index.html".into()))
        .build()
        .expect("another window");
    let before = split(&inbox.command(Command::GetSnapshot).expect("a snapshot"));

    let refused = [
        (
            "send from another window",
            ipc!(&other, "send", GET_SNAPSHOT, LOCAL),
        ),
        (
            "send from a remote page",
            ipc!(&settings, "send", GET_SNAPSHOT, REMOTE),
        ),
        (
            "listen from a remote page",
            ipc!(
                &settings,
                "plugin:event|listen",
                r#"{"event":"snapshot","target":{"kind":"Any"},"handler":0}"#,
                REMOTE
            ),
        ),
        (
            "emit",
            ipc!(
                &settings,
                "plugin:event|emit",
                r#"{"event":"snapshot","payload":null}"#,
                LOCAL
            ),
        ),
        (
            "window close",
            ipc!(&settings, "plugin:window|close", "{}", LOCAL),
        ),
        ("an unknown command", ipc!(&settings, "open", "{}", LOCAL)),
    ];
    for (what, response) in refused {
        assert!(response.is_err(), "{what} is refused");
    }

    let allowed = [
        (
            "listen",
            ipc!(
                &settings,
                "plugin:event|listen",
                r#"{"event":"snapshot","target":{"kind":"Any"},"handler":0}"#,
                LOCAL
            ),
        ),
        (
            "unlisten",
            ipc!(
                &settings,
                "plugin:event|unlisten",
                r#"{"event":"snapshot","eventId":0}"#,
                LOCAL
            ),
        ),
    ];
    for (what, response) in allowed {
        assert!(
            response.is_ok(),
            "{what} is allowed: {:?}",
            response.as_ref().err()
        );
    }

    let after = split(&inbox.command(Command::GetSnapshot).expect("a snapshot"));
    assert_eq!(after.0, before.0, "nothing reached the engine");
    assert_eq!(
        after.1,
        before.1 + 1,
        "no hand-out between the two reads: nothing reached the engine"
    );
    assert!(is_open(app.handle()), "the settings window is still open");
}

#[test]
fn malformed_commands_never_reach_the_engine() {
    test_clock!();
    test_source!();
    use yaw_shell::bridge::{Bridge, SETTINGS, open};

    let worker = spawn_worker!();
    let inbox = worker.get().inbox();
    let app = mock_app!();
    app.manage(worker.get().inbox());
    app.manage(Bridge::new(Path::new(YAW)));
    open(app.handle()).expect("the settings window opens");
    let settings = app.get_webview_window(SETTINGS).expect("the settings window");
    let before = split(&inbox.command(Command::GetSnapshot).expect("a snapshot"));

    let bodies = [
        r#"{"command":{"type":"setSchedule","lightStart":"25:00","darkStart":"17:00"}}"#,
        r#"{"command":{"type":"setSchedule","lightStart":"7:00","darkStart":"17:00"}}"#,
        r#"{"command":{"type":"formatDisk"}}"#,
        r#"{"command":{"type":"pause"}}"#,
        "{}",
    ];
    for json in bodies {
        assert!(ipc!(&settings, "send", json, LOCAL).is_err(), "{json} is refused");
    }

    let after = split(&inbox.command(Command::GetSnapshot).expect("a snapshot"));
    assert_eq!(after.0, before.0, "nothing reached the engine");
    assert_eq!(
        after.1,
        before.1 + 1,
        "no hand-out between the two reads: nothing reached the engine"
    );
}

#[test]
fn send_is_unavailable_once_the_engine_stops() {
    test_clock!();
    test_source!();
    use yaw_shell::bridge::{Bridge, SETTINGS, UNAVAILABLE, open};

    let worker = spawn_worker!();
    let app = mock_app!();
    app.manage(worker.get().inbox());
    app.manage(Bridge::new(Path::new(YAW)));
    open(app.handle()).expect("the settings window opens");
    let settings = app.get_webview_window(SETTINGS).expect("the settings window");

    worker.take().stop().expect("stop joins the engine thread");
    match ipc!(&settings, "send", GET_SNAPSHOT, LOCAL) {
        Err(value) => assert_eq!(value.as_str(), Some(UNAVAILABLE)),
        Ok(_) => panic!("send replied after the engine stopped"),
    }
}
