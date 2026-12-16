//! The `presenceText` method of a metadata provider (Since 0.1.0-beta.10): what it is asked,
//! and how its answer is read. Every member of an answer is untrusted, and a bad one is not
//! an error: it is an empty answer, which the engine caches as a negative result.

use std::collections::BTreeMap;
use std::path::Path;

use lapis_domain::{MAX_PRESENCE_BYTES, PresenceTable, PresenceText, capped_max_age};
use serde::Serialize;
use serde_json::{Map, Value};

use crate::wire::{PROTOCOL_VERSION, request_line};

/// The longest stdout line of a `presenceText`. It is above [`MAX_PRESENCE_BYTES`] so that an
/// answer over that limit is read and becomes an empty one instead of failing the call.
pub(crate) const MAX_PRESENCE_LINE: usize = 8 * 1024 * 1024;

/// What to ask a provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresenceTextRequest {
    /// The provider's own id for the game.
    pub external_id: String,
    /// BCP 47, like `de-DE`.
    pub language: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PresenceParams<'a> {
    protocol_version: u32,
    capability: &'a str,
    external_id: &'a str,
    language: &'a str,
    data_dir: &'a Path,
}

/// The request's line, newline included. Fails on a path that is not UTF-8.
pub(crate) fn presence_line(
    capability: &str,
    request: &PresenceTextRequest,
    data_dir: &Path,
) -> Result<Vec<u8>, serde_json::Error> {
    let params = PresenceParams {
        protocol_version: PROTOCOL_VERSION,
        capability,
        external_id: &request.external_id,
        language: &request.language,
        data_dir,
    };
    request_line("presenceText", &params)
}

/// Reads the result of a `presenceText` leniently, for the decoder of the conversation.
pub(crate) fn presence(result: Value) -> Result<PresenceText, String> {
    Ok(read_presence(&result))
}

/// Reads a provider's result. A non-string token value, a missing `format`, a result that is
/// not an object or is over a limit gives an empty answer: no tokens, no fallback, `format`
/// and `language` kept when readable, and `maxAgeSeconds` and `fetchedAtMs` as given.
pub(crate) fn read_presence(result: &Value) -> PresenceText {
    let empty = |format: &str, language: &str, result: &Value| PresenceText {
        format: format.to_owned(),
        language: language.to_owned(),
        tokens: BTreeMap::new(),
        fallback: None,
        fetched_at_ms: fetched_at(result),
        max_age_seconds: capped_max_age(result.get("maxAgeSeconds").and_then(Value::as_u64)),
    };
    let Some(members) = result.as_object() else {
        return empty("", "", result);
    };
    let text = |name: &str| members.get(name).and_then(Value::as_str);
    let (format, language) = (text("format"), text("language"));
    let (Some(format), Some(language)) = (format, language) else {
        return empty(
            format.unwrap_or_default(),
            language.unwrap_or_default(),
            result,
        );
    };
    let Some(tokens) = tokens_of(members.get("tokens")) else {
        return empty(format, language, result);
    };
    let fallback = match members.get("fallback") {
        None | Some(Value::Null) => None,
        Some(Value::Object(table)) => match table_of(table) {
            Some(table) => Some(table),
            None => return empty(format, language, result),
        },
        Some(_) => return empty(format, language, result),
    };
    let read = PresenceText {
        format: format.to_owned(),
        language: language.to_owned(),
        tokens,
        fallback,
        fetched_at_ms: fetched_at(result),
        max_age_seconds: capped_max_age(result.get("maxAgeSeconds").and_then(Value::as_u64)),
    };
    if !read.within_limits() || result.to_string().len() > MAX_PRESENCE_BYTES {
        return empty(format, language, result);
    }
    read
}

fn fetched_at(result: &Value) -> i64 {
    result
        .get("fetchedAtMs")
        .and_then(Value::as_i64)
        .unwrap_or(0)
}

/// An absent `tokens` is an empty table; anything but an object of strings is `None`.
fn tokens_of(value: Option<&Value>) -> Option<BTreeMap<String, String>> {
    match value {
        None => Some(BTreeMap::new()),
        Some(Value::Object(tokens)) => tokens
            .iter()
            .map(|(name, value)| Some((name.clone(), value.as_str()?.to_owned())))
            .collect(),
        Some(_) => None,
    }
}

fn table_of(table: &Map<String, Value>) -> Option<PresenceTable> {
    Some(PresenceTable {
        language: table.get("language")?.as_str()?.to_owned(),
        tokens: tokens_of(table.get("tokens"))?,
    })
}

#[cfg(test)]
#[path = "presence_wire_tests.rs"]
mod tests;
