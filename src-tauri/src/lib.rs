//! App-shell engine ownership, persistence and recovery.
#[cfg(windows)]
pub mod bridge;
#[cfg(windows)]
pub mod engine_thread;
#[cfg(windows)]
pub mod native;
pub mod random;
pub mod runner;
#[cfg(windows)]
pub mod store;
#[cfg(windows)]
pub mod thumbnails;
#[cfg(windows)]
pub mod tray;

#[cfg(windows)]
pub fn start(
    folder: std::path::PathBuf,
    report: impl runner::Report + Send + 'static,
) -> std::io::Result<engine_thread::EngineThread> {
    use engine_thread::{ComApartment, Setup, SystemClock};
    use yaw_core::engine::Platform;
    use yaw_windows::{
        folder::WindowsPictureFolder, system_events::SystemEvents, theme::WindowsSystemTheme,
        wallpaper::WindowsWallpaper,
    };
    engine_thread::spawn(Setup {
        make: move || {
            (
                Platform {
                    theme: WindowsSystemTheme::default(),
                    wallpaper: WindowsWallpaper,
                    folder: WindowsPictureFolder::drawing_into(folder.join("Rendered")),
                    store: store::FileStore::new(folder.clone()),
                    autostart: Box::new(yaw_windows::autostart::WindowsAutostart::default()),
                },
                random::ShellRandom::new(),
            )
        },
        capabilities: yaw_windows::capability::report().unwrap_or_default(),
        report,
        clock: SystemClock,
        events: |inbox: engine_thread::Inbox| {
            SystemEvents::start(move |message| {
                let _ = inbox.send(message);
            })
        },
        apartment: ComApartment::enter,
    })
}

#[cfg(windows)]
pub mod logo;
