//! Risk tests 2-4 (DESIGN.md §11, ROADMAP phase 1): virtual desktops, solid color persistence and
//! Windows' own slideshow, several displays.
//!
//! ```text
//! cargo run -p yaw-windows --example wallpaper -- show
//! cargo run -p yaw-windows --example wallpaper -- picture <file> [--fit <fit>] [--display <n>]
//!                                                         [--background #RRGGBB]
//! cargo run -p yaw-windows --example wallpaper -- color #RRGGBB [--display <n>]
//! cargo run -p yaw-windows --example wallpaper -- slideshow <folder> [--shuffle] [--interval <seconds>]
//! ```
//!
//! Fits: fill, fit, stretch, tile, center, span. `--display` is an index from `show`; without it the
//! picture (or the color) goes to every display. `--background` is the color around a picture with Fit
//! or Center. The color is one setting for all displays: `color --display` clears that display's
//! picture, and risk test 4 found that Windows then shows an older picture it remembers there, not the
//! color.
//!
//! This changes the real desktop: run it only with the maintainer watching the screen (AGENTS.md).

// A command-line tool reports to its console.
#![allow(clippy::print_stdout, clippy::print_stderr)]

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = win::Desktop::open().and_then(|desktop| match args.as_slice() {
        ["show"] => desktop.show(),
        ["picture", file, rest @ ..] => desktop.picture(file, rest),
        ["color", color, rest @ ..] => desktop.color(color, rest),
        ["slideshow", folder, rest @ ..] => desktop.slideshow(folder, rest),
        _ => Err(USAGE.to_owned()),
    });
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("wallpaper: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(windows)]
const USAGE: &str = "usage: wallpaper show | wallpaper picture <file> [--fit <fit>] [--display <n>] \
                     [--background #RRGGBB] | wallpaper color #RRGGBB [--display <n>] | wallpaper \
                     slideshow <folder> [--shuffle] [--interval <seconds>]";

#[cfg(not(windows))]
fn main() {
    eprintln!("wallpaper: Windows only");
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;

    use windows::Win32::Foundation::COLORREF;
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    };
    use windows::Win32::UI::Shell::{
        DESKTOP_SLIDESHOW_OPTIONS, DESKTOP_WALLPAPER_POSITION, DSO_SHUFFLEIMAGES, DWPOS_CENTER, DWPOS_FILL,
        DWPOS_FIT, DWPOS_SPAN, DWPOS_STRETCH, DWPOS_TILE, DesktopWallpaper, IDesktopWallpaper, IShellItem,
        IShellItemArray, SHCreateItemFromParsingName, SHCreateShellItemArrayFromShellItem,
        SIGDN_DESKTOPABSOLUTEPARSING,
    };
    use windows::core::{HSTRING, PCWSTR, PWSTR, w};

    const FITS: [(&str, DESKTOP_WALLPAPER_POSITION); 6] = [
        ("fill", DWPOS_FILL),
        ("fit", DWPOS_FIT),
        ("stretch", DWPOS_STRETCH),
        ("tile", DWPOS_TILE),
        ("center", DWPOS_CENTER),
        ("span", DWPOS_SPAN),
    ];

    pub struct Desktop(IDesktopWallpaper);

    impl Desktop {
        pub fn open() -> Result<Self, String> {
            // SAFETY: plain COM start-up on this thread, which then only uses this one object.
            unsafe {
                CoInitializeEx(None, COINIT_APARTMENTTHREADED)
                    .ok()
                    .map_err(|e| format!("COM: {e}"))?;
                CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)
                    .map(Self)
                    .map_err(|e| format!("IDesktopWallpaper: {e}"))
            }
        }

        pub fn show(&self) -> Result<(), String> {
            let count = self.count()?;
            println!("displays: {count}");
            for index in 0..count {
                let id = self.monitor(index)?;
                // SAFETY: `id` outlives each call.
                let (rect, picture) = unsafe { (self.0.GetMonitorRECT(&id), self.0.GetWallpaper(&id)) };
                let rect = rect.map_or_else(
                    |e| format!("not attached ({e})"),
                    |r| {
                        format!(
                            "{}x{} at ({}, {})",
                            r.right - r.left,
                            r.bottom - r.top,
                            r.left,
                            r.top
                        )
                    },
                );
                let picture = picture.map_or_else(|e| format!("error ({e})"), take);
                println!("[{index}] {id}\n    area: {rect}\n    picture: {picture:?}");
            }
            // SAFETY: COM calls on an object created on this thread.
            unsafe {
                let all = self
                    .0
                    .GetWallpaper(PCWSTR::null())
                    .map_or_else(|e| format!("error ({e})"), take);
                println!("all displays: {all:?}");
                let fit = self.0.GetPosition().map_err(|e| format!("GetPosition: {e}"))?;
                let name = FITS.iter().find(|(_, f)| *f == fit).map_or("unknown", |(n, _)| n);
                println!("fit: {name} ({})", fit.0);
                let color = self
                    .0
                    .GetBackgroundColor()
                    .map_err(|e| format!("GetBackgroundColor: {e}"))?;
                println!("background color: {}", hex(color));
                let status = self.0.GetStatus().map_err(|e| format!("GetStatus: {e}"))?;
                println!(
                    "status: {} (enabled {}, Windows slideshow {}, disabled by remote session {})",
                    status.0,
                    status.0 & 1 != 0,
                    status.0 & 2 != 0,
                    status.0 & 4 != 0
                );
                let (mut options, mut tick) = (DESKTOP_SLIDESHOW_OPTIONS(0), 0u32);
                match self.0.GetSlideshowOptions(&mut options, &mut tick) {
                    Ok(()) => println!(
                        "slideshow options: shuffle {}, interval {} s",
                        options.0 & DSO_SHUFFLEIMAGES.0 != 0,
                        tick / 1000
                    ),
                    Err(e) => println!("slideshow options: error ({e})"),
                }
                match self.0.GetSlideshow() {
                    Ok(items) => {
                        let count = items.GetCount().unwrap_or(0);
                        for index in 0..count {
                            let path = items
                                .GetItemAt(index)
                                .and_then(|item| item.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING))
                                .map_or_else(|e| format!("error ({e})"), take);
                            println!("slideshow item {index}: {path:?}");
                        }
                        if count == 0 {
                            println!("slideshow items: none");
                        }
                    }
                    Err(e) => println!("slideshow items: none ({e})"),
                }
            }
            Ok(())
        }

        /// Turns Windows' own slideshow on for a folder: used to put a user's slideshow back after a
        /// test (and the start of the snapshot restore in DESIGN.md §5.4).
        pub fn slideshow(&self, folder: &str, rest: &[&str]) -> Result<(), String> {
            let (mut shuffle, mut seconds) = (false, None);
            let mut rest = rest.iter();
            while let Some(flag) = rest.next() {
                match *flag {
                    "--shuffle" => shuffle = true,
                    "--interval" => {
                        let value = rest.next().ok_or("--interval needs seconds")?;
                        seconds = Some(value.parse::<u32>().map_err(|e| format!("--interval: {e}"))?);
                    }
                    _ => return Err(format!("unknown option {flag}")),
                }
            }
            let path = std::path::absolute(folder).map_err(|e| format!("{folder}: {e}"))?;
            if !path.is_dir() {
                return Err(format!("{} is not a folder", path.display()));
            }
            // SAFETY: COM calls on an object created on this thread; the path string outlives them.
            unsafe {
                let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path.as_path()), None)
                    .map_err(|e| format!("folder: {e}"))?;
                let items: IShellItemArray =
                    SHCreateShellItemArrayFromShellItem(&item).map_err(|e| format!("folder: {e}"))?;
                self.0
                    .SetSlideshow(&items)
                    .map_err(|e| format!("SetSlideshow: {e}"))?;
                if let Some(seconds) = seconds {
                    let options = if shuffle {
                        DSO_SHUFFLEIMAGES
                    } else {
                        DESKTOP_SLIDESHOW_OPTIONS(0)
                    };
                    self.0
                        .SetSlideshowOptions(options, seconds.saturating_mul(1000))
                        .map_err(|e| format!("SetSlideshowOptions: {e}"))?;
                }
            }
            println!("slideshow set: {}", path.display());
            Ok(())
        }

        pub fn picture(&self, file: &str, rest: &[&str]) -> Result<(), String> {
            let (mut fit, mut display, mut background) = (None, None, None);
            let mut rest = rest.iter();
            while let Some(flag) = rest.next() {
                let value = rest.next().ok_or_else(|| format!("{flag} needs a value"))?;
                match *flag {
                    "--fit" => {
                        let found = FITS.iter().find(|(n, _)| n == value);
                        fit = Some(
                            found
                                .map(|(_, f)| *f)
                                .ok_or_else(|| format!("unknown fit {value}"))?,
                        );
                    }
                    "--display" => {
                        display = Some(value.parse::<u32>().map_err(|e| format!("--display: {e}"))?)
                    }
                    "--background" => background = Some(parse_color(value)?),
                    _ => return Err(format!("unknown option {flag}")),
                }
            }
            let path = std::path::absolute(file).map_err(|e| format!("{file}: {e}"))?;
            if !path.is_file() {
                return Err(format!("{} is not a file", path.display()));
            }
            let monitor = display.map(|index| self.monitor(index)).transpose()?;
            let monitor_id = monitor.as_ref().map_or(PCWSTR::null(), |id| PCWSTR(id.as_ptr()));
            // SAFETY: `monitor` and the path string outlive the calls.
            unsafe {
                if let Some(color) = background {
                    self.0
                        .SetBackgroundColor(color)
                        .map_err(|e| format!("SetBackgroundColor: {e}"))?;
                }
                if let Some(fit) = fit {
                    self.0.SetPosition(fit).map_err(|e| format!("SetPosition: {e}"))?;
                }
                self.0
                    .SetWallpaper(monitor_id, &HSTRING::from(path.as_path()))
                    .map_err(|e| format!("SetWallpaper: {e}"))?;
            }
            println!("picture set: {}", path.display());
            Ok(())
        }

        pub fn color(&self, color: &str, rest: &[&str]) -> Result<(), String> {
            let color = parse_color(color)?;
            let display = match rest {
                [] => None,
                ["--display", index] => Some(index.parse::<u32>().map_err(|e| format!("--display: {e}"))?),
                _ => return Err(format!("unknown options: {}", rest.join(" "))),
            };
            let monitor = display.map(|index| self.monitor(index)).transpose()?;
            let monitor_id = monitor.as_ref().map_or(PCWSTR::null(), |id| PCWSTR(id.as_ptr()));
            // SAFETY: `monitor` outlives the calls.
            unsafe {
                self.0
                    .SetWallpaper(monitor_id, w!(""))
                    .map_err(|e| format!("SetWallpaper: {e}"))?;
                self.0
                    .SetBackgroundColor(color)
                    .map_err(|e| format!("SetBackgroundColor: {e}"))?;
            }
            println!("color set: {}", hex(color));
            Ok(())
        }

        fn count(&self) -> Result<u32, String> {
            // SAFETY: COM call on an object created on this thread.
            unsafe { self.0.GetMonitorDevicePathCount() }.map_err(|e| format!("display count: {e}"))
        }

        fn monitor(&self, index: u32) -> Result<HSTRING, String> {
            // SAFETY: COM call on an object created on this thread; `take` frees the returned string.
            let id = unsafe { self.0.GetMonitorDevicePathAt(index) }
                .map_err(|e| format!("display {index}: {e}"))?;
            Ok(HSTRING::from(take(id)))
        }
    }

    /// Copies a string that COM allocated and frees it.
    fn take(text: PWSTR) -> String {
        if text.is_null() {
            return String::new();
        }
        // SAFETY: COM returned a valid NUL-terminated string that the caller owns and frees here.
        unsafe {
            let copy = text.to_string().unwrap_or_default();
            CoTaskMemFree(Some(text.0.cast::<c_void>().cast_const()));
            copy
        }
    }

    fn parse_color(text: &str) -> Result<COLORREF, String> {
        let digits = text.strip_prefix('#').filter(|d| d.len() == 6);
        let rgb = digits.and_then(|d| u32::from_str_radix(d, 16).ok());
        let rgb = rgb.ok_or_else(|| format!("not a #RRGGBB color: {text}"))?;
        let (r, g, b) = ((rgb >> 16) & 0xFF, (rgb >> 8) & 0xFF, rgb & 0xFF);
        Ok(COLORREF(r | (g << 8) | (b << 16)))
    }

    fn hex(color: COLORREF) -> String {
        let (r, g, b) = (color.0 & 0xFF, (color.0 >> 8) & 0xFF, (color.0 >> 16) & 0xFF);
        format!("#{r:02X}{g:02X}{b:02X}")
    }
}
