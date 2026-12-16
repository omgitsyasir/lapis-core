//! Goldberg / GSE `achievements.json`: an object keyed by api name, or an array of objects
//! with a `name`.

use serde_json::{Map, Value};

use super::{
    AchievementFileParser, FileUnlock, ParseError, check_size, too_many, unix_time, usable_name,
};

#[derive(Debug)]
pub(crate) struct Gse;

impl AchievementFileParser for Gse {
    fn id(&self) -> &'static str {
        "gse"
    }

    fn display_name(&self) -> &'static str {
        "Goldberg / GSE"
    }

    fn default_paths(&self) -> &'static [&'static str] {
        &[
            "%APPDATA%/GSE Saves/*/achievements.json",
            "%APPDATA%/Goldberg SteamEmu Saves/*/achievements.json",
            "{InstallDir}/steam_settings/saves/*/achievements.json",
        ]
    }

    fn parse(&self, bytes: &[u8]) -> Result<Vec<FileUnlock>, ParseError> {
        check_size(bytes)?;
        let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
        let text = std::str::from_utf8(bytes).map_err(|_| ParseError::NotUtf8)?;
        let value: Value =
            serde_json::from_str(text).map_err(|e| ParseError::Json(e.to_string()))?;
        match value {
            Value::Object(entries) => {
                too_many(entries.len())?;
                let named = entries
                    .iter()
                    .map(|(name, entry)| (Some(name.as_str()), entry));
                collect(named, false)
            }
            Value::Array(entries) => {
                too_many(entries.len())?;
                collect(entries.iter().map(|entry| (None, entry)), true)
            }
            _ => Err(ParseError::Shape("neither an object nor an array")),
        }
    }
}

/// `named` holds the object key, or `None` when the entry carries its own `name`.
fn collect<'a>(
    entries: impl Iterator<Item = (Option<&'a str>, &'a Value)>,
    in_array: bool,
) -> Result<Vec<FileUnlock>, ParseError> {
    let mut unlocks = Vec::new();
    for (key, entry) in entries {
        let Value::Object(fields) = entry else {
            return Err(ParseError::Shape("an entry is not an object"));
        };
        let name = match key {
            Some(name) => Some(name),
            None if in_array => fields.get("name").and_then(Value::as_str),
            None => None,
        };
        let Some(name) = name.filter(|n| usable_name(n)) else {
            continue;
        };
        unlocks.push(entry_of(name, fields)?);
    }
    Ok(unlocks)
}

fn entry_of(name: &str, fields: &Map<String, Value>) -> Result<FileUnlock, ParseError> {
    let unlocked = match fields.get("earned") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(earned)) => *earned,
        Some(_) => return Err(ParseError::Shape("earned is not true or false")),
    };
    let seconds = fields.get("earned_time").and_then(|time| {
        time.as_i64()
            .or_else(|| time.as_f64().filter(|t| t.is_finite()).map(|t| t as i64))
    });
    Ok(FileUnlock {
        api_name: name.to_owned(),
        unlocked,
        unlocked_at: seconds.and_then(unix_time),
    })
}

#[cfg(test)]
#[path = "gse_tests.rs"]
mod tests;
