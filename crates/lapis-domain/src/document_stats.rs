//! The playtime statistics a user publishes (`protocol/v1/lapis-identity.md` §9.3). The
//! numbers are the user's own claims and are never checked against anything.

use serde::{Deserialize, Serialize};

use crate::{DocMeta, DocumentFormatError, Hlc, MAX_DOCUMENT_PAYLOAD_BYTES};

/// The most games in a stats document.
pub const MAX_STATS_GAMES: usize = 200;
/// The most canonical ids in `recent`.
pub const MAX_STATS_RECENT: usize = 10;
/// The most rare achievements of one game.
pub const MAX_STATS_RARE: usize = 5;
/// The longest game name, in bytes.
pub const MAX_STATS_GAME_NAME_BYTES: usize = 96;
/// The longest achievement name, in bytes.
pub const MAX_STATS_RARE_NAME_BYTES: usize = 64;
/// The longest canonical id or achievement id, in bytes.
pub const MAX_STATS_ID_BYTES: usize = 128;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AchievementCounts {
    pub unlocked: u32,
    pub total: u32,
}

/// An unlocked achievement that few players have.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RareUnlock {
    pub id: String,
    pub name: String,
    /// The share of players that unlocked it, below 15.
    pub percent: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatsGame {
    pub canonical_id: String,
    pub name: String,
    pub seconds: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_played_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub achievements: Option<AchievementCounts>,
    /// Empty when no provider knows a rarity.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rare: Vec<RareUnlock>,
}

/// The payload of a `stats` envelope.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatsPayload {
    pub version: String,
    pub issued_at_ms: i64,
    pub total_seconds: u64,
    pub games: Vec<StatsGame>,
    pub recent: Vec<String>,
}

impl StatsPayload {
    /// A document with no games.
    pub fn empty(version: Hlc, issued_at_ms: i64) -> Self {
        Self {
            version: version.to_string(),
            issued_at_ms,
            total_seconds: 0,
            games: Vec::new(),
            recent: Vec::new(),
        }
    }

    pub fn meta(&self) -> DocMeta {
        DocMeta {
            version: self.version.clone(),
            issued_at_ms: self.issued_at_ms,
        }
    }

    /// Games by seconds, most played first; ties by canonical id.
    pub fn sort_games(&mut self) {
        self.games.sort_by(|a, b| {
            b.seconds
                .cmp(&a.seconds)
                .then_with(|| a.canonical_id.cmp(&b.canonical_id))
        });
    }

    /// Every member at fault, as JSON Pointers.
    pub fn check(&self) -> Result<(), DocumentFormatError> {
        let mut paths = Vec::new();
        if self.version.parse::<Hlc>().is_err() {
            paths.push("/version".to_owned());
        }
        if self.games.len() > MAX_STATS_GAMES {
            paths.push("/games".to_owned());
        }
        if self.recent.len() > MAX_STATS_RECENT {
            paths.push("/recent".to_owned());
        }
        for (i, id) in self.recent.iter().enumerate().take(MAX_STATS_RECENT) {
            if id.is_empty() || id.len() > MAX_STATS_ID_BYTES {
                paths.push(format!("/recent/{i}"));
            }
        }
        for (i, game) in self.games.iter().enumerate().take(MAX_STATS_GAMES) {
            let bad_id =
                game.canonical_id.is_empty() || game.canonical_id.len() > MAX_STATS_ID_BYTES;
            if bad_id {
                paths.push(format!("/games/{i}/canonicalId"));
            }
            if game.name.len() > MAX_STATS_GAME_NAME_BYTES {
                paths.push(format!("/games/{i}/name"));
            }
            if game.achievements.is_some_and(|a| a.unlocked > a.total) {
                paths.push(format!("/games/{i}/achievements"));
            }
            if game.rare.len() > MAX_STATS_RARE {
                paths.push(format!("/games/{i}/rare"));
            }
            for (j, rare) in game.rare.iter().enumerate().take(MAX_STATS_RARE) {
                let bad = rare.id.is_empty()
                    || rare.id.len() > MAX_STATS_ID_BYTES
                    || rare.name.len() > MAX_STATS_RARE_NAME_BYTES
                    || !(0.0..=100.0).contains(&rare.percent);
                if bad {
                    paths.push(format!("/games/{i}/rare/{j}"));
                }
            }
        }
        if paths.is_empty() {
            Ok(())
        } else {
            Err(DocumentFormatError::Invalid { paths })
        }
    }

    pub fn to_payload(&self) -> Result<Vec<u8>, DocumentFormatError> {
        serde_json::to_vec(self).map_err(|_| DocumentFormatError::whole())
    }

    pub fn from_payload(bytes: &[u8]) -> Result<Self, DocumentFormatError> {
        let payload: Self =
            serde_json::from_slice(bytes).map_err(|_| DocumentFormatError::whole())?;
        payload.check()?;
        Ok(payload)
    }

    /// Drops the least played games, one at a time, until the payload is within
    /// `max_payload_bytes`; returns how many went. `totalSeconds` still counts them. Fails only
    /// when the document is over the budget with no game left.
    pub fn trim_to(&mut self, max_payload_bytes: usize) -> Result<usize, DocumentFormatError> {
        self.sort_games();
        let size = |doc: &Self| doc.to_payload().map(|bytes| bytes.len());
        let mut dropped = 0;
        loop {
            let bytes = size(self)?;
            if bytes <= max_payload_bytes {
                return Ok(dropped);
            }
            if self.games.pop().is_none() {
                return Err(DocumentFormatError::TooLarge { bytes });
            }
            dropped += 1;
        }
    }

    /// [`trim_to`](Self::trim_to) the size of a document payload.
    pub fn trim_to_budget(&mut self) -> Result<usize, DocumentFormatError> {
        self.trim_to(MAX_DOCUMENT_PAYLOAD_BYTES)
    }
}

#[cfg(test)]
#[path = "document_stats_tests.rs"]
mod tests;
