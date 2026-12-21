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
    /// Keep the override the record has now, or none. Only for icon, cover, background and
    /// logo, not inside a list.
    Keep,
    /// Keep a copy the record names now, by its stored `path`; refused if it names none.
    Stored { path: String },
}

/// A screenshot of the player's list; `thumb` is optional.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenshotInput {
    pub full: MediaOverrideInput,
    #[serde(default)]
    pub thumb: Option<MediaOverrideInput>,
}

/// A trailer of the player's list; the streams are http(s) addresses, never downloaded.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TrailerInput {
    pub name: Option<String>,
    pub poster: Option<MediaOverrideInput>,
    pub webm: Option<String>,
    pub mp4: Option<String>,
    pub hls: Option<String>,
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
    pub logo: Option<MediaOverrideInput>,
    pub header: Option<MediaOverrideInput>,
    /// `None` keeps the provider's list; `Some` replaces all of it.
    pub screenshots: Option<Vec<ScreenshotInput>>,
    pub trailers: Option<Vec<TrailerInput>>,
}

impl UserDetailsInput {
    /// The details without any media, and the media inputs.
    pub(crate) fn split(self) -> (UserDetails, MediaInputs) {
        let media = MediaInputs {
            singles: [self.icon, self.cover, self.background, self.logo, self.header],
            screenshots: self.screenshots,
            trailers: self.trailers,
        };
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
            ..UserDetails::default()
        };
        (details, media)
    }
}

/// The media half of [`UserDetailsInput`]: icon, cover, background, logo, then the lists.
pub(crate) struct MediaInputs {
    pub singles: [Option<MediaOverrideInput>; 5],
    pub screenshots: Option<Vec<ScreenshotInput>>,
    pub trailers: Option<Vec<TrailerInput>>,
}
