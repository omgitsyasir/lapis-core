//! Save nodes and manifests (`protocol/v1/lapis-sync.md` §3.6): the content-addressed pieces
//! of a save history.

use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize, Serializer};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::SnapshotCategory;

/// The JSON with every object's keys in UTF-8 byte order, and no whitespace.
pub fn canonical_json(value: &Value) -> String {
    let mut out = String::new();
    write_canonical(value, &mut out);
    out
}

fn write_canonical(value: &Value, out: &mut String) {
    match value {
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_canonical(item, out);
            }
            out.push(']');
        }
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
            out.push('{');
            for (index, key) in keys.into_iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                out.push_str(&Value::String(key.clone()).to_string());
                out.push(':');
                if let Some(item) = map.get(key) {
                    write_canonical(item, out);
                }
            }
            out.push('}');
        }
        scalar => out.push_str(&scalar.to_string()),
    }
}

/// One file of a save snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManifestFile {
    /// The key of the path rule that found the file (the portable path, or `emulator` for
    /// the emulator folder).
    pub rule: String,
    /// Inside the rule's folder; empty when the rule names the file itself.
    pub path: String,
    pub size: u64,
    pub blake3: String,
    /// Omitted for saves.
    #[serde(default, skip_serializing_if = "SnapshotCategory::is_save")]
    pub category: SnapshotCategory,
}

/// What a save node's `manifest` blob holds.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotManifest {
    pub files: Vec<ManifestFile>,
}

impl SnapshotManifest {
    /// The bytes of the manifest blob: canonical JSON, files ordered by rule, path, category.
    pub fn to_canonical_bytes(&self) -> Vec<u8> {
        let mut files: Vec<&ManifestFile> = self.files.iter().collect();
        files.sort_by(|a, b| (&a.rule, &a.path, a.category).cmp(&(&b.rule, &b.path, b.category)));
        let files: Vec<Value> = files
            .into_iter()
            .map(|file| {
                let mut entry = Map::new();
                entry.insert("rule".into(), json!(file.rule));
                entry.insert("path".into(), json!(file.path));
                entry.insert("size".into(), json!(file.size));
                entry.insert("blake3".into(), json!(file.blake3));
                if !file.category.is_save() {
                    entry.insert("category".into(), json!(file.category.as_str()));
                }
                Value::Object(entry)
            })
            .collect();
        canonical_json(&json!({ "files": files })).into_bytes()
    }
}

/// The id of a save node: BLAKE3-256 hex of the canonical JSON of `{gameId, manifest,
/// parents}`, parents sorted and without repeats.
pub fn save_node_id(game_id: &Uuid, manifest: &str, parents: &[String]) -> String {
    let mut parents = parents.to_vec();
    parents.sort();
    parents.dedup();
    let value = json!({
        "gameId": game_id.to_string(),
        "manifest": manifest,
        "parents": parents,
    });
    blake3::hash(canonical_json(&value).as_bytes())
        .to_hex()
        .to_string()
}

/// The value of a `saveNode` op.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveNodeValue {
    pub game_id: Uuid,
    pub parents: Vec<String>,
    pub manifest: String,
    pub device_id: String,
    #[serde(serialize_with = "whole_seconds")]
    pub saved_at: DateTime<Utc>,
    pub size_bytes: Option<u64>,
    pub playtime_seconds: u64,
    pub reason: Option<String>,
}

fn whole_seconds<S: Serializer>(time: &DateTime<Utc>, to: S) -> Result<S::Ok, S::Error> {
    to.serialize_str(&time.to_rfc3339_opts(SecondsFormat::Secs, true))
}

#[cfg(test)]
#[path = "save_node_tests.rs"]
mod tests;
