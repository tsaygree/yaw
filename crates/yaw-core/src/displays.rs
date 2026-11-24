//! How YAW numbers displays (DESIGN.md §6.7): connected displays first, the one at the desktop's origin
//! first, then left to right; then displays that aren't connected but have own settings.

use std::collections::BTreeMap;

use crate::config::DisplaySettings;
use crate::interfaces::DisplayPlace;
use crate::state::DisplayKey;

/// A listed display: its number (1..n), its key, and its place while it is connected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    /// The display's number, from 1.
    pub number: u32,
    /// The display's key.
    pub key: DisplayKey,
    /// Its place while it is connected.
    pub place: Option<DisplayPlace>,
}

fn contains_origin(place: &DisplayPlace) -> bool {
    let (left, top) = (i64::from(place.left), i64::from(place.top));
    left <= 0 && 0 < left + i64::from(place.width) && top <= 0 && 0 < top + i64::from(place.height)
}

/// Number the displays (D1): connected ones first (a display whose rectangle contains (0, 0) first, then by left
/// edge, top edge, key), then displays not in `layout` that have own settings for at least one theme, by key.
/// A key repeated in `layout` keeps its first place. Entries without own settings that aren't connected aren't listed.
pub fn list(layout: &[DisplayPlace], displays: &BTreeMap<DisplayKey, DisplaySettings>) -> Vec<Listed> {
    let mut connected: Vec<&DisplayPlace> = Vec::new();
    for place in layout {
        if !connected.iter().any(|seen| seen.key == place.key) {
            connected.push(place);
        }
    }
    connected.sort_by(|a, b| {
        (!contains_origin(a), a.left, a.top, &a.key).cmp(&(!contains_origin(b), b.left, b.top, &b.key))
    });
    let others: Vec<_> = displays
        .iter()
        .filter(|(key, settings)| {
            (settings.light.is_some() || settings.dark.is_some())
                && !connected.iter().any(|place| place.key == **key)
        })
        .map(|(key, _)| (key.clone(), None))
        .collect();
    connected
        .into_iter()
        .map(|place| (place.key.clone(), Some(place.clone())))
        .chain(others)
        .zip(1u32..)
        .map(|((key, place), number)| Listed { number, key, place })
        .collect()
}
