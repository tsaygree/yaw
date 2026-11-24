//! The webview bridge (DESIGN.md §4.3, §4.6): the one `send` command, the `snapshot` event, and
//! the settings window, which exists only while it is open.
use crate::engine_thread::Inbox;
use crate::engine_thread::Pending;
use crate::native::{Native, Requests};
use crate::runner::Update;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::ipc::{CommandArg, CommandItem, Invoke};
use tauri::webview::NewWindowResponse;
use tauri::window::Color;
use tauri::{
    AppHandle, Emitter, Manager, RunEvent, Runtime, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};
use yaw_core::appearance::Theme;
use yaw_core::contract::{Chosen, Request};
use yaw_core::contract::{Command, Snapshot};
use yaw_core::engine::Message;
use yaw_core::native::{self, Dialog};
use yaw_windows::theme::WindowsSystemTheme;

/// The settings window's label; the capability in `capabilities/settings.json` names it.
pub const SETTINGS: &str = "settings";

/// The only error `send` returns: the engine can't answer.
pub const UNAVAILABLE: &str = "unavailable";

/// YAW's own origin in release builds: Tauri's Windows app URL (`useHttpsScheme` stays off).
const APP_ORIGIN: (&str, &str, u16) = ("http", "tauri.localhost", 80);

/// The Vite dev server in debug builds: `devUrl` and `DEV_CSP` in `tauri.conf.json`.
const DEV_ORIGIN: (&str, &str, u16) = ("http", "localhost", 1420);

/// Submit on the handler thread; wait and perform native work off the main thread.
fn submit<R: Runtime>(command: Command, app: &AppHandle<R>) -> Result<(Pending, Option<u64>), &'static str> {
    let refresh = matches!(&command, Command::GetSnapshot).then(|| crate::thumbnails::window_id(app));
    let inbox = app.try_state::<Inbox>().ok_or(UNAVAILABLE)?;
    Ok((inbox.ask(command).map_err(|_| UNAVAILABLE)?, refresh))
}

/// Wait for this request's own answer and do its native work on a blocking task, then refresh
/// the thumbnails of the window lifetime captured at submission for a `getSnapshot`.
async fn reply<R: Runtime>(
    submission: Result<(Pending, Option<u64>), &'static str>,
    app: AppHandle<R>,
) -> Result<Snapshot, &'static str> {
    let (pending, refresh) = submission?;
    tauri::async_runtime::spawn_blocking(move || {
        let answer = pending.wait().map_err(|_| UNAVAILABLE)?;
        let snapshot = native_reply(&app, answer)?;
        if let Some(id) = refresh {
            crate::thumbnails::refresh(&app, id);
        }
        Ok(snapshot)
    })
    .await
    .map_err(|_| UNAVAILABLE)?
}

/// The window's one command. [`handler`] normally submits it itself; this generated form uses the
/// same submission and reply and keeps Tauri's rejection of malformed arguments.
#[tauri::command]
async fn send<R: Runtime>(command: Command, app: AppHandle<R>) -> Result<Snapshot, &'static str> {
    reply(submit(command, &app), app).await
}

/// Preserve WebView arrival order without waiting on the engine or a native dialog here.
pub fn handler<R: Runtime>() -> impl Fn(Invoke<R>) -> bool + Send + Sync + 'static {
    let generated: Box<dyn Fn(Invoke<R>) -> bool + Send + Sync> = Box::new(tauri::generate_handler![send]);
    move |invoke| {
        if invoke.message.command() != "send" {
            return generated(invoke);
        }
        let parsed = Command::from_command(CommandItem {
            plugin: None,
            name: "send",
            key: "command",
            message: &invoke.message,
            acl: &invoke.acl,
        });
        let Ok(command) = parsed else {
            return generated(invoke);
        };
        let app = invoke.message.webview().app_handle().clone();
        let submission = submit(command, &app);
        invoke
            .resolver
            .respond_async(async move { reply(submission, app).await.map_err(Into::into) });
        true
    }
}

