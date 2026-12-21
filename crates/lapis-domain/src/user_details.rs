use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

/// How far the player is with a game.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CompletionStatus {
    #[default]
    NotPlayed,
    Planned,
    Playing,
    Played,
    Beaten,
    Completed,
    OnHold,
    Abandoned,
}

/// A labelled link; the order of the list is the order shown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameLink {
    pub label: String,
    pub url: String,
}

/// An image the player picked in place of the provider's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum MediaOverride {
    /// A copy kept by the engine; `path` is relative to the media root and `/`-separated,
    /// like `<uuid>/user/<blake3>.png`.
    ///
    /// `size_bytes` is the file's size once the engine knows it; a copy without it can't travel
    /// as a blob reference.
    Local {
        path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        size_bytes: Option<u64>,
    },
    /// An image left where it is.
    Remote { url: String },
}

/// A screenshot the player picked; `thumb` is optional.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenshotOverride {
    pub full: MediaOverride,
    #[serde(default)]
    pub thumb: Option<MediaOverride>,
}

/// A trailer the player picked; streams are http(s) addresses.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TrailerOverride {
    pub name: Option<String>,
    pub poster: Option<MediaOverride>,
    pub webm: Option<String>,
    pub mp4: Option<String>,
    pub hls: Option<String>,
}

/// The player's own layer over a game's provider data. Nothing but `set_user_details`
/// writes it; metadata refreshes never touch it. `None` on an optional field means "no
/// override", while `Some(vec![])` on a list overrides with an empty list.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UserDetails {
    pub sort_title: Option<String>,
    pub released_on: Option<NaiveDate>,
    pub developers: Option<Vec<String>>,
    pub publishers: Option<Vec<String>>,
    pub genres: Option<Vec<String>>,
    pub tags: Option<Vec<String>>,
    pub completion_status: CompletionStatus,
    /// Plain text.
    pub description: Option<String>,
    pub links: Vec<GameLink>,
    pub hidden: bool,
    pub favorite: bool,
    pub playtime_seconds_override: Option<u64>,
    pub play_count_override: Option<u64>,
    pub last_played_override: Option<DateTime<Utc>>,
    pub icon: Option<MediaOverride>,
    pub cover: Option<MediaOverride>,
    pub background: Option<MediaOverride>,
    pub logo: Option<MediaOverride>,
    /// Landscape capsule art used in library rows and cards.
    pub header: Option<MediaOverride>,
    /// Replaces the provider's whole list; `None` keeps it.
    pub screenshots: Option<Vec<ScreenshotOverride>>,
    /// Replaces the provider's whole list; `None` keeps it.
    pub trailers: Option<Vec<TrailerOverride>>,
}

impl UserDetails {
    /// Every override slot, with the screenshot and trailer slots flattened in.
    fn media_slots_mut(&mut self) -> Vec<&mut MediaOverride> {
        let mut slots: Vec<&mut MediaOverride> = Vec::new();
        slots.extend(self.icon.iter_mut());
        slots.extend(self.cover.iter_mut());
        slots.extend(self.background.iter_mut());
        slots.extend(self.logo.iter_mut());
        slots.extend(self.header.iter_mut());
        for shot in self.screenshots.iter_mut().flatten() {
            slots.push(&mut shot.full);
            slots.extend(shot.thumb.iter_mut());
        }
        for trailer in self.trailers.iter_mut().flatten() {
            slots.extend(trailer.poster.iter_mut());
        }
        slots
    }

    /// The `Local` media this record names, with their sizes when known.
    pub fn local_media(&self) -> Vec<(&str, Option<u64>)> {
        let shots = self.screenshots.iter().flatten();
        let shots = shots
            .flat_map(|s| [Some(&s.full), s.thumb.as_ref()])
            .flatten();
        let posters = self.trailers.iter().flatten().map(|t| t.poster.as_ref());
        [&self.icon, &self.cover, &self.background, &self.logo, &self.header]
            .into_iter()
            .map(Option::as_ref)
            .chain(shots.map(Some))
            .chain(posters)
            .filter_map(|slot| match slot {
                Some(MediaOverride::Local { path, size_bytes }) => {
                    Some((path.as_str(), *size_bytes))
                }
                _ => None,
            })
            .collect()
    }

    /// The `Local` media paths this record names, for pruning unused copies.
    pub fn local_media_paths(&self) -> impl Iterator<Item = &str> {
        self.local_media().into_iter().map(|(path, _)| path)
    }

    /// Fills the size of each `Local` override that has none and whose path is in `sizes`.
    /// Returns whether anything changed.
    pub fn fill_media_sizes(&mut self, sizes: &std::collections::BTreeMap<String, u64>) -> bool {
        let mut changed = false;
        for slot in self.media_slots_mut() {
            if let MediaOverride::Local { path, size_bytes } = slot
                && size_bytes.is_none()
                && let Some(size) = sizes.get(path.as_str())
            {
                *size_bytes = Some(*size);
                changed = true;
            }
        }
        changed
    }
}

#[cfg(test)]
#[path = "user_details_tests.rs"]
mod tests;
