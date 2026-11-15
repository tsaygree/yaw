//! YAW's app shell: the tray icon and engine thread; later the settings window and the one
//! Tauri command (DESIGN.md §4.1-4.3).

// No console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use tauri::Manager;

fn main() {
    let result = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|_app, _args, _cwd| {}))
        .setup(|app| {
            let tray = yaw_shell::tray::create(app, |_| Ok(()), |_| false)?;
            let worker = yaw_shell::start(app.path().local_data_dir()?.join("Yaw"), tray.report())?;
            app.manage(worker);
            Ok(())
        })
        .run(tauri::generate_context!());
    // YAW writes no logs (DESIGN.md §8); a failed start ends with a non-zero exit code.
    if result.is_err() {
        std::process::exit(1);
    }
}
