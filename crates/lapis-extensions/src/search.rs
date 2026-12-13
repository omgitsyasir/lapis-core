//! The `search` and `discover` methods: what a metadata provider is asked, and what it may
//! answer. Every member of an answer is untrusted; `search_check` cleans it up.

use std::path::Path;

use lapis_domain::CanonicalId;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::wire::{PROTOCOL_VERSION, request_line};

/// The most candidates one `search` or `discover` may ask for.
pub const MAX_SEARCH_LIMIT: u32 = 50;
/// The longest stdout line of a `search` or `discover`.
pub(crate) const MAX_SEARCH_LINE: usize = 8 * 1024 * 1024;

/// What to search for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchRequest {
    pub query: String,
    /// Clamped to `1..=`[`MAX_SEARCH_LIMIT`] when sent.
    pub limit: u32,
    /// BCP 47, like `en`.
    pub language: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiscoverMode {
    /// The provider's tag groups.
    Tags,
    /// The games that carry one tag.
    ByTag { tag_id: String, limit: u32 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoverRequest {
    pub mode: DiscoverMode,
    /// BCP 47, like `en`.
    pub language: String,
}

/// A game a provider offers. The player may not have it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchCandidate {
    pub canonical_id: CanonicalId,
    pub title: String,
    #[serde(default)]
    pub release_year: Option<u16>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub artwork: CandidateArtwork,
    #[serde(default)]
    pub short_description: Option<String>,
}

/// Addresses only: nothing is downloaded.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CandidateArtwork {
    pub capsule_url: Option<String>,
    pub cover_url: Option<String>,
    pub header_url: Option<String>,
    pub hero_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TagGroup {
    pub id: String,
    pub title: String,
    pub kind: TagKind,
    pub tags: Vec<DiscoveredTag>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TagKind {
    Mood,
    Genre,
    /// Also what a kind this version does not know reads as.
    #[serde(other)]
    Other,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredTag {
    pub id: String,
    pub name: String,
    pub game_count: Option<u64>,
    pub art_urls: Vec<String>,
}

/// What a `discover` found, by its mode.
#[derive(Debug, Clone, PartialEq)]
pub enum Discovery {
    Tags(Vec<TagGroup>),
    Candidates(Vec<SearchCandidate>),
}

/// The items of an answer, not yet checked one by one.
pub(crate) type Items = Vec<Map<String, Value>>;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SearchParams<'a> {
    protocol_version: u32,
    capability: &'a str,
    query: &'a str,
    limit: u32,
    language: &'a str,
    data_dir: &'a Path,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DiscoverParams<'a> {
    protocol_version: u32,
    capability: &'a str,
    mode: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    tag_id: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    limit: Option<u32>,
    language: &'a str,
    data_dir: &'a Path,
}

fn clamp(limit: u32) -> u32 {
    limit.clamp(1, MAX_SEARCH_LIMIT)
}

/// The request's line, newline included. Fails on a path that is not UTF-8.
pub(crate) fn search_line(
    capability: &str,
    request: &SearchRequest,
    data_dir: &Path,
) -> Result<Vec<u8>, serde_json::Error> {
    let params = SearchParams {
        protocol_version: PROTOCOL_VERSION,
        capability,
        query: &request.query,
        limit: clamp(request.limit),
        language: &request.language,
        data_dir,
    };
    request_line("search", &params)
}

/// The request's line, newline included. Fails on a path that is not UTF-8.
pub(crate) fn discover_line(
    capability: &str,
    request: &DiscoverRequest,
    data_dir: &Path,
) -> Result<Vec<u8>, serde_json::Error> {
    let (mode, tag_id, limit) = match &request.mode {
        DiscoverMode::Tags => ("tags", None, None),
        DiscoverMode::ByTag { tag_id, limit } => {
            ("byTag", Some(tag_id.as_str()), Some(clamp(*limit)))
        }
    };
    let params = DiscoverParams {
        protocol_version: PROTOCOL_VERSION,
        capability,
        mode,
        tag_id,
        limit,
        language: &request.language,
        data_dir,
    };
    request_line("discover", &params)
}

/// Reads the result of a `search`, or of a `discover` by tag. Only the shape is checked.
pub(crate) fn candidates(result: Value) -> Result<Items, String> {
    items(result, "candidates")
}

/// Reads the result of a `discover` of tags. Only the shape is checked.
pub(crate) fn tag_groups(result: Value) -> Result<Items, String> {
    items(result, "groups")
}

fn items(result: Value, member: &str) -> Result<Items, String> {
    let Value::Object(mut members) = result else {
        return Err("a result is not an object".into());
    };
    let Some(Value::Array(list)) = members.remove(member) else {
        return Err(format!("'{member}' is not an array"));
    };
    list.into_iter()
        .map(|item| match item {
            Value::Object(item) => Ok(item),
            _ => Err(format!("an item of '{member}' is not an object")),
        })
        .collect()
}

#[cfg(test)]
#[path = "search_tests.rs"]
mod tests;
