//! What a provider's `search` and `discover` answers are cut down to. They are not trusted: a
//! bad item or address is dropped on its own, and the rest of the answer is kept.

use std::collections::HashSet;

use lapis_domain::CanonicalId;
use serde_json::{Map, Value};

use crate::search::{CandidateArtwork, DiscoveredTag, Items, SearchCandidate, TagGroup, TagKind};

const MAX_CANDIDATES: usize = 100;
const MAX_TITLE: usize = 256;
const MAX_DESCRIPTION: usize = 1024;
const MAX_TAGS: usize = 32;
const MAX_TAG_TEXT: usize = 64;
const MAX_URL: usize = 2048;
const MAX_ART_URLS: usize = 4;
const MAX_GROUPS: usize = 64;
const MAX_DISCOVERED_TAGS: usize = 500;
const MAX_NAME: usize = 128;
const MAX_ID: usize = 128;
const YEARS: std::ops::RangeInclusive<u64> = 1900..=2200;

/// Keeps the candidates of `namespace`, at most `min(limit, 100)`, each once.
pub(crate) fn sanitize_candidates(raw: Items, namespace: &str, limit: u32) -> Vec<SearchCandidate> {
    let cap = MAX_CANDIDATES.min(usize::try_from(limit).unwrap_or(MAX_CANDIDATES));
    let mut seen = HashSet::new();
    let mut kept = Vec::new();
    for item in &raw {
        if kept.len() >= cap {
            break;
        }
        let Some(candidate) = candidate(item, namespace) else {
            continue;
        };
        if seen.insert(candidate.canonical_id.clone()) {
            kept.push(candidate);
        }
    }
    kept
}

fn candidate(item: &Map<String, Value>, namespace: &str) -> Option<SearchCandidate> {
    let canonical_id = CanonicalId::parse(item.get("canonicalId")?.as_str()?).ok()?;
    if canonical_id.namespace() != namespace {
        return None;
    }
    let title = text(item.get("title"), MAX_TITLE)?;
    let year = item
        .get("releaseYear")
        .and_then(Value::as_u64)
        .filter(|year| YEARS.contains(year))
        .and_then(|year| u16::try_from(year).ok());
    let tags = item
        .get("tags")
        .and_then(Value::as_array)
        .map(|tags| {
            let texts = tags.iter().filter_map(|tag| text(Some(tag), MAX_TAG_TEXT));
            texts.take(MAX_TAGS).collect()
        })
        .unwrap_or_default();
    let artwork = item
        .get("artwork")
        .and_then(Value::as_object)
        .map(artwork)
        .unwrap_or_default();
    Some(SearchCandidate {
        canonical_id,
        title,
        release_year: year,
        tags,
        artwork,
        short_description: text(item.get("shortDescription"), MAX_DESCRIPTION),
    })
}

fn artwork(members: &Map<String, Value>) -> CandidateArtwork {
    let url = |name: &str| {
        members
            .get(name)
            .and_then(Value::as_str)
            .and_then(checked_url)
    };
    CandidateArtwork {
        capsule_url: url("capsuleUrl"),
        cover_url: url("coverUrl"),
        header_url: url("headerUrl"),
        hero_url: url("heroUrl"),
    }
}

/// Keeps at most 64 groups and 500 tags in all; an id that does not fit
/// [`is_tag_id`] drops its group or tag, and a group left with no tags goes too.
pub(crate) fn sanitize_groups(raw: Items) -> Vec<TagGroup> {
    let mut budget = MAX_DISCOVERED_TAGS;
    let mut kept = Vec::new();
    for item in &raw {
        if kept.len() >= MAX_GROUPS || budget == 0 {
            break;
        }
        if let Some(group) = group(item, &mut budget) {
            kept.push(group);
        }
    }
    kept
}

fn group(item: &Map<String, Value>, budget: &mut usize) -> Option<TagGroup> {
    let id = id(item.get("id"))?;
    let title = text(item.get("title"), MAX_NAME)?;
    let kind = match item.get("kind").and_then(Value::as_str) {
        Some("mood") => TagKind::Mood,
        Some("genre") => TagKind::Genre,
        _ => TagKind::Other,
    };
    let mut tags = Vec::new();
    for tag in item.get("tags").and_then(Value::as_array)? {
        if *budget == 0 {
            break;
        }
        if let Some(tag) = tag.as_object().and_then(discovered_tag) {
            tags.push(tag);
            *budget -= 1;
        }
    }
    (!tags.is_empty()).then_some(TagGroup {
        id,
        title,
        kind,
        tags,
    })
}

fn discovered_tag(item: &Map<String, Value>) -> Option<DiscoveredTag> {
    let art_urls = item
        .get("artUrls")
        .and_then(Value::as_array)
        .map(|urls| {
            let urls = urls.iter().filter_map(|url| checked_url(url.as_str()?));
            urls.take(MAX_ART_URLS).collect()
        })
        .unwrap_or_default();
    Some(DiscoveredTag {
        id: id(item.get("id"))?,
        name: text(item.get("name"), MAX_NAME)?,
        game_count: item.get("gameCount").and_then(Value::as_u64),
        art_urls,
    })
}

/// `^[A-Za-z0-9._:-]{1,128}$`
pub fn is_tag_id(id: &str) -> bool {
    (1..=MAX_ID).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._:-".contains(&b))
}

fn id(value: Option<&Value>) -> Option<String> {
    let id = value?.as_str()?;
    is_tag_id(id).then(|| id.to_owned())
}

/// Trimmed, cut to `max` characters; `None` when nothing is left.
fn text(value: Option<&Value>, max: usize) -> Option<String> {
    let text: String = value?.as_str()?.trim().chars().take(max).collect();
    (!text.is_empty()).then_some(text)
}

/// An `http` or `https` address of at most 2048 bytes with no control characters.
fn checked_url(url: &str) -> Option<String> {
    let web = ["http://", "https://"].iter().any(|scheme| {
        url.get(..scheme.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(scheme))
    });
    (web && url.len() <= MAX_URL && !url.chars().any(char::is_control)).then(|| url.to_owned())
}

#[cfg(test)]
#[path = "search_check_tests.rs"]
mod tests;
