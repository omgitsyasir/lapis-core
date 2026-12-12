use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::ProtectionInfo;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MultiplayerMode {
    /// e.g. `Local`, `LAN`, `Online`.
    pub mode: String,
    /// e.g. `TCPIP`, `IPX`.
    pub protocol: Option<String>,
    pub min_players: u32,
    pub max_players: u32,
    pub spectators: u32,
    pub description: Option<String>,
}

/// One score, as its source gives it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Rating {
    /// Who rated it (`metacritic`, `steam`).
    pub source: String,
    pub score: Option<u32>,
    pub percent: Option<u8>,
    /// How many ratings it sums up.
    pub count: Option<u64>,
    /// The source's words for it, like `Very Positive`.
    pub label: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ControllerSupport {
    Full,
    Partial,
    Unsupported,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CompatibilityLevel {
    #[default]
    Unknown,
    Unsupported,
    Playable,
    Verified,
}

/// How well a game runs on one target.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Compatibility {
    /// e.g. `steamdeck`, `linux`.
    pub target: String,
    pub level: CompatibilityLevel,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Language {
    /// BCP 47, like `en` or `pt-BR`.
    pub code: String,
    pub interface: bool,
    pub audio: bool,
    pub subtitles: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AgeRating {
    /// e.g. `PEGI`, `ESRB`.
    pub board: String,
    pub rating: String,
}

/// What a game page shows, kept locally so it opens fully offline.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GameMetadata {
    pub sort_title: Option<String>,
    /// Plain text.
    pub description: Option<String>,
    pub short_description: Option<String>,
    pub notes: Option<String>,
    pub developers: Vec<String>,
    pub publishers: Vec<String>,
    pub genres: Vec<String>,
    pub tags: Vec<String>,
    pub platforms: Vec<String>,
    pub collections: Vec<String>,
    pub categories: Vec<String>,
    pub engine: Option<String>,
    pub released_on: Option<DateTime<Utc>>,
    pub singleplayer: bool,
    pub multiplayer_modes: Vec<MultiplayerMode>,
    pub store_url: Option<String>,
    pub website: Option<String>,
    pub protection: ProtectionInfo,
    /// Who it came from (`steam`, `lapis-server`, `manual`).
    pub source: Option<String>,
    pub fetched_on: Option<DateTime<Utc>>,
    pub ratings: Vec<Rating>,
    pub controller_support: Option<ControllerSupport>,
    pub compatibility: Vec<Compatibility>,
    pub languages: Vec<Language>,
    pub age_rating: Option<AgeRating>,
}

impl GameMetadata {
    /// Fills only the gaps from `other`: a store's details never overwrite what's already here.
    pub fn fill_from(&mut self, other: &Self) {
        fill_text(&mut self.sort_title, &other.sort_title);
        fill_text(&mut self.description, &other.description);
        fill_text(&mut self.short_description, &other.short_description);
        fill_text(&mut self.notes, &other.notes);
        fill_text(&mut self.engine, &other.engine);
        fill_text(&mut self.store_url, &other.store_url);
        fill_text(&mut self.website, &other.website);
        fill_text(&mut self.source, &other.source);
        fill_list(&mut self.developers, &other.developers);
        fill_list(&mut self.publishers, &other.publishers);
        fill_list(&mut self.genres, &other.genres);
        fill_list(&mut self.tags, &other.tags);
        fill_list(&mut self.platforms, &other.platforms);
        fill_list(&mut self.collections, &other.collections);
        fill_list(&mut self.categories, &other.categories);
        fill_list(&mut self.multiplayer_modes, &other.multiplayer_modes);
        fill_list(&mut self.ratings, &other.ratings);
        fill_list(&mut self.compatibility, &other.compatibility);
        fill_list(&mut self.languages, &other.languages);
        self.controller_support = self.controller_support.or(other.controller_support);
        if self.age_rating.is_none() {
            self.age_rating.clone_from(&other.age_rating);
        }
        self.released_on = self.released_on.or(other.released_on);
        self.fetched_on = self.fetched_on.or(other.fetched_on);
        self.singleplayer |= other.singleplayer;
        if !self.protection.is_known() {
            self.protection = other.protection.clone();
        }
    }
}

fn fill_text(mine: &mut Option<String>, theirs: &Option<String>) {
    if mine.as_ref().is_none_or(|m| m.trim().is_empty()) {
        mine.clone_from(theirs);
    }
}

fn fill_list<T: Clone>(mine: &mut Vec<T>, theirs: &[T]) {
    if mine.is_empty() {
        mine.extend_from_slice(theirs);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fill_from_fills_gaps_without_overwriting() {
        let mut server = GameMetadata {
            description: Some("Server text".into()),
            short_description: Some("  ".into()),
            ..Default::default()
        };
        let store = GameMetadata {
            description: Some("Store text".into()),
            short_description: Some("Short".into()),
            genres: vec!["Shooter".into()],
            ..Default::default()
        };

        server.fill_from(&store);

        assert_eq!(server.description.as_deref(), Some("Server text"));
        assert_eq!(server.short_description.as_deref(), Some("Short"));
        assert_eq!(server.genres, ["Shooter"]);
    }

    #[test]
    fn fill_from_fills_the_richer_fields_only_when_empty() {
        let store = GameMetadata {
            ratings: vec![Rating {
                source: "steam".into(),
                percent: Some(96),
                ..Default::default()
            }],
            controller_support: Some(ControllerSupport::Full),
            compatibility: vec![Compatibility::default()],
            languages: vec![Language {
                code: "en".into(),
                ..Default::default()
            }],
            age_rating: Some(AgeRating {
                board: "PEGI".into(),
                rating: "16".into(),
            }),
            ..Default::default()
        };
        let mut empty = GameMetadata::default();
        empty.fill_from(&store);
        assert_eq!(empty, store);

        let other = GameMetadata {
            ratings: vec![Rating::default()],
            controller_support: Some(ControllerSupport::Partial),
            compatibility: vec![Compatibility::default(); 2],
            languages: vec![Language::default()],
            age_rating: Some(AgeRating::default()),
            ..Default::default()
        };
        empty.fill_from(&other);
        assert_eq!(empty, store);
    }
}
