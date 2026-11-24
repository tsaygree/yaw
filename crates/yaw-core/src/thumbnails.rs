//! Pure folder previews, current-picture preview images and their wire payloads.
use crate::appearance::Theme;
use crate::config::{Background, Mode, Source};
use crate::contract::{Current, PictureCount, PreviewImage, Snapshot, Thumbnail, Thumbnails};
use crate::engine::Capabilities;
use crate::interfaces::WebpDecoder;
use std::path::PathBuf;
/// Pictures per folder preview.
pub const COUNT: usize = 6;
/// Thumbnail edge in pixels.
pub const SIZE: u32 = 128;
/// Edge of a current picture's preview image box: twice the window's 208-pixel preview, so it stays
/// sharp up to 200 % scaling (DESIGN.md §4.3).
pub const PREVIEW_SIZE: u32 = 416;

/// One theme's current picture to preview: what a decode depends on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CurrentPicture {
    pub theme: Theme,
    pub path: PathBuf,
}

/// The current pictures a snapshot asks preview images for, Light then Dark: a theme whose current
/// background is a picture of a listed format under the snapshot's capabilities, single or slideshow.
pub fn current_pictures(snapshot: &Snapshot) -> [Option<CurrentPicture>; 2] {
    [(Theme::Light, &snapshot.light), (Theme::Dark, &snapshot.dark)].map(|(theme, view)| {
        match &view.current {
            Current::Picture { path, .. }
                if !pictures(vec![path.clone()], snapshot.capabilities).is_empty() =>
            {
                Some(CurrentPicture {
                    theme,
                    path: path.clone(),
                })
            }
            _ => None,
        }
    })
}

/// The `preview` payload for `current`; missing bytes give no image.
pub fn preview_image(current: &CurrentPicture, bytes: Option<Vec<u8>>) -> PreviewImage {
    PreviewImage {
        theme: current.theme,
        path: current.path.clone(),
        image: bytes.map(|bytes| data_url(&bytes)),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
/// One theme's preview identity: what a scan depends on.
pub struct Preview {
    pub theme: Theme,
    pub folder: PathBuf,
    pub include_subfolders: bool,
    pub capabilities: Capabilities,
    pub count: Option<PictureCount>,
}
/// The previews a snapshot asks for, Light then Dark: picture slideshows with a folder only.
pub fn wanted(snapshot: &Snapshot) -> [Option<Preview>; 2] {
    [
        (Theme::Light, &snapshot.config.light.background, &snapshot.light),
        (Theme::Dark, &snapshot.config.dark.background, &snapshot.dark),
    ]
    .map(|(theme, bg, view)| {
        if bg.source != Source::Picture || bg.mode != Mode::Slideshow {
            return None;
        }
        bg.picture_slideshow.folder.as_ref().map(|folder| Preview {
            theme,
            folder: folder.clone(),
            include_subfolders: bg.picture_slideshow.include_subfolders,
            capabilities: snapshot.capabilities,
            count: view.pictures,
        })
    })
}
/// A display's own background of `theme` in the snapshot's configuration.
fn own_background<'a>(
    snapshot: &'a Snapshot,
    key: &crate::state::DisplayKey,
    theme: Theme,
) -> Option<&'a Background> {
    let entry = snapshot.config.displays.get(key)?;
    match theme {
        Theme::Light => entry.light.as_ref(),
        Theme::Dark => entry.dark.as_ref(),
    }
    .map(|own| &own.background)
}

