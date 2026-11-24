//! The tray (DESIGN.md §9.4): its model, built from each engine report without Tauri types, and the
//! Tauri glue that shows it, routes its menu into the engine's inbox and shows notifications.
use crate::logo;
use crate::runner::Update;
use std::sync::{Mutex, PoisonError};
use tauri::image::Image;
use tauri::menu::{IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Wry};
use tauri_winrt_notification::Toast;
use yaw_core::appearance::Theme;
use yaw_core::config::{Config, Mode, Source};
use yaw_core::contract::{self, Command, Request};
use yaw_core::engine::Message;
use yaw_core::manual_control::PauseKind;
use yaw_core::problems::{self, Problem};
use yaw_core::recovery::STOPPED_TEXT;

/// A menu item that does something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    SwitchNow(Theme),
    NextBackground,
    Pause(PauseKind),
    Resume,
    OpenSettings,
    Restart,
    Exit,
}

const ITEMS: [Item; 10] = [
    Item::SwitchNow(Theme::Light),
    Item::SwitchNow(Theme::Dark),
    Item::NextBackground,
    Item::Pause(PauseKind::OneHour),
    Item::Pause(PauseKind::NextSwitch),
    Item::Pause(PauseKind::UntilResumed),
    Item::Resume,
    Item::OpenSettings,
    Item::Restart,
    Item::Exit,
];

impl Item {
    /// The menu id of this item.
    pub fn id(self) -> &'static str {
        match self {
            Item::SwitchNow(Theme::Light) => "switch-light",
            Item::SwitchNow(Theme::Dark) => "switch-dark",
            Item::NextBackground => "next-background",
            Item::Pause(PauseKind::OneHour) => "pause-one-hour",
            Item::Pause(PauseKind::NextSwitch) => "pause-next-switch",
            Item::Pause(PauseKind::UntilResumed) => "pause-until-resumed",
            Item::Resume => "resume",
            Item::OpenSettings => "open-settings",
            Item::Restart => "restart",
            Item::Exit => "exit",
        }
    }

    /// The item with this menu id; None for any other string.
    pub fn parse(id: &str) -> Option<Item> {
        ITEMS.into_iter().find(|item| item.id() == id)
    }

    /// The window's command for this item; None for OpenSettings, Restart and Exit.
    pub fn command(self) -> Option<Command> {
        match self {
            Item::SwitchNow(theme) => Some(Command::SwitchNow { theme }),
            Item::NextBackground => Some(Command::NextBackground),
            Item::Pause(kind) => Some(Command::Pause { kind }),
            Item::Resume => Some(Command::Resume),
            Item::OpenSettings | Item::Restart | Item::Exit => None,
        }
    }
}

/// Route a command exactly as the window's commands are routed (contract::request).
pub fn message(command: Command, config: &Config) -> Option<Message> {
    match contract::request(command, config) {
        Request::Engine(message) => Some(message),
        _ => None,
    }
}

/// One entry of the tray menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    /// A disabled line of text.
    Text(String),
    Separator,
    Action {
        item: Item,
        label: String,
        enabled: bool,
    },
    Submenu {
        label: String,
        entries: Vec<Entry>,
    },
}

/// What a left click on the tray icon does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeftClick {
    OpenSettings,
    Menu,
}

/// Everything the tray shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct View {
    pub tooltip: String,
    pub warning: bool,
    pub menu: Vec<Entry>,
    pub left_click: LeftClick,
}

fn action(item: Item, label: &str, enabled: bool) -> Entry {
    Entry::Action {
        item,
        label: label.into(),
        enabled,
    }
}

