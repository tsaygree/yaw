//! Pure native dialog descriptions and redacted diagnostic text.
use crate::appearance::Theme;
use crate::config::Config;
use crate::contract::{ProblemPlace, Snapshot};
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
