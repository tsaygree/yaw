#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(windows)]

//! The order of the window's commands (DESIGN.md §4.3 Bridge): Tauri calls the invoke handler for
//! each IPC request synchronously, in arrival order, and the bridge queues the command in the
//! engine's inbox before the handler returns, so commands join the inbox in the order the window
//! sent them, and each reply is its own command's.
//!
//! The requests go through `Webview::on_message`, the way Tauri's IPC protocol hands them over,
//! without waiting for their replies. Mock runtime, YAW's real configuration and capability; the
//! engine runs on the core's fakes with the clock fixed at 12:00. Uses existing APIs only.

#[macro_use]
mod support;

use std::path::Path;
use std::sync::mpsc;

use support::*;
use tauri::Manager;
use tauri::ipc::{InvokeBody, InvokeResponse, InvokeResponseBody};
use yaw_core::config::TimeOfDay;
use yaw_core::contract::Command;
use yaw_core::engine::Message;

/// The test build's dev origin, which Tauri treats as local.
const LOCAL: &str = "http://localhost:1420/";
const YAW: &str = "C:/Synthetic/Yaw";

/// The mock app with YAW's handler and real configuration.
macro_rules! mock_app {
    () => {
        tauri::test::mock_builder()
            .invoke_handler(yaw_shell::bridge::handler())
            .build(tauri::generate_context!())
            .expect("the mock app builds")
    };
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

/// Hand one `send` request with `json` to the webview, as Tauri's IPC protocol does, without
/// waiting; the reply (JSON text, or the error's debug text) arrives on the returned channel.
macro_rules! post {
    ($webview:expr, $json:expr) => {{
        let request = tauri::webview::InvokeRequest {
            cmd: "send".to_string(),
            callback: tauri::ipc::CallbackFn(0),
            error: tauri::ipc::CallbackFn(1),
            url: LOCAL.parse().expect("a URL"),
            body: body($json),
            headers: Default::default(),
            invoke_key: tauri::test::INVOKE_KEY.to_string(),
        };
        let (tx, rx) = mpsc::channel::<Result<String, String>>();
        $webview.clone().on_message(
            request,
            Box::new(move |_webview, _cmd, response, _callback, _error| {
                let reply = match response {
                    InvokeResponse::Ok(InvokeResponseBody::Json(text)) => Ok(text),
                    other => Err(format!("{other:?}")),
                };
                let _ = tx.send(reply);
            }),
        );
        rx
    }};
}

/// A JSON request body.
fn body(json: &str) -> InvokeBody {
    InvokeResponseBody::from(json.to_string())
        .deserialize()
        .map(InvokeBody::Json)
        .expect("a JSON body")
}

/// A setSchedule command with this light start and Dark at 19:00.
fn set_schedule(light: &str) -> String {
    format!(r#"{{"command":{{"type":"setSchedule","lightStart":"{light}","darkStart":"19:00"}}}}"#)
}

/// Whether the reply's JSON shows this light start.
fn shows(reply: &str, light: &str) -> bool {
    reply.contains(&format!(r#""lightStart":"{light}""#))
}

#[test]
fn send_is_queued_at_handler_return_and_keeps_two_dependent_commands_in_order() {
    test_clock!();
    test_source!();
    use yaw_shell::bridge::{Bridge, SETTINGS, open};

    const ROUNDS: u8 = 30;
    let worker = spawn_worker!();
    let inbox = worker.get().inbox();
    let app = mock_app!();
    app.manage(worker.get().inbox());
    app.manage(Bridge::new(Path::new(YAW)));
    open(app.handle()).expect("the settings window opens");
    let settings = app.get_webview_window(SETTINGS).expect("the settings window");
    let webview: tauri::Webview<tauri::test::MockRuntime> = settings.as_ref().clone();

    // (i) Once the handler has returned, the command is in the inbox: a message sent right after it
    // is handled after it, so the message's value is final.
    let mut late = 0;
    for round in 0..ROUNDS {
        let reply = post!(webview, &set_schedule("06:00"));
        let mut direct = colors_config();
        direct.schedule.light_start = TimeOfDay::new(7, round).unwrap();
        assert!(inbox.send(Message::Settings(direct.clone())));
        let text = reply
            .recv_timeout(DEADLINE)
            .expect("the command is answered")
            .expect("the command succeeds");
        assert!(shows(&text, "06:00"), "round {round}: the reply is the command's");
        let now = inbox.command(Command::GetSnapshot).expect("a snapshot");
        if now.config.schedule.light_start != direct.schedule.light_start {
            late += 1;
        }
    }
    assert_eq!(
        late, 0,
        "QUEUED LATE: in {late} of {ROUNDS} rounds the bridge's command reached the engine after a message sent after the handler returned"
    );

    // (ii) Two dependent commands sent back to back, without waiting: the later one is final, and
    // each reply shows its own command.
    let first = post!(webview, &set_schedule("06:41"));
    let second = post!(webview, &set_schedule("06:42"));
    let first = first
        .recv_timeout(DEADLINE)
        .expect("the first command is answered")
        .expect("the first command succeeds");
    let second = second
        .recv_timeout(DEADLINE)
        .expect("the second command is answered")
        .expect("the second command succeeds");
    assert!(
        shows(&first, "06:41"),
        "the first reply is the first command's: {first}"
    );
    assert!(
        shows(&second, "06:42"),
        "the second reply is the second command's: {second}"
    );
    let (_, first_revision) = revisioned(&first);
    let (_, second_revision) = revisioned(&second);
    assert!(
        first_revision < second_revision,
        "the first command was answered first"
    );
    let last = inbox.command(Command::GetSnapshot).expect("a snapshot");
    assert_eq!(
        last.config.schedule.light_start,
        TimeOfDay::new(6, 42).unwrap(),
        "the later command is final"
    );
}