/// What the tray shows; `None` is before the engine's first report.
pub fn view(update: Option<&Update>) -> View {
    match update {
        None => View {
            tooltip: "YAW".into(),
            warning: false,
            menu: vec![
                Entry::Text("YAW".into()),
                Entry::Separator,
                action(Item::OpenSettings, "Open settings…", true),
                action(Item::Exit, "Exit", true),
            ],
            left_click: LeftClick::OpenSettings,
        },
        Some(Update::Snapshot(snapshot)) => {
            let status = &snapshot.status;
            let mut tooltip = format!("YAW: {}", status.tray);
            if let Some(words) = problems::count_text(snapshot.problems.len()) {
                tooltip.push_str(&format!(" · {words}"));
            }
            let (other, other_label, background) = match status.theme {
                Theme::Light => (
                    Theme::Dark,
                    "Switch to Dark now",
                    &snapshot.config.light.background,
                ),
                Theme::Dark => (
                    Theme::Light,
                    "Switch to Light now",
                    &snapshot.config.dark.background,
                ),
            };
            let is_slideshow = |background: &yaw_core::config::Background| {
                background.mode == Mode::Slideshow
                    && matches!(background.source, Source::Picture | Source::Color)
            };
            // A connected listed display's own slideshow of the shown theme also steps (DESIGN.md §9.5).
            let own_slideshow = snapshot
                .displays
                .iter()
                .filter(|view| view.connected)
                .any(|view| {
                    snapshot
                        .config
                        .displays
                        .get(&view.key)
                        .and_then(|entry| match status.theme {
                            Theme::Light => entry.light.as_ref(),
                            Theme::Dark => entry.dark.as_ref(),
                        })
                        .is_some_and(|own| is_slideshow(&own.background))
                });
            let slideshow = is_slideshow(background) || own_slideshow;
            let pause = if status.paused {
                action(Item::Resume, "Resume", true)
            } else {
                Entry::Submenu {
                    label: "Pause".into(),
                    entries: vec![
                        action(Item::Pause(PauseKind::OneHour), "For 1 hour", true),
                        action(Item::Pause(PauseKind::NextSwitch), "Until the next switch", true),
                        action(Item::Pause(PauseKind::UntilResumed), "Until I resume", true),
                    ],
                }
            };
            View {
                tooltip,
                warning: !snapshot.problems.is_empty(),
                menu: vec![
                    Entry::Text("YAW".into()),
                    Entry::Text(status.tray.clone()),
                    Entry::Separator,
                    action(Item::SwitchNow(other), other_label, true),
                    action(Item::NextBackground, "Next background", slideshow),
                    pause,
                    Entry::Separator,
                    action(Item::OpenSettings, "Open settings…", true),
                    action(Item::Exit, "Exit", true),
                ],
                left_click: LeftClick::OpenSettings,
            }
        }
        Some(Update::Stopped) => View {
            tooltip: STOPPED_TEXT.into(),
            warning: true,
            menu: vec![
                Entry::Text("YAW".into()),
                Entry::Text(STOPPED_TEXT.into()),
                Entry::Separator,
                action(Item::Restart, "Restart YAW", true),
                Entry::Separator,
                action(Item::Exit, "Exit", true),
            ],
            left_click: LeftClick::Menu,
        },
    }
}

const WARNING_RED: [u8; 4] = [0xC4, 0x2B, 0x1C, 0xFF];

/// A copy of an RGBA icon with YAW's warning dot.
pub fn with_warning_dot(rgba: &[u8], width: u32, height: u32) -> Vec<u8> {
    let mut out = rgba.to_vec();
    let (w, h) = (u64::from(width), u64::from(height));
    let expected = w.checked_mul(h).and_then(|pixels| pixels.checked_mul(4));
    if expected != u64::try_from(rgba.len()).ok() {
        return out;
    }
    let d = (w.min(h) * 45 + 50) / 100;
    if d == 0 {
        return out;
    }
    let (x0, y0) = (w - d, h - d);
    let d = i128::from(d);
    for (index, pixel) in (0u64..).zip(out.as_chunks_mut::<4>().0.iter_mut()) {
        let (x, y) = (index % w, index / w);
        if x < x0 || y < y0 {
            continue;
        }
        let dx = 2 * i128::from(x - x0) + 1 - d;
        let dy = 2 * i128::from(y - y0) + 1 - d;
        if dx * dx + dy * dy <= d * d {
            *pixel = WARNING_RED;
        }
    }
    out
}