/// Perform a Rust-only request (dialogs, clipboard, Windows Settings) and pick the reply snapshot.
/// Failures are silent: the reply is a snapshot and settings stay as they are (§4.5).
fn native_reply<R: Runtime>(
    app: &AppHandle<R>,
    answer: crate::runner::Answer,
) -> Result<Snapshot, &'static str> {
    let Some(native) = app
        .try_state::<Arc<dyn Native>>()
        .map(|state| state.inner().clone())
    else {
        return Ok(answer.snapshot);
    };
    // The settings window owns native UI; asked only for a native request.
    let owner = || {
        app.get_webview_window(SETTINGS)
            .and_then(|window| window.hwnd().ok())
            .map(|hwnd| hwnd.0 as isize)
    };
    match answer.shell {
        Some(Request::ChoosePicture(theme) | Request::ChooseFolder(theme)) => {
            let Some(requests) = app.try_state::<Requests>() else {
                return Ok(answer.snapshot);
            };
            let Some(_guard) = requests.acquire() else {
                return Ok(answer.snapshot);
            };
            let picture = matches!(answer.shell, Some(Request::ChoosePicture(_)));
            let spec = native::dialog(
                &answer.snapshot.config,
                theme,
                if picture { Dialog::Picture } else { Dialog::Folder },
            );
            let selected = if picture {
                native.choose_picture(owner(), &spec)
            } else {
                native.choose_folder(owner(), &spec)
            };
            let inbox = app.try_state::<Inbox>().ok_or(UNAVAILABLE)?;
            if let Ok(Some(path)) = selected {
                let chosen = if picture {
                    Chosen::Picture(path)
                } else {
                    Chosen::Folder(path)
                };
                if !inbox.send(Message::Chosen(theme, chosen)) {
                    return Err(UNAVAILABLE);
                }
            }
            inbox.command(Command::GetSnapshot).map_err(|_| UNAVAILABLE)
        }
        Some(
            Request::ChooseDisplayPicture(ref key, theme) | Request::ChooseDisplayFolder(ref key, theme),
        ) => {
            let Some(requests) = app.try_state::<Requests>() else {
                return Ok(answer.snapshot);
            };
            let Some(_guard) = requests.acquire() else {
                return Ok(answer.snapshot);
            };
            let picture = matches!(answer.shell, Some(Request::ChooseDisplayPicture(..)));
            let spec = native::display_dialog(
                &answer.snapshot,
                key,
                theme,
                if picture { Dialog::Picture } else { Dialog::Folder },
            );
            let selected = if picture {
                native.choose_picture(owner(), &spec)
            } else {
                native.choose_folder(owner(), &spec)
            };
            let inbox = app.try_state::<Inbox>().ok_or(UNAVAILABLE)?;
            if let Ok(Some(path)) = selected {
                let chosen = if picture {
                    Chosen::Picture(path)
                } else {
                    Chosen::Folder(path)
                };
                if !inbox.send(Message::DisplayChosen(key.clone(), theme, chosen)) {
                    return Err(UNAVAILABLE);
                }
            }
            inbox.command(Command::GetSnapshot).map_err(|_| UNAVAILABLE)
        }
        Some(Request::IdentifyDisplays) => {
            let numbers: Vec<_> = answer
                .snapshot
                .displays
                .iter()
                .filter(|view| view.connected)
                .map(|view| (view.key.clone(), view.number))
                .collect();
            let _ = native.identify_displays(&numbers);
            Ok(answer.snapshot)
        }
        Some(Request::CopyDetails) => {
            let text = native::details(&answer.snapshot, native.windows_build());
            let _ = native.copy_text(owner(), &text);
            Ok(answer.snapshot)
        }
        Some(Request::OpenBackgroundSettings) => {
            let _ = native.open_background_settings();
            Ok(answer.snapshot)
        }
        _ => Ok(answer.snapshot),
    }
}

/// What the settings window needs to be created: WebView2's data folder.
pub struct Bridge {
    webview_folder: PathBuf,
}

impl Bridge {
    /// The bridge for YAW's folder; WebView2 keeps its data in its `WebView2` subfolder (§4.4).
    pub fn new(folder: &Path) -> Self {
        Self {
            webview_folder: folder.join("WebView2"),
        }
    }

    pub fn webview_folder(&self) -> &Path {
        &self.webview_folder
    }
}