/// Each theme's folder previews, Light then Dark: the column's picture slideshow folder (as `wanted`), then each
/// listed display's own picture slideshow folder in `snapshot.displays` order, without repeating a
/// (folder, include_subfolders) pair. An own entry's `count` is that display's `pictures`.
pub fn wanted_lists(snapshot: &Snapshot) -> [Vec<Preview>; 2] {
    let [light, dark] = wanted(snapshot);
    [(Theme::Light, light), (Theme::Dark, dark)].map(|(theme, column)| {
        let mut list: Vec<Preview> = column.into_iter().collect();
        for view in &snapshot.displays {
            let Some(bg) = own_background(snapshot, &view.key, theme) else {
                continue;
            };
            if bg.source != Source::Picture || bg.mode != Mode::Slideshow {
                continue;
            }
            let Some(folder) = &bg.picture_slideshow.folder else {
                continue;
            };
            let include_subfolders = bg.picture_slideshow.include_subfolders;
            if list
                .iter()
                .any(|seen| seen.folder == *folder && seen.include_subfolders == include_subfolders)
            {
                continue;
            }
            let own = match theme {
                Theme::Light => &view.light,
                Theme::Dark => &view.dark,
            };
            list.push(Preview {
                theme,
                folder: folder.clone(),
                include_subfolders,
                capabilities: snapshot.capabilities,
                count: own.pictures,
            });
        }
        list
    })
}

/// Each theme's current pictures to preview, Light then Dark: the column's current picture (as `current_pictures`),
/// then each listed display's current picture in `snapshot.displays` order (own or follower), without repeating a
/// path; only pictures of a listed format under the snapshot's capabilities.
pub fn current_picture_lists(snapshot: &Snapshot) -> [Vec<CurrentPicture>; 2] {
    [(Theme::Light, &snapshot.light), (Theme::Dark, &snapshot.dark)].map(|(theme, column)| {
        let mut list: Vec<CurrentPicture> = Vec::new();
        let views =
            std::iter::once(&column.current).chain(snapshot.displays.iter().map(|view| match theme {
                Theme::Light => &view.light.current,
                Theme::Dark => &view.dark.current,
            }));
        for current in views {
            let Current::Picture { path, .. } = current else {
                continue;
            };
            if list.iter().any(|seen| seen.path == *path)
                || pictures(vec![path.clone()], snapshot.capabilities).is_empty()
            {
                continue;
            }
            list.push(CurrentPicture {
                theme,
                path: path.clone(),
            });
        }
        list
    })
}

/// The first [`COUNT`] pictures of a scan, by the engine's slideshow rules; never shuffled.
pub fn pictures(paths: Vec<PathBuf>, capabilities: Capabilities) -> Vec<PathBuf> {
    let mut filtered = crate::slideshow::pictures(paths, capabilities.hdr);
    if capabilities.webp != WebpDecoder::Works {
        filtered = filtered.without_webp();
    }
    filtered.items.into_iter().take(COUNT).collect()
}
/// The `thumbnails` payload for `preview`, keeping the given order; missing bytes give no image.
pub fn payload(preview: &Preview, pictures: Vec<(PathBuf, Option<Vec<u8>>)>) -> Thumbnails {
    Thumbnails {
        theme: preview.theme,
        folder: preview.folder.clone(),
        include_subfolders: preview.include_subfolders,
        pictures: pictures
            .into_iter()
            .map(|(path, bytes)| Thumbnail {
                hdr: path
                    .extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|s| s.eq_ignore_ascii_case(crate::slideshow::HDR_EXTENSION)),
                path,
                image: bytes.map(|bytes| data_url(&bytes)),
            })
            .collect(),
    }
}
/// PNG bytes as a `data:` URL with standard base64 (RFC 4648, padded).
pub fn data_url(bytes: &[u8]) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::from("data:image/png;base64,");
    for chunk in bytes.chunks(3) {
        let mut iter = chunk.iter().copied();
        let a = iter.next().unwrap_or(0);
        let b = iter.next();
        let c = iter.next();
        let indexes = [
            a >> 2,
            ((a & 3) << 4) | (b.unwrap_or(0) >> 4),
            ((b.unwrap_or(0) & 15) << 2) | (c.unwrap_or(0) >> 6),
            c.unwrap_or(0) & 63,
        ];
        for (i, value) in indexes.into_iter().enumerate() {
            if (i == 2 && b.is_none()) || (i == 3 && c.is_none()) {
                out.push('=');
            } else if let Some(ch) = ALPHABET.get(usize::from(value)) {
                out.push(char::from(*ch));
            }
        }
    }
    out
}
