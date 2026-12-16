//! Finding a game in `index.jsonl`, reading it line by line and keeping nothing resident.

use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

use super::manifest_index::IndexEntry;
use crate::probe_dto::MatchedBy;

/// Lowercase; without `™ ® ©` and apostrophes; every other run of non-alphanumerics is one
/// space; trimmed. `The Witcher® 3: Wild Hunt` is `the witcher 3 wild hunt`.
pub(crate) fn normalise(title: &str) -> String {
    let mut out = String::with_capacity(title.len());
    let mut gap = false;
    for c in title.chars() {
        if matches!(c, '™' | '®' | '©' | '\'' | '’' | '‘') {
            continue;
        }
        if c.is_alphanumeric() {
            if gap && !out.is_empty() {
                out.push(' ');
            }
            gap = false;
            out.extend(c.to_lowercase());
        } else {
            gap = true;
        }
    }
    out
}

/// The game for `title`, or for `store_id` (matched against the manifest's Steam ids) when
/// the host allows it; the id wins. An alias is followed once.
pub(crate) fn lookup(
    index: &Path,
    title: &str,
    store_id: Option<u64>,
) -> std::io::Result<Option<(IndexEntry, MatchedBy)>> {
    let wanted = normalise(title);
    let mut by_title = None;
    let mut found = None;
    for entry in entries(index)? {
        if store_id.is_some() && entry.steam_id == store_id {
            found = Some((entry, MatchedBy::StoreId));
            break;
        }
        if by_title.is_none() && !wanted.is_empty() && entry.normalised == wanted {
            by_title = Some(entry);
        }
    }
    let Some((entry, matched_by)) = found.or(by_title.map(|e| (e, MatchedBy::Title))) else {
        return Ok(None);
    };
    let Some(alias) = entry.alias.as_deref().map(normalise) else {
        return Ok(Some((entry, matched_by)));
    };
    let target = entries(index)?.find(|e| e.alias.is_none() && e.normalised == alias);
    Ok(target.map(|t| (t, matched_by)))
}

/// Every readable line; a line that doesn't parse is skipped.
fn entries(index: &Path) -> std::io::Result<impl Iterator<Item = IndexEntry>> {
    let reader = BufReader::new(File::open(index)?);
    Ok(reader
        .lines()
        .map_while(Result::ok)
        .filter_map(|line| serde_json::from_str(&line).ok()))
}
