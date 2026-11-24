//! Pure native dialog descriptions and redacted diagnostic text.
use crate::appearance::Theme;
use crate::config::Config;
use crate::contract::{ProblemPlace, Snapshot};
use crate::state::DisplayKey;
use std::path::PathBuf;

/// What Copy details shows instead of a configured picture path (DESIGN.md §4.5).
pub const PICTURE_PLACEHOLDER: &str = "<picture>";
/// What Copy details shows instead of a configured slideshow folder.
pub const FOLDER_PLACEHOLDER: &str = "<folder>";
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
/// Which dialog a Browse request opens.
pub enum Dialog {
    Picture,
    Folder,
}
#[derive(Debug, Clone, PartialEq, Eq)]
/// A dialog's title, file filter (name, patterns) and start folder.
pub struct DialogSpec {
    pub title: String,
    pub filter: Option<(String, String)>,
    pub start: Option<PathBuf>,
}
/// The dialog for `theme`: picture dialogs start in the stored picture's folder, folder dialogs in
/// the stored slideshow folder; nothing is read from disk.
pub fn dialog(config: &Config, theme: Theme, kind: Dialog) -> DialogSpec {
    let (name, bg) = match theme {
        Theme::Light => ("Light", &config.light.background),
        Theme::Dark => ("Dark", &config.dark.background),
    };
    match kind {
        Dialog::Picture => DialogSpec {
            title: format!("Choose a picture for {name}"),
            filter: Some((
                "Pictures".into(),
                crate::slideshow::PICTURE_EXTENSIONS
                    .iter()
                    .copied()
                    .chain(std::iter::once(crate::slideshow::HDR_EXTENSION))
                    .map(|ext| format!("*.{ext}"))
                    .collect::<Vec<_>>()
                    .join(";"),
            )),
            start: bg
                .picture
                .path
                .as_ref()
                .and_then(|path| path.parent())
                .map(Into::into),
        },
        Dialog::Folder => DialogSpec {
            title: format!("Choose a folder for the {name} slideshow"),
            filter: None,
            start: bg.picture_slideshow.folder.clone(),
        },
    }
}
/// The dialog for a display's own `theme` settings: the shared dialog's filter; titles
/// "Choose a picture for Light on display 2" / "Choose a folder for the Light slideshow on display 2" (the listed
/// number from `snapshot.displays`), "... on this display" when the key isn't listed; start folder from the own
/// picture's folder / the own slideshow folder, None without own settings.
pub fn display_dialog(snapshot: &Snapshot, key: &DisplayKey, theme: Theme, kind: Dialog) -> DialogSpec {
    let name = match theme {
        Theme::Light => "Light",
        Theme::Dark => "Dark",
    };
    let display = snapshot
        .displays
        .iter()
        .find(|view| view.key == *key)
        .map_or_else(
            || "this display".to_string(),
            |view| format!("display {}", view.number),
        );
    let own = snapshot
        .config
        .displays
        .get(key)
        .and_then(|entry| match theme {
            Theme::Light => entry.light.as_ref(),
            Theme::Dark => entry.dark.as_ref(),
        })
        .map(|own| &own.background);
    let shared = dialog(&snapshot.config, theme, kind);
    match kind {
        Dialog::Picture => DialogSpec {
            title: format!("Choose a picture for {name} on {display}"),
            filter: shared.filter,
            start: own
                .and_then(|bg| bg.picture.path.as_ref())
                .and_then(|path| path.parent())
                .map(Into::into),
        },
        Dialog::Folder => DialogSpec {
            title: format!("Choose a folder for the {name} slideshow on {display}"),
            filter: shared.filter,
            start: own.and_then(|bg| bg.picture_slideshow.folder.clone()),
        },
    }
}
/// The Copy details text (F11): version, Windows build, problems and the settings with every
/// configured path replaced by a placeholder.
pub fn details(snapshot: &Snapshot, build: Option<u32>) -> String {
    let mut config = snapshot.config.clone();
    let backgrounds = [&mut config.light.background, &mut config.dark.background]
        .into_iter()
        .chain(config.displays.values_mut().flat_map(|display| {
            [&mut display.light, &mut display.dark]
                .into_iter()
                .filter_map(|theme| theme.as_mut().map(|theme| &mut theme.background))
        }));
    for bg in backgrounds {
        if bg.picture.path.is_some() {
            bg.picture.path = Some(PICTURE_PLACEHOLDER.into());
        }
        if bg.picture_slideshow.folder.is_some() {
            bg.picture_slideshow.folder = Some(FOLDER_PLACEHOLDER.into());
        }
    }
    let build = build.map_or_else(|| "unknown".into(), |n| n.to_string());
    let mut text = format!("YAW {}\nWindows build {build}\n\n", snapshot.version);
    if snapshot.problems.is_empty() {
        text.push_str("Problems: none\n");
    } else {
        text.push_str("Problems:\n");
        for problem in &snapshot.problems {
            let place = match &problem.at {
                ProblemPlace::Schedule => "Schedule".into(),
                ProblemPlace::StartWithWindows => "Start with Windows".into(),
                ProblemPlace::Window => "Notice".into(),
                ProblemPlace::Background { theme, display } => {
                    let name = match theme {
                        Theme::Light => "Light",
                        Theme::Dark => "Dark",
                    };
                    display.as_ref().map_or_else(
                        || format!("{name} background"),
                        |key| format!("{name} background, display {key}"),
                    )
                }
            };
            text.push_str(&format!("- {place}: {}\n", problem.text));
        }
    }
    text.push_str("\nSettings:\n");
    text.push_str(
        config
            .to_json()
            .unwrap_or_else(|_| "{}".into())
            .trim_end_matches('\n'),
    );
    text.push('\n');
    text
}
