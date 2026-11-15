//! YAW's app shell: the tray icon and engine thread; later the settings window and the one
//! Tauri command (DESIGN.md §4.1-4.3).

// No console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{App, AppHandle, Manager};

const TRAY_ID: &str = "yaw";
const MENU_EXIT: &str = "exit";

fn main() {
    let result = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|_app, _args, _cwd| {}))
        .setup(|app| {
            create_tray(app)?;
            let worker = yaw_shell::start(app.path().local_data_dir()?.join("Yaw"))?;
            app.manage(worker);
            Ok(())
        })
        .run(tauri::generate_context!());
    // YAW writes no logs (DESIGN.md §8); a failed start ends with a non-zero exit code.
    if result.is_err() {
        std::process::exit(1);
    }
}

/// The tray icon and its menu. The full menu (switch, next background, pause, settings) comes with
/// the engine (DESIGN.md §9.4).
fn create_tray(app: &App) -> tauri::Result<()> {
    let title = MenuItem::with_id(app, "title", "YAW", false, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let exit = MenuItem::with_id(app, MENU_EXIT, "Exit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&title, &separator, &exit])?;

    let mut tray = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("YAW")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app: &AppHandle, event| {
            if event.id() == MENU_EXIT {
                app.exit(0);
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}
