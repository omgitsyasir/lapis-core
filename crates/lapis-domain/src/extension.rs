use std::collections::HashSet;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::CoreError;

const SCHEMA_VERSION: u32 = 1;
const EXECUTABLE_SUFFIXES: &[&str] = &[
    ".dll", ".exe", ".so", ".dylib", ".ps1", ".sh", ".bat", ".cmd", ".py", ".com",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ExtensionKind {
    Overlay,
    Discover,
    ManifestSource,
    Acquisition,
    SaveSync,
    /// Data only: presets and source configs.
    Preset,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionFile {
    /// Relative, `/`-separated.
    pub path: String,
    pub size: u64,
    /// BLAKE3 hex of the file's bytes.
    pub blake3: String,
}

/// `lapis-extension.json`, schema version 1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionManifest {
    #[serde(default = "schema_version")]
    pub schema_version: u32,
    pub id: String,
    pub version: String,
    pub kind: ExtensionKind,
    pub display_name: String,
    #[serde(default)]
    pub files: Vec<ExtensionFile>,
    #[serde(default)]
    pub entry_points: Vec<String>,
    /// `windows`, `linux`, `macos`; empty for all.
    #[serde(default)]
    pub platforms: Vec<String>,
    /// Base64 ed25519 public key.
    #[serde(default)]
    pub publisher_key: Option<String>,
    /// Base64 signature over the manifest's canonical form.
    #[serde(default)]
    pub signature: Option<String>,
}

fn schema_version() -> u32 {
    SCHEMA_VERSION
}

impl ExtensionManifest {
    /// Whether anything in it can run code. Such packages need a trusted signature and approval.
    pub fn is_executable(&self) -> bool {
        !self.entry_points.is_empty()
            || matches!(
                self.kind,
                ExtensionKind::Overlay | ExtensionKind::Acquisition
            )
            || self.files.iter().any(|f| {
                let path = f.path.to_ascii_lowercase();
                EXECUTABLE_SUFFIXES.iter().any(|s| path.ends_with(s))
            })
    }

    /// Checks shape only (safe id and paths, well-formed hashes), not trust or file contents.
    pub fn validate(&self) -> Result<(), CoreError> {
        let fail = |reason: String| Err(CoreError::InvalidManifest(reason));

        if self.schema_version != SCHEMA_VERSION {
            return fail(format!(
                "unsupported schema version {}",
                self.schema_version
            ));
        }
        // The id and version become folder names, so dot-only values are refused too.
        if !is_safe_name(&self.id, b".-_") {
            return fail(format!("invalid id '{}'", self.id));
        }
        if !is_safe_name(&self.version, b".-_+") {
            return fail(format!("invalid version '{}'", self.version));
        }

        let mut seen = HashSet::new();
        for file in &self.files {
            if !is_safe_relative_path(&file.path) {
                return fail(format!("unsafe path '{}'", file.path));
            }
            if !seen.insert(file.path.to_lowercase()) {
                return fail(format!("'{}' is listed twice", file.path));
            }
            if file.blake3.len() != 64 || !file.blake3.bytes().all(|b| b.is_ascii_hexdigit()) {
                return fail(format!("'{}' has no valid hash", file.path));
            }
        }

        match self
            .entry_points
            .iter()
            .find(|e| !self.files.iter().any(|f| &f.path == *e))
        {
            Some(entry) => fail(format!("entry point '{entry}' isn't one of its files")),
            None => Ok(()),
        }
    }
}

fn is_safe_name(value: &str, punctuation: &[u8]) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || punctuation.contains(&b))
        && !value.starts_with('.')
        && !value.ends_with('.')
}

fn is_safe_relative_path(path: &str) -> bool {
    !path.trim().is_empty()
        && path.len() <= 240
        && !path.contains(['\\', ':'])
        && !path.chars().any(char::is_control)
        && path.split('/').all(|part| {
            !part.is_empty()
                && part != "."
                && part != ".."
                && !part.ends_with('.')
                && !part.ends_with(' ')
        })
}

/// An installed extension (one version per id).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledExtension {
    pub id: String,
    pub version: String,
    pub kind: ExtensionKind,
    pub display_name: String,
    pub enabled: bool,
    pub is_executable: bool,
    /// Where its files are.
    pub folder: String,
    pub source_key: String,
    pub publisher_key: Option<String>,
    pub installed_at: DateTime<Utc>,
}

#[cfg(test)]
#[path = "extension_tests.rs"]
mod tests;
