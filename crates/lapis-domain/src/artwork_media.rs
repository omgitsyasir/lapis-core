//! Richer media of a game: screenshots and trailers.
//!
//! JSON names (camelCase): `logo`, `screenshots[].full`, `screenshots[].thumb`,
//! `trailers[].name|poster|webm|mp4|hls`. Producers normalise image kinds: a logo is
//! `ArtworkKind::Logo`, screenshot images `Screenshot`, a trailer poster `Video`.

use serde::{Deserialize, Serialize};

use crate::ArtworkImage;

pub const MAX_SCREENSHOTS: usize = 64;
pub const MAX_TRAILERS: usize = 16;

/// A screenshot and its optional smaller preview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Screenshot {
    pub full: ArtworkImage,
    #[serde(default)]
    pub thumb: Option<ArtworkImage>,
}

/// A trailer: streams are only ever referenced by address, never downloaded.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Trailer {
    pub name: Option<String>,
    pub poster: Option<ArtworkImage>,
    pub webm: Option<String>,
    pub mp4: Option<String>,
    pub hls: Option<String>,
}

impl Trailer {
    /// The non-empty stream addresses: webm, mp4, then hls.
    pub fn streams(&self) -> impl Iterator<Item = &str> {
        [&self.webm, &self.mp4, &self.hls]
            .into_iter()
            .filter_map(|s| s.as_deref())
            .filter(|s| !s.is_empty())
    }

    pub fn has_stream(&self) -> bool {
        self.streams().next().is_some()
    }
}

#[cfg(test)]
#[path = "artwork_media_tests.rs"]
mod tests;
