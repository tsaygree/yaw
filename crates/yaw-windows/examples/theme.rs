//! Risk test 1 (DESIGN.md §11, ROADMAP phase 1): does writing the two theme values and broadcasting
//! `WM_SETTINGCHANGE` refresh the taskbar, Start, Explorer and open apps fully?
//!
//! ```text
//! cargo run -p yaw-windows --example theme -- show
//! cargo run -p yaw-windows --example theme -- light|dark [--no-broadcast]
//! ```
//!
//! This changes the real theme: run it only with the maintainer watching the screen (AGENTS.md).

// A command-line tool reports to its console.
#![allow(clippy::print_stdout, clippy::print_stderr)]

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        ["show"] => win::show(),
        ["light", rest @ ..] => win::set(true, rest),
        ["dark", rest @ ..] => win::set(false, rest),
        _ => Err("usage: theme show | theme light|dark [--no-broadcast]".to_owned()),
    };
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("theme: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("theme: Windows only");
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;
    use std::time::Instant;

    use windows::Win32::Foundation::{ERROR_SUCCESS, LPARAM, WPARAM};
    use windows::Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_DWORD, RRF_RT_REG_DWORD, RegGetValueW, RegSetKeyValueW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
    };
    use windows::core::{PCWSTR, w};

    const KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    const VALUES: [(&str, PCWSTR); 2] = [
        ("AppsUseLightTheme", w!("AppsUseLightTheme")),
        ("SystemUsesLightTheme", w!("SystemUsesLightTheme")),
    ];

    pub fn show() -> Result<(), String> {
        for (name, value) in VALUES {
            println!("{name} = {}", read(value).map_or_else(|e| e, |v| v.to_string()));
        }
        Ok(())
    }

    pub fn set(light: bool, rest: &[&str]) -> Result<(), String> {
        let broadcast = match rest {
            [] => true,
            ["--no-broadcast"] => false,
            _ => return Err(format!("unknown arguments: {}", rest.join(" "))),
        };
        let data = u32::from(light);
        for (name, value) in VALUES {
            // SAFETY: `data` outlives the call and its size is passed in bytes.
            let status = unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    KEY,
                    value,
                    REG_DWORD.0,
                    Some(std::ptr::from_ref(&data).cast::<c_void>()),
                    4,
                )
            };
            if status != ERROR_SUCCESS {
                return Err(format!("writing {name} failed: {status:?}"));
            }
            println!("{name} = {data}");
        }
        if broadcast {
            let started = Instant::now();
            let mut reply = 0usize;
            // SAFETY: the message parameter is a static, NUL-terminated wide string.
            let sent = unsafe {
                SendMessageTimeoutW(
                    HWND_BROADCAST,
                    WM_SETTINGCHANGE,
                    WPARAM(0),
                    LPARAM(w!("ImmersiveColorSet").as_ptr() as isize),
                    SMTO_ABORTIFHUNG,
                    5000,
                    Some(&mut reply),
                )
            };
            let ms = started.elapsed().as_millis();
            if sent.0 == 0 {
                println!("WM_SETTINGCHANGE \"ImmersiveColorSet\": failed or timed out after {ms} ms");
            } else {
                println!("WM_SETTINGCHANGE \"ImmersiveColorSet\": sent in {ms} ms");
            }
        } else {
            println!("no broadcast");
        }
        Ok(())
    }

    fn read(value: PCWSTR) -> Result<u32, String> {
        let mut data = 0u32;
        let mut size = 4u32;
        // SAFETY: `data` and `size` outlive the call; `size` is the buffer size in bytes.
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                KEY,
                value,
                RRF_RT_REG_DWORD,
                None,
                Some(std::ptr::from_mut(&mut data).cast::<c_void>()),
                Some(&mut size),
            )
        };
        if status == ERROR_SUCCESS {
            Ok(data)
        } else {
            Err(format!("missing ({status:?})"))
        }
    }
}
