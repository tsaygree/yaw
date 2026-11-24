//! Slideshow refreshes reuse one scan and probe each candidate at most once per message.

use super::*;
use crate::interfaces::{FailureKind, PictureFormat, WebpDecoder};
use crate::state::AppliedBackground;
use std::num::NonZeroU32;

#[derive(Default)]
pub(super) struct Round {
    pub scans: BTreeMap<(PathBuf, bool), Result<Vec<PathBuf>, crate::interfaces::Failure>>,
    pub checked: BTreeSet<PathBuf>,
    /// The content format of every picture header-checked in this message (HDR by content, DESIGN.md §5.3).
    pub formats: BTreeMap<PathBuf, PictureFormat>,
    pub restored: BTreeSet<crate::state::DisplayKey>,
    pub webp: Option<WebpDecoder>,
}

pub(super) fn count(n: usize) -> Option<NonZeroU32> {
    NonZeroU32::new(u32::try_from(n).unwrap_or(u32::MAX))
}

pub(super) fn supported(format: PictureFormat, hdr: bool) -> bool {
    format != PictureFormat::Other && (format != PictureFormat::JpegXr || hdr)
}

impl<T: SystemTheme, W: Wallpaper + DisplayNames, F: PictureFolder + Drawing, S: Store, R: Random>
    Engine<T, W, F, S, R>
{
    /// Windows' WebP decoder, asked at most once per message: a failed ask keeps the last answer (§6.3).
    pub(super) fn webp_answer(&mut self, round: &mut Round) -> WebpDecoder {
        if let Some(answer) = round.webp {
            return answer;
        }
        if let Ok(answer) = self.platform.folder.webp_decoder() {
            self.capabilities.webp = answer;
        }
        round.webp = Some(self.capabilities.webp);
        self.capabilities.webp
    }

    fn webp_problem_shown(&self, at: &BackgroundSetting) -> bool {
        let check = Check::Webp(at.clone());
        self.problems.current().any(|problem| problem.check() == check)
    }

    pub(super) fn desired_background(
        &mut self,
        at: &BackgroundSetting,
        activation: bool,
        next: bool,
        now: Timestamp,
        round: &mut Round,
        outcomes: &mut Outcomes,
    ) -> Option<AppliedBackground> {
        let bg = self.setting_background(at).clone();
        match (bg.source, bg.mode) {
            (Source::None, _) => Some(AppliedBackground::Own),
            (Source::Color, Mode::Single) => Some(AppliedBackground::Color {
                value: bg.color.value,
            }),
            (Source::Picture, Mode::Single) => {
                let path = bg.picture.path?;
                let at = at.clone();
                if slideshow::is_webp(&path) {
                    let answer = self.webp_answer(round);
                    if let Some(problem) = Problem::webp_decoder(at.clone(), answer, NonZeroU32::MIN) {
                        outcomes.record(problem, FailureKind::Lasting);
                        return None;
                    }
                }
                outcomes.clear(Check::Webp(at));
                Some(AppliedBackground::Picture {
                    path,
                    fit: bg.picture.fit,
                    fill: bg.picture.fill,
                })
            }
            (_, Mode::Slideshow) => {
                let webp_back = bg.source == Source::Picture
                    && !self.locked
                    && self.webp_problem_shown(at)
                    && self.webp_answer(round) == WebpDecoder::Works;
                let pos = self.setting_position(at);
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
                    .is_some_and(|v| self.setting_playback(at).skipped.contains(&v.item));
                let refresh = self.setting_playback(at).refreshed.as_ref() != Some(&bg)
                    || activation
                    || next
                    || (due && !self.locked)
                    || (bg.source == Source::Picture && skipped)
                    || webp_back;
                if refresh {
                    self.refresh(at, next || skipped, now, round, outcomes)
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
        at: &BackgroundSetting,
        step: bool,
        now: Timestamp,
        round: &mut Round,
        outcomes: &mut Outcomes,
    ) -> Option<AppliedBackground> {
        let bg = self.setting_background(at).clone();
        if bg.source == Source::Color {
            let pos = self.setting_position(at).color.clone();
            let play = slideshow::Play::from(&bg.color_slideshow);
            let result = if step {
                slideshow::step(&pos, &bg.color_slideshow.colors, play, now, &mut self.random)
            } else if self.locked
                && self.state.last_applied.theme == Some(at.theme)
                && pos
                    .current
                    .as_ref()
                    .is_some_and(|v| bg.color_slideshow.colors.contains(&v.item))
            {
                Ok(pos.clone())
            } else {
                slideshow::show(&pos, &bg.color_slideshow.colors, play, now, &mut self.random)
            };
            let position = result.ok()?;
            let value = position.current.as_ref()?.item;
            self.setting_position_mut(at).color = position;
            self.setting_playback_mut(at).refreshed = Some(bg);
            return Some(AppliedBackground::Color { value });
        }
        let at = at.clone();
        let listed = self.picture_items(&at, round, outcomes)?;
        let mut position = self.setting_position(&at).picture.clone();
        let mut step = step;
        loop {
            let items: Vec<_> = listed
                .iter()
                .filter(|p| !self.setting_playback(&at).skipped.contains(*p))
                .cloned()
                .collect();
            let play = slideshow::Play::from(&bg.picture_slideshow);
            let result = if step {
                slideshow::step(&position, &items, play, now, &mut self.random)
            } else if self.locked
                && self.state.last_applied.theme == Some(at.theme)
                && position.current.as_ref().is_some_and(|v| items.contains(&v.item))
            {
                Ok(position.clone())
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
                    if !round.checked.contains(&path) {
                        round.formats.insert(path.clone(), format);
                    }
                    round.checked.insert(path.clone());
                    self.setting_position_mut(&at).picture = candidate;
                    self.setting_playback_mut(&at).refreshed = Some(bg.clone());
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
                    self.setting_playback_mut(&at).skipped.insert(path);
                    position = candidate;
                    step = true;
                }
            }
        }
    }

    fn picture_items(
        &mut self,
        at: &BackgroundSetting,
        round: &mut Round,
        outcomes: &mut Outcomes,
    ) -> Option<Vec<PathBuf>> {
        let at = at.clone();
        let bg = self.setting_background(&at).clone();
        let folder = bg.picture_slideshow.folder.as_ref()?;
        let key = (folder.clone(), bg.picture_slideshow.include_subfolders);
        if !round.scans.contains_key(&key) {
            round
                .scans
                .insert(key.clone(), self.platform.folder.scan(folder, key.1));
        }
        let files = match round.scans.get(&key)?.clone() {
            Ok(files) => files,
            Err(error) => {
                self.setting_playback_mut(&at).pictures = None;
                outcomes.record(Problem::folder_failure(at.clone(), error.cause), error.kind);
                return None;
            }
        };
        {
            let mut pictures = slideshow::pictures(files, self.capabilities.hdr);
            let answer = if pictures.items.iter().any(|path| slideshow::is_webp(path)) {
                self.webp_answer(round)
            } else {
                WebpDecoder::Works
            };
            if answer != WebpDecoder::Works {
                pictures = pictures.without_webp();
            }
            self.setting_playback_mut(&at)
                .skipped
                .retain(|path| pictures.items.contains(path));
            self.setting_playback_mut(&at).pictures = Some(crate::contract::PictureCount {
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
                Some(n) => {
                    outcomes.record(Problem::HdrNeedsNewerWindows(at.clone(), n), FailureKind::Lasting)
                }
                None => outcomes.clear(Check::Hdr(at.clone())),
            }
            match count(pictures.webp_skipped).and_then(|n| Problem::webp_decoder(at.clone(), answer, n)) {
                Some(problem) => outcomes.record(problem, FailureKind::Lasting),
                None => outcomes.clear(Check::Webp(at.clone())),
            }
            Some(pictures.items)
        }
    }

    pub(super) fn different(&self, theme: Theme) -> bool {
        let settings = match theme {
            Theme::Light => &self.config.light,
            Theme::Dark => &self.config.dark,
        };
        settings.background.mode == Mode::Slideshow
            && match settings.background.source {
                Source::Picture => settings.spread.picture_slideshow == crate::config::Spread::Different,
                Source::Color => settings.spread.color_slideshow == crate::config::Spread::Different,
                Source::None => false,
            }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn shared_cards(
        &mut self,
        theme: Theme,
        followers: &[crate::state::DisplayKey],
        activation: bool,
        next: bool,
        now: Timestamp,
        round: &mut Round,
        outcomes: &mut Outcomes,
    ) -> BTreeMap<crate::state::DisplayKey, AppliedBackground> {
        let at = BackgroundSetting::shared(theme);
        if let Some(members) = &mut self.playback_mut(theme).members {
            members.retain(|d| followers.contains(d));
        }
        let bg = self.background(theme).clone();
        let webp_back = bg.source == Source::Picture
            && !self.locked
            && self.webp_problem_shown(&at)
            && self.webp_answer(round) == WebpDecoder::Works;
        let skipped_card = followers.iter().any(|d| {
            self.state
                .slideshows
                .displays
                .get(d)
                .and_then(|s| match theme {
                    Theme::Light => s.light.picture.current.as_ref(),
                    Theme::Dark => s.dark.picture.current.as_ref(),
                })
                .is_some_and(|v| self.playback(theme).skipped.contains(&v.item))
        });
        let refresh = webp_back
            || self
                .playback(theme)
                .members
                .as_ref()
                .is_none_or(|m| followers.iter().any(|d| !m.contains(d)))
            || self.playback(theme).refreshed.as_ref() != Some(&bg)
            || activation
            || next
            || (!self.locked
                && match bg.source {
                    Source::Picture => slideshow::is_due(
                        &self.position(theme).picture,
                        bg.picture_slideshow.interval_minutes,
                        now,
                    ),
                    _ => slideshow::is_due(
                        &self.position(theme).color.clone(),
                        bg.color_slideshow.interval_minutes,
                        now,
                    ),
                })
            || (bg.source == Source::Picture && skipped_card);
        let members = self.playback(theme).members.clone();
        if bg.source == Source::Color {
            let slots = followers
                .iter()
                .map(|d| {
                    (
                        d.clone(),
                        self.setting_position(&BackgroundSetting {
                            theme,
                            display: Some(d.clone()),
                        })
                        .color
                        .clone(),
                    )
                })
                .collect();
            let shown = self
                .state
                .last_applied
                .backgrounds
                .iter()
                .filter_map(|(d, v)| match v {
                    AppliedBackground::Color { value } => Some((d.clone(), *value)),
                    _ => None,
                })
                .collect();
            let allocation = allocate(
                &self.position(theme).color.clone(),
                &bg.color_slideshow.colors,
                slideshow::Play::from(&bg.color_slideshow),
                followers,
                &slots,
                &shown,
                members.as_ref(),
                next,
                activation,
                self.locked,
                now,
                &mut self.random,
            );
            let Some((dealer, cards, _)) = allocation else {
                return BTreeMap::new();
            };
            self.position_mut(theme).color = dealer;
            for (d, slot) in &cards {
                self.setting_position_mut(&BackgroundSetting {
                    theme,
                    display: Some(d.clone()),
                })
                .color = slot.clone();
            }
            self.playback_mut(theme).members = Some(followers.iter().cloned().collect());
            self.playback_mut(theme).refreshed = Some(bg);
            return cards
                .into_iter()
                .filter_map(|(d, s)| {
                    Some((
                        d,
                        AppliedBackground::Color {
                            value: s.current?.item,
                        },
                    ))
                })
                .collect();
        }
        let listed = if refresh {
            match self.picture_items(&at, round, outcomes) {
                Some(v) => v,
                None => return BTreeMap::new(),
            }
        } else {
            followers
                .iter()
                .filter_map(|d| self.state.slideshows.displays.get(d))
                .filter_map(|s| match theme {
                    Theme::Light => s.light.picture.current.as_ref(),
                    Theme::Dark => s.dark.picture.current.as_ref(),
                })
                .map(|v| v.item.clone())
                .chain(
                    self.position(theme)
                        .picture
                        .current
                        .iter()
                        .map(|v| v.item.clone()),
                )
                .collect()
        };
        let play = slideshow::Play::from(&bg.picture_slideshow);
        let slots: Cards<PathBuf> = followers
            .iter()
            .map(|d| {
                (
                    d.clone(),
                    self.setting_position(&BackgroundSetting {
                        theme,
                        display: Some(d.clone()),
                    })
                    .picture
                    .clone(),
                )
            })
            .collect();
        let shown: BTreeMap<_, PathBuf> = self
            .state
            .last_applied
            .backgrounds
            .iter()
            .filter_map(|(d, v)| match v {
                AppliedBackground::Picture { path, .. } => Some((d.clone(), path.clone())),
                _ => None,
            })
            .collect();
        // One allocation; a lasting refusal replaces only the refused card (§6.3).
        let mut allocation = None;
        loop {
            let (dealer, mut cards, mut retained) = match allocation.take() {
                Some(current) => current,
                None => {
                    let items = self.playable(theme, &listed);
                    let Some(dealt) = allocate(
                        &self.position(theme).picture.clone(),
                        &items,
                        play,
                        followers,
                        &slots,
                        &shown,
                        members.as_ref(),
                        next,
                        activation,
                        self.locked,
                        now,
                        &mut self.random,
                    ) else {
                        outcomes.record(Problem::FolderEmpty(at.clone()), FailureKind::Lasting);
                        return BTreeMap::new();
                    };
                    dealt
                }
            };
            let mut refused = Vec::new();
            let mut instant = None;
            for d in followers {
                let Some(current) = cards.get(d).and_then(|s| s.current.as_ref()) else {
                    continue;
                };
                if self.playback(theme).skipped.contains(&current.item) {
                    instant = Some(current.at);
                    refused.push(d.clone());
                    continue;
                }
                if round.checked.contains(&current.item) {
                    continue;
                }
                match self.platform.folder.check(&current.item) {
                    Ok(format) if supported(format, self.capabilities.hdr) => {
                        round.checked.insert(current.item.clone());
                        round.formats.insert(current.item.clone(), format);
                    }
                    Err(error) if error.kind == FailureKind::ShortLived => {
                        outcomes.wallpaper(&at, error);
                        return BTreeMap::new();
                    }
                    _ => {
                        self.playback_mut(theme).skipped.insert(current.item.clone());
                        instant = Some(current.at);
                        refused.push(d.clone());
                    }
                }
            }
            let Some(instant) = instant else {
                self.position_mut(theme).picture = dealer;
                for (d, slot) in &cards {
                    self.setting_position_mut(&BackgroundSetting {
                        theme,
                        display: Some(d.clone()),
                    })
                    .picture = slot.clone();
                }
                self.playback_mut(theme).members = Some(followers.iter().cloned().collect());
                self.playback_mut(theme).refreshed = Some(bg.clone());
                outcomes.clear(Check::Folder(at));
                return cards
                    .into_iter()
                    .filter_map(|(d, s)| {
                        Some((
                            d,
                            AppliedBackground::Picture {
                                path: s.current?.item,
                                fit: bg.picture_slideshow.fit,
                                fill: bg.picture_slideshow.fill,
                            },
                        ))
                    })
                    .collect();
            };
            // Every card kept from before is refused: the ordinary rules allocate again.
            if !retained.is_empty() && retained.iter().all(|d| refused.contains(d)) {
                continue;
            }
            // Otherwise the dealer, as the allocation left it, replaces only the refused cards.
            retained.retain(|d| !refused.contains(d));
            let items = self.playable(theme, &listed);
            let kept: Vec<_> = followers
                .iter()
                .filter(|d| !refused.contains(*d))
                .filter_map(|d| cards.get(d)?.current.as_ref().map(|v| v.item.clone()))
                .collect();
            let Ok(dealt) = slideshow::deal(
                &dealer,
                &items,
                play,
                instant,
                &mut self.random,
                &kept,
                refused.len(),
            ) else {
                outcomes.record(Problem::FolderEmpty(at.clone()), FailureKind::Lasting);
                return BTreeMap::new();
            };
            for (d, item) in refused.into_iter().zip(dealt.cards) {
                cards.insert(
                    d,
                    crate::state::SlideshowState {
                        current: Some(crate::state::Shown { item, at: instant }),
                        bag: Vec::new(),
                    },
                );
            }
            allocation = Some((dealt.position, cards, retained));
        }
    }

    /// The listed pictures that are not skipped, as of now.
    fn playable(&self, theme: Theme, listed: &[PathBuf]) -> Vec<PathBuf> {
        listed
            .iter()
            .filter(|p| !self.playback(theme).skipped.contains(*p))
            .cloned()
            .collect()
    }

    pub(super) fn skipped_outcome(&self, at: &BackgroundSetting, outcomes: &mut Outcomes) {
        let bg = self.setting_background(at);
        if bg.source == Source::Picture && bg.mode == Mode::Slideshow {
            let at = at.clone();
            match count(self.setting_playback(&at).skipped.len()) {
                Some(n) => outcomes.record(Problem::PicturesSkipped(at, n), FailureKind::Lasting),
                None => outcomes.clear(Check::Picture(at)),
            }
        }
    }
}

type Cards<T> = BTreeMap<crate::state::DisplayKey, crate::state::SlideshowState<T>>;

#[allow(clippy::too_many_arguments)]
fn allocate<T: slideshow::Item>(
    position: &crate::state::SlideshowState<T>,
    items: &[T],
    play: slideshow::Play,
    followers: &[crate::state::DisplayKey],
    slots: &Cards<T>,
    shown: &BTreeMap<crate::state::DisplayKey, T>,
    members: Option<&BTreeSet<crate::state::DisplayKey>>,
    next: bool,
    activation: bool,
    locked: bool,
    now: Timestamp,
    random: &mut impl Random,
) -> Option<(
    crate::state::SlideshowState<T>,
    Cards<T>,
    BTreeSet<crate::state::DisplayKey>,
)> {
    let mut kept: Cards<T> = slots
        .iter()
        .filter(|(d, s)| {
            members.is_none_or(|m| m.contains(*d))
                && s.current.as_ref().is_some_and(|c| {
                    items.contains(&c.item) && position.current.as_ref().is_some_and(|p| p.at == c.at)
                })
        })
        .map(|(d, s)| (d.clone(), s.clone()))
        .collect();
    let due = slideshow::is_due(position, play.interval, now);
    if kept.is_empty()
        && !due
        && let Some(current) = &position.current
        && items.contains(&current.item)
        && let Some(d) = followers.iter().find(|d| shown.get(*d) == Some(&current.item))
    {
        kept.insert(
            d.clone(),
            crate::state::SlideshowState {
                current: Some(current.clone()),
                bag: Vec::new(),
            },
        );
    }
    let full = next || position.current.is_none() || kept.is_empty() || (due && (!locked || activation));
    if full {
        kept.clear();
    }
    let at = if full { now } else { position.current.as_ref()?.at };
    let retained: BTreeSet<_> = kept.keys().cloned().collect();
    let values: Vec<_> = kept
        .values()
        .filter_map(|s| s.current.as_ref().map(|v| v.item.clone()))
        .collect();
    let joiners: Vec<_> = followers
        .iter()
        .filter(|d| !kept.contains_key(*d))
        .cloned()
        .collect();
    let dealt = slideshow::deal(position, items, play, at, random, &values, joiners.len()).ok()?;
    for (d, item) in joiners.into_iter().zip(dealt.cards) {
        kept.insert(
            d,
            crate::state::SlideshowState {
                current: Some(crate::state::Shown { item, at }),
                bag: Vec::new(),
            },
        );
    }
    Some((dealt.position, kept, retained))
}
