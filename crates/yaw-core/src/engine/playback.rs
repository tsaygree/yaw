//! Slideshow refreshes reuse one scan and probe each candidate at most once per message.

use super::*;
use crate::interfaces::{FailureKind, PictureFormat};
use crate::state::AppliedBackground;
use std::num::NonZeroU32;

#[derive(Default)]
pub(super) struct Round {
    pub scan: Option<Vec<PathBuf>>,
    pub checked: BTreeSet<PathBuf>,
    pub restored: BTreeSet<crate::state::DisplayKey>,
}

pub(super) fn count(n: usize) -> Option<NonZeroU32> {
    NonZeroU32::new(u32::try_from(n).unwrap_or(u32::MAX))
}

pub(super) fn supported(format: PictureFormat, hdr: bool) -> bool {
    format != PictureFormat::Other && (format != PictureFormat::JpegXr || hdr)
}

impl<T: SystemTheme, W: Wallpaper, F: PictureFolder, S: Store, R: Random> Engine<T, W, F, S, R> {
    pub(super) fn desired_background(
        &mut self,
        theme: Theme,
        activation: bool,
        next: bool,
        now: Timestamp,
        round: &mut Round,
        outcomes: &mut Outcomes,
    ) -> Option<AppliedBackground> {
        let bg = self.background(theme).clone();
        match (bg.source, bg.mode) {
            (Source::None, _) => Some(AppliedBackground::Own),
            (Source::Color, Mode::Single) => Some(AppliedBackground::Color {
                value: bg.color.value,
            }),
            (Source::Picture, Mode::Single) => bg.picture.path.map(|path| AppliedBackground::Picture {
                path,
                fit: bg.picture.fit,
                fill: bg.picture.fill,
            }),
            (_, Mode::Slideshow) => {
                let pos = self.position(theme);
                let due = match bg.source {
                    Source::Picture => {
                        slideshow::is_due(&pos.picture, bg.picture_slideshow.interval_minutes, now)
                    }
                    _ => slideshow::is_due(&pos.color, bg.color_slideshow.interval_minutes, now),
                };
                let skipped = pos
                    .picture
                    .current
                    .as_ref()
                    .is_some_and(|v| self.playback(theme).skipped.contains(&v.item));
                let refresh = self.playback(theme).refreshed.as_ref() != Some(&bg)
                    || activation
                    || next
                    || (due && !self.locked)
                    || (bg.source == Source::Picture && skipped);
                if refresh {
                    self.refresh(theme, next || skipped, now, round, outcomes)
                } else {
                    match bg.source {
                        Source::Picture => pos.picture.current.as_ref().map(|v| AppliedBackground::Picture {
                            path: v.item.clone(),
                            fit: bg.picture_slideshow.fit,
                            fill: bg.picture_slideshow.fill,
                        }),
                        _ => pos
                            .color
                            .current
                            .as_ref()
                            .map(|v| AppliedBackground::Color { value: v.item }),
                    }
                }
            }
        }
    }

    pub(super) fn refresh(
        &mut self,
        theme: Theme,
        step: bool,
        now: Timestamp,
        round: &mut Round,
        outcomes: &mut Outcomes,
    ) -> Option<AppliedBackground> {
        let bg = self.background(theme).clone();
        if bg.source == Source::Color {
            let pos = self.position(theme).color.clone();
            let play = slideshow::Play::from(&bg.color_slideshow);
            let result = if step {
                slideshow::step(&pos, &bg.color_slideshow.colors, play, now, &mut self.random)
            } else {
                slideshow::show(&pos, &bg.color_slideshow.colors, play, now, &mut self.random)
            };
            let position = result.ok()?;
            let value = position.current.as_ref()?.item;
            self.position_mut(theme).color = position;
            self.playback_mut(theme).refreshed = Some(bg);
            return Some(AppliedBackground::Color { value });
        }
        let at = BackgroundSetting::shared(theme);
        let folder = bg.picture_slideshow.folder.as_ref()?;
        if round.scan.is_none() {
            match self
                .platform
                .folder
                .scan(folder, bg.picture_slideshow.include_subfolders)
            {
                Err(error) => {
                    self.playback_mut(theme).pictures = None;
                    outcomes.record(Problem::folder_failure(at, error.cause), error.kind);
                    return None;
                }
                Ok(files) => {
                    self.playback_mut(theme)
                        .skipped
                        .retain(|path| files.contains(path));
                    let pictures = slideshow::pictures(files, self.capabilities.hdr);
                    self.playback_mut(theme).pictures = Some(crate::contract::PictureCount {
                        pictures: u32::try_from(pictures.items.len()).unwrap_or(u32::MAX),
                        hdr: u32::try_from(
                            pictures
                                .items
                                .iter()
                                .filter(|path| {
                                    path.extension()
                                        .is_some_and(|ext| ext.eq_ignore_ascii_case("jxr"))
                                })
                                .count(),
                        )
                        .unwrap_or(u32::MAX),
                    });
                    match count(pictures.hdr_skipped) {
                        Some(n) => outcomes
                            .record(Problem::HdrNeedsNewerWindows(at.clone(), n), FailureKind::Lasting),
                        None => outcomes.clear(Check::Hdr(at.clone())),
                    }
                    round.scan = Some(pictures.items);
                }
            }
        }
        let mut position = self.position(theme).picture.clone();
        let mut step = step;
        loop {
            let items: Vec<_> = round
                .scan
                .iter()
                .flatten()
                .filter(|p| !self.playback(theme).skipped.contains(*p))
                .cloned()
                .collect();
            let play = slideshow::Play::from(&bg.picture_slideshow);
            let result = if step {
                slideshow::step(&position, &items, play, now, &mut self.random)
            } else {
                slideshow::show(&position, &items, play, now, &mut self.random)
            };
            let Ok(candidate) = result else {
                outcomes.record(Problem::FolderEmpty(at), FailureKind::Lasting);
                return None;
            };
            let path = candidate.current.as_ref()?.item.clone();
            let checked = if round.checked.contains(&path) {
                Ok(PictureFormat::Jpeg)
            } else {
                self.platform.folder.check(&path)
            };
            match checked {
                Ok(format) if supported(format, self.capabilities.hdr) => {
                    round.checked.insert(path.clone());
                    self.position_mut(theme).picture = candidate;
                    self.playback_mut(theme).refreshed = Some(bg.clone());
                    outcomes.clear(Check::Folder(at));
                    return Some(AppliedBackground::Picture {
                        path,
                        fit: bg.picture_slideshow.fit,
                        fill: bg.picture_slideshow.fill,
                    });
                }
                Err(error) if error.kind == FailureKind::ShortLived => {
                    outcomes.wallpaper(&at, error);
                    return None;
                }
                _ => {
                    self.playback_mut(theme).skipped.insert(path);
                    position = candidate;
                    step = true;
                }
            }
        }
    }

    pub(super) fn skipped_outcome(&self, theme: Theme, outcomes: &mut Outcomes) {
        let bg = self.background(theme);
        if bg.source == Source::Picture && bg.mode == Mode::Slideshow {
            let at = BackgroundSetting::shared(theme);
            match count(self.playback(theme).skipped.len()) {
                Some(n) => outcomes.record(Problem::PicturesSkipped(at, n), FailureKind::Lasting),
                None => outcomes.clear(Check::Picture(at)),
            }
        }
    }
}