/// The content of one notification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notification {
    pub title: &'static str,
    pub text: String,
}

/// One toast per problem: title "YAW", the problem's core text.
pub fn notification(problem: &Problem) -> Notification {
    Notification {
        title: "YAW",
        text: problem.text(),
    }
}

/// The app identity a notification is shown under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppId {
    PowerShell,
    Identifier,
}

/// Tauri's notification rule: PowerShell's identity for a build in Cargo's target folder, otherwise YAW's identifier.
pub fn app_id(exe: &std::path::Path) -> AppId {
    let folder = exe.parent();
    let build = folder.and_then(std::path::Path::file_name);
    let target = folder
        .and_then(std::path::Path::parent)
        .and_then(std::path::Path::file_name);
    let in_target = build
        .is_some_and(|name| name.eq_ignore_ascii_case("debug") || name.eq_ignore_ascii_case("release"))
        && target.is_some_and(|name| name.eq_ignore_ascii_case("target"));
    if in_target {
        AppId::PowerShell
    } else {
        AppId::Identifier
    }
}

/// The identity notifications use: PowerShell's for a build in Cargo's target folder (`app_id`), which
/// registers nothing; otherwise YAW's identifier once `register` succeeded, and PowerShell's if it failed,
/// so notifications stay visible. `register` is called at most once.
pub fn identity(exe: Option<&std::path::Path>, register: impl FnOnce() -> bool) -> AppId {
    if exe.is_some_and(|exe| app_id(exe) == AppId::PowerShell) {
        return AppId::PowerShell;
    }
    if register() {
        AppId::Identifier
    } else {
        AppId::PowerShell
    }
}

/// YAW's 128×128 icon, built into `yaw.exe`.
const NOTIFICATION_ICON: &[u8] = include_bytes!("../icons/128x128.png");

/// YAW's icon for its notifications: `<folder>\icon.png`, holding the bundled 128×128 icon. It creates the
/// folder if needed, writes the file when it is missing or differs, and leaves an identical file untouched.
pub fn notification_icon(folder: &std::path::Path) -> std::io::Result<std::path::PathBuf> {
    std::fs::create_dir_all(folder)?;
    let path = folder.join("icon.png");
    if std::fs::read(&path).is_ok_and(|bytes| bytes == NOTIFICATION_ICON) {
        return Ok(path);
    }
    std::fs::write(&path, NOTIFICATION_ICON)?;
    Ok(path)
}

/// Makes sure YAW's icon is on disk, then calls `register` with its path. False, without calling
/// `register`, when the icon can't be written: Windows keeps what it knew at an identity's first
/// notification, so the identity is registered with its icon or not at all.
pub fn register_with_icon(folder: &std::path::Path, register: impl FnOnce(&std::path::Path) -> bool) -> bool {
    notification_icon(folder).is_ok_and(|icon| register(&icon))
}

// ---- Tauri glue (main thread only, except `Reporter`, which only posts to it) ----

const TRAY_ID: &str = "yaw";

/// What the tray shows now, and the configuration of the last snapshot.
struct Shown {
    logo_theme: Theme,
    view: View,
    config: Option<Config>,
}

/// The tray's managed state. `shown` is locked only on the main thread.
struct TrayState {
    light: Image<'static>,
    dark: Image<'static>,
    light_dotted: Image<'static>,
    dark_dotted: Image<'static>,
    identity: String,
    open_settings: fn(&AppHandle) -> tauri::Result<()>,
    shown: Mutex<Shown>,
}

/// The tray icon, created in `setup`.
pub struct Tray {
    app: AppHandle,
    window_open: fn(&AppHandle) -> bool,
}

