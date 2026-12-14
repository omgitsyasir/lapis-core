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
    Local { path: String },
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
    /// Replaces the provider's whole list; `None` keeps it.
    pub screenshots: Option<Vec<ScreenshotOverride>>,
    /// Replaces the provider's whole list; `None` keeps it.
    pub trailers: Option<Vec<TrailerOverride>>,
}

impl UserDetails {
    /// The `Local` media paths this record names, for pruning unused copies.
    pub fn local_media_paths(&self) -> impl Iterator<Item = &str> {
        let shots = self.screenshots.iter().flatten();
        let shots = shots
            .flat_map(|s| [Some(&s.full), s.thumb.as_ref()])
            .flatten();
        let posters = self.trailers.iter().flatten().map(|t| t.poster.as_ref());
        [&self.icon, &self.cover, &self.background, &self.logo]
            .into_iter()
            .map(Option::as_ref)
            .chain(shots.map(Some))
            .chain(posters)
            .filter_map(|slot| match slot {
                Some(MediaOverride::Local { path }) => Some(path.as_str()),
                _ => None,
            })
    }
}

#[cfg(test)]
#[path = "user_details_tests.rs"]
mod tests;
