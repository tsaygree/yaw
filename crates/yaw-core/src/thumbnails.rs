//! Pure folder previews, current-picture preview images and their wire payloads.
use crate::appearance::Theme;
use crate::config::{Mode, Source};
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
