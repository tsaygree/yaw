//! Tauri's build step with YAW's app manifest (only the `send` command, DESIGN.md §4.6). From tauri-build 2.8
//! on, it also links Tauri's Windows app manifest into the test programs (README "Windows limits").
use std::error::Error;

fn main() -> Result<(), Box<dyn Error>> {
    tauri_build::try_build(
        tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new().commands(&["send"])),
    )?;
    Ok(())
}
