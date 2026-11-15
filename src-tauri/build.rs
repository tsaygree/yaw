//! Tauri's build step with YAW's app manifest (only the `send` command, DESIGN.md §4.6), plus the
//! Common-Controls 6 manifest for test programs (README "Windows limits").
use std::error::Error;
use std::io::Write;
use std::path::PathBuf;

/// The dependency of tauri-build's own Windows app manifest. Tauri links Common Controls 6 entry points;
/// without this manifest a test program that links Tauri ends at start with 0xC0000139.
const TEST_MANIFEST: &str = r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <dependency>
    <dependentAssembly>
      <assemblyIdentity
        type="win32"
        name="Microsoft.Windows.Common-Controls"
        version="6.0.0.0"
        processorArchitecture="*"
        publicKeyToken="6595b64144ccf1df"
        language="*"
      />
    </dependentAssembly>
  </dependency>
</assembly>
"#;

fn main() -> Result<(), Box<dyn Error>> {
    tauri_build::try_build(
        tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new().commands(&["send"])),
    )?;
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        let manifest = PathBuf::from(std::env::var("OUT_DIR")?).join("test-manifest.xml");
        std::fs::write(&manifest, TEST_MANIFEST)?;
        let mut out = std::io::stdout().lock();
        // Cargo reads build directives from stdout; println! is denied by the workspace lints.
        writeln!(out, "cargo::rustc-link-arg-tests=/MANIFEST:EMBED")?;
        writeln!(
            out,
            "cargo::rustc-link-arg-tests=/MANIFESTINPUT:{}",
            manifest.display()
        )?;
    }
    Ok(())
}