/// Create the tray icon from the starting view (main thread, in `setup`). First it registers the
/// notification identity (`identity`, with YAW's icon in `folder`), before anything can notify.
pub fn create(
    app: &tauri::App,
    folder: &std::path::Path,
    open_settings: fn(&AppHandle) -> tauri::Result<()>,
    window_open: fn(&AppHandle) -> bool,
) -> tauri::Result<Tray> {
    let start_theme = crate::bridge::app_theme();
    app.manage(logo::Logos::new(start_theme));
    let wanted = yaw_windows::window_icon::sizes().0;
    let light = logo::picture(Theme::Light, wanted)
        .ok_or_else(|| tauri::Error::Io(std::io::Error::other("invalid embedded logo")))?;
    let dark = logo::picture(Theme::Dark, wanted)
        .ok_or_else(|| tauri::Error::Io(std::io::Error::other("invalid embedded logo")))?;
    let light_dotted = Image::new_owned(
        with_warning_dot(&light.rgba, light.size, light.size),
        light.size,
        light.size,
    );
    let dark_dotted = Image::new_owned(
        with_warning_dot(&dark.rgba, dark.size, dark.size),
        dark.size,
        dark.size,
    );
    let light = Image::new_owned(light.rgba, light.size, light.size);
    let dark = Image::new_owned(dark.rgba, dark.size, dark.size);
    let identifier = app.config().identifier.clone();
    let identity = match identity(std::env::current_exe().ok().as_deref(), || {
        register_with_icon(folder, |icon| {
            yaw_windows::app_identity::AppIdentity::default()
                .register(&identifier, "YAW", icon)
                .is_ok()
        })
    }) {
        AppId::PowerShell => Toast::POWERSHELL_APP_ID.to_string(),
        AppId::Identifier => identifier,
    };
    let start = view(None);
    let menu = build_menu(app.handle(), &start.menu)?;
    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip(&start.tooltip)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app: &AppHandle, event| on_menu(app, event.id().as_ref()))
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                on_left_click(tray.app_handle());
            }
        });
    builder = builder.icon(match start_theme {
        Theme::Light => light.clone(),
        Theme::Dark => dark.clone(),
    });
    app.manage(TrayState {
        light,
        dark,
        light_dotted,
        dark_dotted,
        identity,
        open_settings,
        shown: Mutex::new(Shown {
            logo_theme: start_theme,
            view: start,
            config: None,
        }),
    });
    builder.build(app)?;
    Ok(Tray {
        app: app.handle().clone(),
        window_open,
    })
}

impl Tray {
    /// The runner's report: posts every change to the main thread.
    pub fn report(&self) -> impl crate::runner::Report + Send + 'static {
        Reporter {
            app: self.app.clone(),
            window_open: self.window_open,
        }
    }
}

/// The engine thread's side of the tray: it never locks the tray state and never touches the tray.
struct Reporter {
    app: AppHandle,
    window_open: fn(&AppHandle) -> bool,
}

impl crate::runner::Report for Reporter {
    fn update(&mut self, update: Update) {
        let next_theme = logo::theme(&update);
        let next = view(Some(&update));
        let config = match update {
            Update::Snapshot(snapshot) => Some(snapshot.config),
            Update::Stopped => None,
        };
        let app = self.app.clone();
        let _ = self
            .app
            .run_on_main_thread(move || apply(&app, next, config, next_theme));
    }

    fn window_open(&mut self) -> bool {
        (self.window_open)(&self.app)
    }

    fn notify(&mut self, problems: Vec<Problem>) {
        let app = self.app.clone();
        let _ = self
            .app
            .run_on_main_thread(move || show_notifications(&app, &problems));
    }
}

fn build_menu(app: &AppHandle, entries: &[Entry]) -> tauri::Result<Menu<Wry>> {
    let items = build_items(app, entries)?;
    let refs: Vec<&dyn IsMenuItem<Wry>> = items.iter().map(|item| item.as_ref()).collect();
    Menu::with_items(app, &refs)
}

