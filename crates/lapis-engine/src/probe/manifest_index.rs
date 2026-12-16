//! Turns the Ludusavi manifest (YAML) into `index.jsonl`: one compact line per game, written
//! while the YAML is read, so no more than one game entry is held at a time beside the
//! parser's input. Unknown keys are ignored and registry entries are skipped.

use std::collections::BTreeMap;
use std::fmt;
use std::fs::File;
use std::io::{BufReader, BufWriter, Write};
use std::path::Path;

use serde::de::{DeserializeSeed, Deserializer, Error as _, IgnoredAny, MapAccess, Visitor};
use serde::{Deserialize, Serialize};

use super::manifest_fetch::ManifestError;
use super::manifest_lookup::normalise;

/// One game of the index.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct IndexEntry {
    /// The manifest's own title.
    #[serde(rename = "t")]
    pub title: String,
    /// [`normalise`]d `title`.
    #[serde(rename = "n")]
    pub normalised: String,
    /// The title this entry is another name for.
    #[serde(rename = "a", default, skip_serializing_if = "Option::is_none")]
    pub alias: Option<String>,
    #[serde(rename = "s", default, skip_serializing_if = "Option::is_none")]
    pub steam_id: Option<u64>,
    /// The game's install folder names; the first stands for `<game>`.
    #[serde(rename = "d", default, skip_serializing_if = "Vec::is_empty")]
    pub install_dirs: Vec<String>,
    #[serde(rename = "f", default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<IndexFile>,
}

/// One `files` key of a game.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct IndexFile {
    #[serde(rename = "p")]
    pub path: String,
    /// The `when.os` values; empty for every OS.
    #[serde(rename = "o", default, skip_serializing_if = "Vec::is_empty")]
    pub os: Vec<String>,
    /// Tagged `config` and nothing else.
    #[serde(rename = "c", default)]
    pub config: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct RawEntry {
    alias: Option<String>,
    files: Option<BTreeMap<String, Option<RawFile>>>,
    #[serde(rename = "installDir")]
    install_dir: Option<BTreeMap<String, IgnoredAny>>,
    steam: Option<RawSteam>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct RawFile {
    tags: Option<Vec<String>>,
    when: Option<Vec<RawWhen>>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct RawWhen {
    os: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct RawSteam {
    id: Option<u64>,
}

/// Reads the manifest at `yaml` and writes its index to `out`. Returns how many games went in.
pub(crate) fn build_index(yaml: &Path, out: &Path) -> Result<usize, ManifestError> {
    let unwritable = |e: std::io::Error| ManifestError::Unavailable(format!("cache: {e}"));
    let input = File::open(yaml).map_err(unwritable)?;
    let mut writer = BufWriter::new(File::create(out).map_err(unwritable)?);
    let reader = serde_yaml_ng::Deserializer::from_reader(BufReader::new(input));
    let written = Lines { out: &mut writer }
        .deserialize(reader)
        .map_err(|e| ManifestError::BadResponse(e.to_string()))?;
    writer.flush().map_err(unwritable)?;
    Ok(written)
}

/// Writes each game as it is read.
struct Lines<'a, W> {
    out: &'a mut W,
}

impl<'de, W: Write> DeserializeSeed<'de> for Lines<'_, W> {
    type Value = usize;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<usize, D::Error> {
        deserializer.deserialize_map(self)
    }
}

impl<'de, W: Write> Visitor<'de> for Lines<'_, W> {
    type Value = usize;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a map of game titles")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<usize, A::Error> {
        let mut written = 0;
        while let Some(title) = map.next_key::<String>()? {
            let raw: RawEntry = map.next_value()?;
            let Some(entry) = compact(title, raw) else {
                continue;
            };
            serde_json::to_writer(&mut *self.out, &entry).map_err(A::Error::custom)?;
            self.out.write_all(b"\n").map_err(A::Error::custom)?;
            written += 1;
        }
        Ok(written)
    }
}

/// The line of one game; `None` when it has neither files nor an alias.
fn compact(title: String, raw: RawEntry) -> Option<IndexEntry> {
    let files: Vec<IndexFile> = raw
        .files
        .unwrap_or_default()
        .into_iter()
        .map(|(path, file)| {
            let file = file.unwrap_or_default();
            let tags = file.tags.unwrap_or_default();
            let mut os: Vec<String> = file
                .when
                .unwrap_or_default()
                .into_iter()
                .filter_map(|w| w.os)
                .collect();
            os.sort();
            os.dedup();
            let config = !tags.is_empty() && tags.iter().all(|t| t == "config");
            IndexFile { path, os, config }
        })
        .collect();
    if files.is_empty() && raw.alias.is_none() {
        return None;
    }
    Some(IndexEntry {
        normalised: normalise(&title),
        title,
        alias: raw.alias,
        steam_id: raw.steam.and_then(|s| s.id),
        install_dirs: raw.install_dir.unwrap_or_default().into_keys().collect(),
        files,
    })
}