/// WebView2's browser arguments (DESIGN.md §4.6): WebView2 opens no connection of its own and loads no
/// graphics driver. They replace wry's defaults, so wry's three disabled features lead the one
/// `--disable-features` list (a repeated switch keeps only its last value):
/// - `msWebOOUI`, `msPdfOOUI`, `msSmartScreenProtection`: wry's defaults (the mini menu, the PDF toolbar,
///   SmartScreen's address checks);
/// - `msOneAuthWAM`, `msForceOneAuthWAM`: the OneAuth sign-in library the browser process loads, which
///   connects at every start but the first in a WebView2 folder;
/// - `--disable-background-networking`: Edge's experimentation service at start;
/// - `--disable-component-update`: component updates, about a minute after start;
/// - `--no-proxy-server`: proxy auto-detection (a `wpad` lookup);
/// - `--host-resolver-rules`: every host name but `localhost` (the dev server in debug builds) is unknown.
/// - `--disable-gpu`: WebView2 draws with Windows' software renderer; loading the graphics driver into
///   a new GPU process delayed the page's first content by about 0.2 s in measurements on 2026-11-23.
///
/// wry's `--autoplay-policy` is left out: YAW plays no media.
const BROWSER_ARGUMENTS: &str = concat!(
    "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,msOneAuthWAM,msForceOneAuthWAM",
    " --disable-background-networking",
    " --disable-component-update",
    " --no-proxy-server",
    " --host-resolver-rules=\"MAP * ~NOTFOUND, EXCLUDE localhost\"",
    " --disable-gpu",
);

/// The settings window's smallest inner size in logical pixels: every card fits (DESIGN.md §9.1).
pub const MIN_WIDTH: f64 = 500.0;
/// See [`MIN_WIDTH`].
pub const MIN_HEIGHT: f64 = 400.0;

/// The initial solid window color of `theme`: the page's `--bg-solid` (`ui/src/style/tokens.css`).
/// The transparent settings page shows this color unless [`apply_backdrop`] enables Mica.
/// WebView2 takes only opaque or fully transparent colors.
pub fn background(theme: Theme) -> Color {
    match theme {
        Theme::Light => Color(0xf3, 0xf3, 0xf3, 0xff),
        Theme::Dark => Color(0x20, 0x20, 0x20, 0xff),
    }
}

/// The Windows app theme (`AppsUseLightTheme`), which the page's color scheme follows. Light when
/// it can't be read, as Windows and WebView2 treat a missing value.
pub fn app_theme() -> Theme {
    WindowsSystemTheme::default().apps_theme().unwrap_or(Theme::Light)
}

/// Give a solid settings window and its WebView2 the window color of `theme`, so a resize after a
/// theme change shows no old color through the transparent page. Errors are ignored (no logs, §4.5).
pub fn follow_theme<R: Runtime>(window: &WebviewWindow<R>, theme: Theme) {
    let _ = window.set_background_color(Some(background(theme)));
}

/// The first documented Windows build supporting the Win32 system backdrop.
pub const MICA_BUILD: u32 = 22621;

/// The effective backdrop of one settings-window lifetime.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backdrop {
    Mica,
    Solid,
}

/// Attempt Mica once on a just-built solid window, on its main thread.
/// Clear both backgrounds only after Windows accepts; dispatch success does not prove compositing.
pub fn apply_backdrop<R: Runtime>(window: &WebviewWindow<R>, native: Option<&dyn Native>) -> Backdrop {
    let Some(native) = native else {
        return Backdrop::Solid;
    };
    if !native.windows_build().is_some_and(|build| build >= MICA_BUILD) {
        return Backdrop::Solid;
    }
    let Ok(handle) = window.hwnd() else {
        return Backdrop::Solid;
    };
    if native.apply_mica(handle.0 as isize).is_err() {
        return Backdrop::Solid;
    }
    if window.set_background_color(Some(Color(0, 0, 0, 0))).is_ok() {
        Backdrop::Mica
    } else {
        Backdrop::Solid
    }
}

/// Keep solid fallback colors current; Windows manages Mica's tint with the app theme.
pub fn theme_changed<R: Runtime>(window: &WebviewWindow<R>, backdrop: Backdrop, theme: Theme) {
    if backdrop == Backdrop::Solid {
        follow_theme(window, theme);
    }
}

/// The settings window with all its options, set in one place:
/// - WebView2's data folder and InPrivate mode (§4.4);
/// - WebView2's browser arguments (`BROWSER_ARGUMENTS`): no connections of its own and no graphics driver (§4.6);
/// - the window's and WebView2's initial solid background in `theme`'s window color ([`background`]);
///   [`open`] then attempts Mica; the transparent page shows either backdrop (§4.6);
/// - native file drop off: dropped files are ignored, and HTML drag and drop works on Windows;
/// - navigation only to YAW's own page, and new windows denied (§4.6);
/// - DevTools only in debug builds;
/// - 1080 x 800, the mockup's window, and at least [`MIN_WIDTH`] x [`MIN_HEIGHT`] (§9.1).
pub fn window<'a, R: Runtime, M: Manager<R>>(
    manager: &'a M,
    webview_folder: PathBuf,
    theme: Theme,
) -> WebviewWindowBuilder<'a, R, M> {
    WebviewWindowBuilder::new(manager, SETTINGS, WebviewUrl::App("index.html".into()))
        .title("YAW")
        .inner_size(1080.0, 800.0)
        .min_inner_size(MIN_WIDTH, MIN_HEIGHT)
        .center()
        .background_color(background(theme))
        .data_directory(webview_folder)
        .incognito(true)
        .additional_browser_args(BROWSER_ARGUMENTS)
        .disable_drag_drop_handler()
        .devtools(cfg!(debug_assertions))
        .on_navigation(|url| is_own_page(url, tauri::is_dev()))
        .on_new_window(|_, _| NewWindowResponse::Deny)
}

