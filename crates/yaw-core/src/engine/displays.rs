//! The Displays list (DESIGN.md §6.7, §9.5): Customize, Use the settings above again, Undo, and what each
//! listed display shows.

use super::*;
use crate::appearance::Fit;
use crate::config::{DisplaySettings, DisplayTheme};
use crate::contract::{Current, DisplaySize, DisplayThemeView, DisplayView};
use crate::state::DisplayKey;

/// The own settings Use the settings above again dropped last, kept in memory for Undo.
pub(super) struct Dropped {
    key: DisplayKey,
    theme: Theme,
    settings: DisplayTheme,
    /// The entry's name, when dropping the settings removed the entry.
    removed: Option<Option<String>>,
}

fn own_theme(entry: &DisplaySettings, theme: Theme) -> &Option<DisplayTheme> {
    match theme {
        Theme::Light => &entry.light,
        Theme::Dark => &entry.dark,
    }
}

fn own_theme_mut(entry: &mut DisplaySettings, theme: Theme) -> &mut Option<DisplayTheme> {
    match theme {
        Theme::Light => &mut entry.light,
        Theme::Dark => &mut entry.dark,
    }
}

/// What a background shows from its position, by the window's rules: a slideshow position that is no longer
/// listed shows nothing.
pub(super) fn current_of(bg: &Background, pos: &ThemeSlideshows) -> Current {
    match (bg.source, bg.mode) {
        (Source::None, _) => Current::Own,
        (Source::Color, Mode::Single) => Current::Color {
            value: bg.color.value,
        },
        (Source::Picture, Mode::Single) => {
            bg.picture
                .path
                .as_ref()
                .map_or(Current::Nothing, |path| Current::Picture {
                    path: path.clone(),
                    fit: bg.picture.fit,
                    fill: bg.picture.fill,
                })
        }
        (Source::Color, Mode::Slideshow) => pos
            .color
            .current
            .as_ref()
            .filter(|shown| bg.color_slideshow.colors.contains(&shown.item))
            .map_or(Current::Nothing, |shown| Current::Color { value: shown.item }),
        (Source::Picture, Mode::Slideshow) => pos
            .picture
            .current
            .as_ref()
            .filter(|shown| in_folder(bg, &shown.item))
            .map_or(Current::Nothing, |shown| Current::Picture {
                path: shown.item.clone(),
                fit: bg.picture_slideshow.fit,
                fill: bg.picture_slideshow.fill,
            }),
    }
}

/// Whether a picture lies in the slideshow's folder (directly, or below it with subfolders), by its path alone.
fn in_folder(bg: &Background, picture: &std::path::Path) -> bool {
    bg.picture_slideshow.folder.as_ref().is_some_and(|folder| {
        if bg.picture_slideshow.include_subfolders {
            picture != folder.as_path() && picture.starts_with(folder)
        } else {
            picture.parent() == Some(folder.as_path())
        }
    })
}

/// The own settings Customize gives a display: a copy of the shared settings with a Span fit (single picture or
/// slideshow) as Fill, since a display with its own settings never spans (DESIGN.md §5.3, §6.7).
fn own_copy(shared: &Background) -> Background {
    let mut copy = shared.clone();
    for fit in [&mut copy.picture.fit, &mut copy.picture_slideshow.fit] {
        if *fit == Fit::Span {
            *fit = Fit::Fill;
        }
    }
    copy
}

