//! What a search or a tag listing gives back.

use lapis_extensions::{SearchCandidate, TagGroup};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// A game a provider offers, and the library's game of that id if there is one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryCandidate {
    #[serde(flatten)]
    pub candidate: SearchCandidate,
    pub in_library: Option<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    /// The extension that answered.
    pub provider: String,
    pub candidates: Vec<LibraryCandidate>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TagCatalog {
    /// The extension that answered.
    pub provider: String,
    pub groups: Vec<TagGroup>,
}
