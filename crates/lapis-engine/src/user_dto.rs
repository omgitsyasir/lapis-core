//! What a client sends to replace a game's user details.

use std::path::PathBuf;

use chrono::{DateTime, NaiveDate, Utc};
use lapis_domain::{CompletionStatus, GameLink, UserDetails};
use serde::{Deserialize, Serialize};

/// An image for the icon, cover or background.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum MediaOverrideInput {
    /// Copy this image into the media folder.
    File { source: PathBuf },
    /// Use this http(s) image where it is; nothing is downloaded.
    Url { url: String },
    /// Keep the override the record has now, or none.
    Keep,
}

/// The whole of a game's [`UserDetails`], with images given as files or URLs. Sending it
/// replaces what was there.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UserDetailsInput {
    pub sort_title: Option<String>,
    pub released_on: Option<NaiveDate>,
    pub developers: Option<Vec<String>>,
    pub publishers: Option<Vec<String>>,
    pub genres: Option<Vec<String>>,
    pub tags: Option<Vec<String>>,
    pub completion_status: CompletionStatus,
    pub description: Option<String>,
    pub links: Vec<GameLink>,
    pub hidden: bool,
    pub favorite: bool,
    pub playtime_seconds_override: Option<u64>,
    pub play_count_override: Option<u64>,
    pub last_played_override: Option<DateTime<Utc>>,
    pub icon: Option<MediaOverrideInput>,
    pub cover: Option<MediaOverrideInput>,
    pub background: Option<MediaOverrideInput>,
}

impl UserDetailsInput {
    /// The details without any media, and the icon, cover and background inputs.
    pub(crate) fn split(self) -> (UserDetails, [Option<MediaOverrideInput>; 3]) {
        let media = [self.icon, self.cover, self.background];
        let details = UserDetails {
            sort_title: self.sort_title,
            released_on: self.released_on,
            developers: self.developers,
            publishers: self.publishers,
            genres: self.genres,
            tags: self.tags,
            completion_status: self.completion_status,
            description: self.description,
            links: self.links,
            hidden: self.hidden,
            favorite: self.favorite,
            playtime_seconds_override: self.playtime_seconds_override,
            play_count_override: self.play_count_override,
            last_played_override: self.last_played_override,
            icon: None,
            cover: None,
            background: None,
        };
        (details, media)
    }
}