fn build_items(app: &AppHandle, entries: &[Entry]) -> tauri::Result<Vec<Box<dyn IsMenuItem<Wry>>>> {
    let mut items: Vec<Box<dyn IsMenuItem<Wry>>> = Vec::with_capacity(entries.len());
    for entry in entries {
        match entry {
            Entry::Text(text) => items.push(Box::new(MenuItem::new(app, text, false, None::<&str>)?)),
            Entry::Separator => items.push(Box::new(PredefinedMenuItem::separator(app)?)),
            Entry::Action { item, label, enabled } => items.push(Box::new(MenuItem::with_id(
                app,
                item.id(),
                label,
                *enabled,
                None::<&str>,
            )?)),
            Entry::Submenu { label, entries } => {
                let children = build_items(app, entries)?;
                let refs: Vec<&dyn IsMenuItem<Wry>> = children.iter().map(|item| item.as_ref()).collect();
                items.push(Box::new(Submenu::with_items(app, label, true, &refs)?));
            }
        }
    }
    Ok(items)
}

fn on_menu(app: &AppHandle, id: &str) {
    let Some(item) = Item::parse(id) else {
        return;
    };
    match item {
        Item::OpenSettings => {
            if let Some(state) = app.try_state::<TrayState>() {
                let _ = (state.open_settings)(app);
            }
        }
        Item::Restart => app.request_restart(),
        Item::Exit => app.exit(0),
        _ => {
            let Some(command) = item.command() else {
                return;
            };
            let config = match app.try_state::<TrayState>() {
                Some(state) => state
                    .shown
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .config
                    .clone(),
                None => None,
            };
            let Some(message) = config.and_then(|config| message(command, &config)) else {
                return;
            };
            if let Some(worker) = app.try_state::<crate::engine_thread::EngineThread>() {
                let _ = worker.inbox().send(message);
            }
        }
    }
}

fn on_left_click(app: &AppHandle) {
    let Some(state) = app.try_state::<TrayState>() else {
        return;
    };
    let left_click = state
        .shown
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .view
        .left_click;
    if left_click == LeftClick::OpenSettings {
        let _ = (state.open_settings)(app);
    }
}

/// Show `next` on the tray, changing only what differs (main thread).
fn apply(app: &AppHandle, next: View, config: Option<Config>, next_theme: Option<Theme>) {
    let Some(state) = app.try_state::<TrayState>() else {
        return;
    };
    let mut shown = state.shown.lock().unwrap_or_else(PoisonError::into_inner);
    if config.is_some() {
        shown.config = config;
    }
    let logo_theme = next_theme.unwrap_or(shown.logo_theme);
    if logo_theme != shown.logo_theme {
        logo::show(app, logo_theme);
    }
    if (logo_theme != shown.logo_theme || next.warning != shown.view.warning)
        && let Some(tray) = app.tray_by_id(TRAY_ID)
    {
        let icon = match (logo_theme, next.warning) {
            (Theme::Light, false) => &state.light,
            (Theme::Dark, false) => &state.dark,
            (Theme::Light, true) => &state.light_dotted,
            (Theme::Dark, true) => &state.dark_dotted,
        };
        let _ = tray.set_icon(Some(icon.clone()));
    }
    shown.logo_theme = logo_theme;
    if next == shown.view {
        return;
    }
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        if next.tooltip != shown.view.tooltip {
            let _ = tray.set_tooltip(Some(&next.tooltip));
        }
        if next.menu != shown.view.menu
            && let Ok(menu) = build_menu(app, &next.menu)
        {
            let _ = tray.set_menu(Some(menu));
        }
        if next.left_click != shown.view.left_click {
            let _ = tray.set_show_menu_on_left_click(next.left_click == LeftClick::Menu);
        }
    }
    shown.view = next;
}

/// One toast per problem, in order (main thread). Clicking one opens settings.
fn show_notifications(app: &AppHandle, problems: &[Problem]) {
    let Some(state) = app.try_state::<TrayState>() else {
        return;
    };
    let open_settings = state.open_settings;
    for problem in problems {
        let content = notification(problem);
        let handle = app.clone();
        let _ = Toast::new(&state.identity)
            .title(content.title)
            .text1(&content.text)
            .on_activated(move |_| {
                let main = handle.clone();
                let _ = handle.run_on_main_thread(move || {
                    let _ = open_settings(&main);
                });
                Ok(())
            })
            .show();
    }
}