impl<T: SystemTheme, W: Wallpaper + DisplayNames, F: PictureFolder + Drawing, S: Store, R: Random>
    Engine<T, W, F, S, R>
{
    fn has_own(&self, key: &DisplayKey, theme: Theme) -> bool {
        self.config
            .displays
            .get(key)
            .is_some_and(|entry| own_theme(entry, theme).is_some())
    }

    /// Give a listed display its own copy of the theme's shared settings (a Span fit as Fill), seeding its
    /// slideshow position so it goes on showing what it showed.
    pub(super) fn customize(&mut self, key: DisplayKey, theme: Theme) {
        let place = self
            .layout
            .as_ref()
            .and_then(|layout| layout.iter().find(|place| place.key == key));
        let reported = place.and_then(|place| place.name.clone());
        if (place.is_none() && !self.config.displays.contains_key(&key)) || self.has_own(&key, theme) {
            return;
        }
        let shared = self.background(theme).clone();
        if shared.mode == Mode::Slideshow
            && shared.source != Source::None
            && self.follower_card(&key, theme).is_none()
        {
            let position = self.position(theme).clone();
            let slot = self.setting_position_mut(&BackgroundSetting {
                theme,
                display: Some(key.clone()),
            });
            match shared.source {
                Source::Picture => slot.picture = position.picture,
                _ => slot.color = position.color,
            }
        }
        let mut config = self.config.clone();
        let entry = config.displays.entry(key).or_insert(DisplaySettings {
            name: None,
            light: None,
            dark: None,
        });
        if reported.is_some() {
            entry.name = reported;
        }
        *own_theme_mut(entry, theme) = Some(DisplayTheme {
            background: own_copy(&shared),
        });
        self.replace_config(config);
    }

    /// Drop a display's own settings of a theme (and an entry left without own settings), keeping them for Undo.
    pub(super) fn use_shared(&mut self, key: DisplayKey, theme: Theme) {
        let mut config = self.config.clone();
        let Some(entry) = config.displays.get_mut(&key) else {
            return;
        };
        let Some(settings) = own_theme_mut(entry, theme).take() else {
            return;
        };
        let removed = if entry.light.is_none() && entry.dark.is_none() {
            config.displays.remove(&key).map(|entry| entry.name)
        } else {
            None
        };
        self.dropped = Some(Dropped {
            key,
            theme,
            settings,
            removed,
        });
        self.replace_config(config);
    }

    /// Bring back the settings Use the settings above again dropped last, once.
    pub(super) fn undo_use_shared(&mut self, key: DisplayKey, theme: Theme) {
        if !self
            .dropped
            .as_ref()
            .is_some_and(|dropped| dropped.key == key && dropped.theme == theme)
            || self.has_own(&key, theme)
        {
            return;
        }
        let Some(dropped) = self.dropped.take() else {
            return;
        };
        let mut config = self.config.clone();
        let entry = config.displays.entry(key).or_insert(DisplaySettings {
            name: dropped.removed.flatten(),
            light: None,
            dark: None,
        });
        *own_theme_mut(entry, theme) = Some(dropped.settings);
        self.replace_config(config);
    }

    /// The card a connected follower of a Different shared slideshow shows, when its slot holds a valid card.
    fn follower_card(&self, key: &DisplayKey, theme: Theme) -> Option<Current> {
        let layout = self.layout.as_ref()?;
        if !layout.iter().any(|place| place.key == *key) || self.has_own(key, theme) || !self.different(theme)
        {
            return None;
        }
        let followers = crate::displays::list(layout, &self.config.displays)
            .iter()
            .filter(|listed| listed.place.is_some() && !self.has_own(&listed.key, theme))
            .count();
        if followers < 2 {
            return None;
        }
        if self
            .playback(theme)
            .members
            .as_ref()
            .is_some_and(|members| !members.contains(key))
        {
            return None;
        }
        let slot = self.state.slideshows.displays.get(key).map(|slots| match theme {
            Theme::Light => &slots.light,
            Theme::Dark => &slots.dark,
        })?;
        let bg = self.background(theme);
        let dealer = self.position(theme);
        match bg.source {
            Source::Picture => {
                let card = slot.picture.current.as_ref()?;
                let at = dealer.picture.current.as_ref()?.at;
                (card.at == at && in_folder(bg, &card.item)).then(|| Current::Picture {
                    path: card.item.clone(),
                    fit: bg.picture_slideshow.fit,
                    fill: bg.picture_slideshow.fill,
                })
            }
            Source::Color => {
                let card = slot.color.current.as_ref()?;
                let at = dealer.color.current.as_ref()?.at;
                (card.at == at && bg.color_slideshow.colors.contains(&card.item))
                    .then_some(Current::Color { value: card.item })
            }
            Source::None => None,
        }
    }

    /// The listed displays and what each shows; empty until a layout has been read.
    pub(super) fn display_views(&self) -> Vec<DisplayView> {
        let Some(layout) = &self.layout else {
            return Vec::new();
        };
        crate::displays::list(layout, &self.config.displays)
            .into_iter()
            .map(|listed| {
                let stored = self
                    .config
                    .displays
                    .get(&listed.key)
                    .and_then(|entry| entry.name.clone());
                DisplayView {
                    name: listed
                        .place
                        .as_ref()
                        .and_then(|place| place.name.clone())
                        .or(stored),
                    connected: listed.place.is_some(),
                    size: listed.place.as_ref().map(|place| DisplaySize {
                        width: place.width,
                        height: place.height,
                    }),
                    light: self.display_theme_view(&listed.key, Theme::Light),
                    dark: self.display_theme_view(&listed.key, Theme::Dark),
                    number: listed.number,
                    key: listed.key,
                }
            })
            .collect()
    }

    fn display_theme_view(&self, key: &DisplayKey, theme: Theme) -> DisplayThemeView {
        let at = BackgroundSetting {
            theme,
            display: Some(key.clone()),
        };
        let own = self
            .config
            .displays
            .get(key)
            .and_then(|entry| own_theme(entry, theme).as_ref());
        match own {
            Some(own) => DisplayThemeView {
                current: current_of(&own.background, self.setting_position(&at)),
                pictures: (own.background.source == Source::Picture
                    && own.background.mode == Mode::Slideshow)
                    .then(|| self.setting_playback(&at).pictures)
                    .flatten(),
            },
            None => DisplayThemeView {
                current: self
                    .follower_card(key, theme)
                    .unwrap_or_else(|| current_of(self.background(theme), self.position(theme))),
                pictures: None,
            },
        }
    }
}
