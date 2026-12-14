//! Reads PCGamingWiki API bodies: the page lookup and the `Game data/saves|config` templates.

use lapis_domain::Os;
use lapis_saves::split_pcgw_cell;
use serde_json::Value;

use super::wiki::WikiError;
use crate::probe_dto::SuggestedKind;

/// Paths kept from one page.
pub(crate) const MAX_ENTRIES: usize = 64;

/// One path the wiki lists, as the wiki wrote it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PcgwEntry {
    pub kind: SuggestedKind,
    pub os: Os,
    pub raw: String,
}

fn bad(reason: &str) -> WikiError {
    WikiError::BadResponse(reason.to_owned())
}

fn json(body: &str) -> Result<Value, WikiError> {
    serde_json::from_str(body).map_err(|_| bad("not JSON"))
}

/// The first page of a `cargoquery` answer; `None` when it found nothing.
pub(crate) fn parse_page(body: &str) -> Result<Option<String>, WikiError> {
    let value = json(body)?;
    let hits = value
        .get("cargoquery")
        .and_then(Value::as_array)
        .ok_or_else(|| bad("no cargoquery list"))?;
    Ok(hits
        .first()
        .and_then(|hit| hit.pointer("/title/Page"))
        .and_then(Value::as_str)
        .map(str::to_owned))
}

/// The save and config paths of an `action=parse` answer (formatversion 2).
pub(crate) fn parse_entries(body: &str) -> Result<Vec<PcgwEntry>, WikiError> {
    let value = json(body)?;
    if let Some(error) = value.get("error") {
        return Err(match error.get("code").and_then(Value::as_str) {
            Some("missingtitle") => WikiError::NotFound("page".to_owned()),
            _ => bad("the wiki reported an error"),
        });
    }
    let wikitext = value
        .pointer("/parse/wikitext")
        .and_then(|w| w.as_str().or_else(|| w.get("*").and_then(Value::as_str)))
        .ok_or_else(|| bad("no wikitext"))?;
    Ok(entries_of(wikitext))
}

fn os_of(label: &str) -> Option<Os> {
    match label.trim().to_ascii_lowercase().as_str() {
        "windows" => Some(Os::Windows),
        "linux" => Some(Os::Linux),
        // Prefix paths, Microsoft Store, macOS and the rest are not used yet.
        _ => None,
    }
}

fn entries_of(wikitext: &str) -> Vec<PcgwEntry> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(start) = wikitext[at..].find("{{").map(|i| i + at) {
        let Some(end) = matching_close(wikitext, start) else {
            break;
        };
        let inner = &wikitext[start + 2..end];
        let cells = split_top_level(inner);
        let name = cells[0].trim().to_ascii_lowercase().replace('_', " ");
        let kind = match name.as_str() {
            "game data/saves" => Some(SuggestedKind::Save),
            "game data/config" => Some(SuggestedKind::Config),
            _ => None,
        };
        let (Some(kind), Some(os)) = (kind, cells.get(1).and_then(|c| os_of(c))) else {
            // Step into the template: the ones that matter sit inside `{{Game data|`.
            at = start + 2;
            continue;
        };
        for cell in &cells[2..] {
            for raw in split_pcgw_cell(cell) {
                out.push(PcgwEntry { kind, os, raw });
            }
        }
        at = end + 2;
    }
    out.truncate(MAX_ENTRIES);
    out
}

/// The index of the `}}` that closes the `{{` at `start`.
fn matching_close(text: &str, start: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let (mut depth, mut i) = (0usize, start);
    while i + 1 < bytes.len() {
        match &bytes[i..i + 2] {
            b"{{" => {
                depth += 1;
                i += 2;
            }
            b"}}" => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
                i += 2;
            }
            _ => i += 1,
        }
    }
    None
}

/// Splits on `|` outside nested `{{ }}` and `[[ ]]`.
fn split_top_level(inner: &str) -> Vec<&str> {
    let bytes = inner.as_bytes();
    let (mut depth, mut from, mut i) = (0i32, 0usize, 0usize);
    let mut cells = Vec::new();
    while i < bytes.len() {
        match bytes[i] {
            b'{' | b'[' if bytes.get(i + 1) == Some(&bytes[i]) => {
                depth += 1;
                i += 2;
            }
            b'}' | b']' if bytes.get(i + 1) == Some(&bytes[i]) => {
                depth = (depth - 1).max(0);
                i += 2;
            }
            b'|' if depth == 0 => {
                cells.push(&inner[from..i]);
                from = i + 1;
                i += 1;
            }
            _ => i += 1,
        }
    }
    cells.push(&inner[from..]);
    cells
}
