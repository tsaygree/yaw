//! YAW's app shell: the tray icon, the engine thread and the settings window with its one Tauri
//! command (DESIGN.md §4.1-4.3, §4.6).

// No console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use tauri::Manager;
use yaw_shell::runner::Report;

fn main() {
    let app = tauri::Builder::default()
        // First plugin: a second start hands over to this YAW (the callback runs inside the plugin's
        // hand-over message) and exits.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            yaw_shell::bridge::open_soon(app);
        }))
        .invoke_handler(yaw_shell::bridge::handler())
        .setup(|app| {
            let folder = app.path().local_data_dir()?.join("Yaw");
            app.manage(yaw_shell::bridge::Bridge::new(&folder));
            let native: std::sync::Arc<dyn yaw_shell::native::Native> =
                std::sync::Arc::new(yaw_shell::native::WindowsNative);
            app.manage(native);
            app.manage(yaw_shell::native::Requests::default());
            app.manage(yaw_shell::thumbnails::Thumbnails::default());
            let handle = app.handle().clone();
            let tray =
                yaw_shell::tray::create(app, &folder, yaw_shell::bridge::open, yaw_shell::bridge::is_open)?;
            let worker = yaw_shell::start(
                folder,
                tray.report()
                    .and(move |update| yaw_shell::bridge::report(&handle, update)),
            )?;
            app.manage(worker.inbox());
            app.manage(worker);
            Ok(())
        })
        .build(tauri::generate_context!());
    // YAW writes no logs (DESIGN.md §8); a failed start ends with a non-zero exit code.
    match app {
        Ok(app) => app.run(|_, event| yaw_shell::bridge::keep_running(&event)),
        Err(_) => std::process::exit(1),
    }
}
