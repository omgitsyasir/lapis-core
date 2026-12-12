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
}