/// Open the settings window, or show and focus it when it is open already. Call it on the main
/// thread only (a tray or menu event); never from a synchronous command or a webview callback.
/// The new window starts solid, then attempts Mica; building pumps messages, so the page may paint first.
/// There is no close handler: closing destroys the window, and its WebView2 processes end.
pub fn open<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    if let Some(window) = app.get_webview_window(SETTINGS) {
        window.unminimize()?;
        window.show()?;
        window.set_focus()?;
        return Ok(());
    }
    match app.try_state::<Bridge>() {
        None => Err(tauri::Error::Io(std::io::Error::other(
            "the settings window's state is not managed",
        ))),
        Some(bridge) => {
            let window = crate::logo::prepare(
                app,
                window(app, bridge.webview_folder().to_path_buf(), app_theme()),
            )?
            .build()?;
            crate::logo::attach(&window);
            let native = app.try_state::<Arc<dyn Native>>();
            let backdrop = apply_backdrop(&window, native.as_ref().map(|state| state.inner().as_ref()));
            let handle = app.clone();
            window.on_window_event(move |event| match event {
                tauri::WindowEvent::Destroyed => crate::thumbnails::closed(&handle),
                tauri::WindowEvent::ThemeChanged(_) => {
                    if let Some(window) = handle.get_webview_window(SETTINGS) {
                        theme_changed(&window, backdrop, app_theme());
                    }
                }
                _ => {}
            });
            Ok(())
        }
    }
}

/// Open the settings window from a callback that runs inside a message sent from another process:
/// the single-instance hand-over (its WM_COPYDATA handler on the main thread). An open window is
/// shown and focused at once, while the focus right the second start granted still holds; no
/// webview starts inside that message. Otherwise the main thread opens it once the message has
/// been answered. Errors are ignored, as every caller of `open` does (no logs).
pub fn open_soon<R: Runtime>(app: &AppHandle<R>) {
    if is_open(app) {
        let _ = open(app);
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let handle = app.clone();
        // `run_on_main_thread` called on the main thread runs the task at once. From a runtime
        // worker it posts the task to the event loop, which runs it after the hand-over message
        // returns.
        let _ = app.run_on_main_thread(move || {
            let _ = open(&handle);
        });
    });
}

/// Whether the settings window is open. Safe on the engine thread: it never waits for the main
/// thread.
pub fn is_open<R: Runtime>(app: &AppHandle<R>) -> bool {
    app.get_webview_window(SETTINGS).is_some()
}

/// Send a reported snapshot to the open settings window as the `snapshot` event. Nothing is sent
/// while the window is closed or when the engine has stopped.
pub fn report<R: Runtime>(app: &AppHandle<R>, update: &Update) {
    match update {
        Update::Snapshot(snapshot) => {
            crate::thumbnails::follow(app, snapshot);
            if is_open(app) {
                let _ = app.emit_to(SETTINGS, "snapshot", snapshot);
            }
        }
        Update::Stopped => crate::thumbnails::stop(app),
    }
}

/// Keep YAW running when its last window closes: closing the settings window must not end YAW.
/// `exit(0)` and restarts carry an exit code and go through.
pub fn keep_running(event: &RunEvent) {
    if let RunEvent::ExitRequested { code: None, api, .. } = event {
        api.prevent_exit();
    }
}

/// Whether `url` is YAW's own page: its origin exactly, with no user name or password. Path,
/// query and fragment are free. `dev` selects the Vite dev server's origin.
pub fn is_own_page(url: &Url, dev: bool) -> bool {
    let (scheme, host, port) = if dev { DEV_ORIGIN } else { APP_ORIGIN };
    url.scheme() == scheme
        && url.host_str() == Some(host)
        && url.port_or_known_default() == Some(port)
        && url.username().is_empty()
        && url.password().is_none()
}
