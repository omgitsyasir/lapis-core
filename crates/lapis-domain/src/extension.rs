use std::collections::HashSet;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::{CoreError, OverlayRules, Permission};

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
    /// Capability keys, `<kind prefix>:<key>`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub provides: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub permissions: Vec<Permission>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overlay: Option<OverlayRules>,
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

        if let Some(entry) = self
            .entry_points
            .iter()
            .find(|e| !self.files.iter().any(|f| &f.path == *e))
        {
            return fail(format!("entry point '{entry}' isn't one of its files"));
        }

        self.check_single_lines()?;
        self.check_provides()?;
        self.check_overlay()
    }

    /// The signed form is one field per line, so a line break could forge one.
    fn check_single_lines(&self) -> Result<(), CoreError> {
        let fields = [("displayName", Some(&self.display_name))]
            .into_iter()
            .chain(self.platforms.iter().map(|p| ("platforms", Some(p))))
            .chain(self.entry_points.iter().map(|e| ("entryPoints", Some(e))))
            .chain([
                ("publisherKey", self.publisher_key.as_ref()),
                ("signature", self.signature.as_ref()),
            ]);

        for (field, value) in fields {
            if value.is_some_and(|v| v.chars().any(char::is_control)) {
                return Err(CoreError::InvalidManifest(format!(
                    "control character in {field}"
                )));
            }
        }
        Ok(())
    }

    fn check_provides(&self) -> Result<(), CoreError> {
        let fail = |reason: String| Err(CoreError::InvalidManifest(reason));
        let prefix = self.kind.capability_prefix();

        let mut seen = HashSet::new();
        for entry in &self.provides {
            let valid = entry
                .split_once(':')
                .is_some_and(|(found, key)| found == prefix && is_capability_key(key));
            if !valid {
                return fail(format!("'{entry}' isn't a {prefix}:<key> capability"));
            }
            if !seen.insert(entry) {
                return fail(format!("'{entry}' is provided twice"));
            }
        }

        let mut seen = HashSet::new();
        match self.permissions.iter().find(|p| !seen.insert(**p)) {
            Some(repeated) => fail(format!("permission '{}' is listed twice", repeated.name())),
            None => Ok(()),
        }
    }

    fn check_overlay(&self) -> Result<(), CoreError> {
        let fail = |reason: String| Err(CoreError::InvalidManifest(reason));
        let Some(rules) = &self.overlay else {
            return Ok(());
        };
        if self.kind != ExtensionKind::Overlay {
            return fail("overlay rules need kind Overlay".into());
        }
        if !self.permissions.contains(&Permission::GameFiles) {
            return fail("overlay rules need the gameFiles permission".into());
        }

        let mut targets = HashSet::new();
        for rule in &rules.replace {
            if !is_bare_file_name(&rule.target) {
                return fail(format!("unsafe overlay target '{}'", rule.target));
            }
            if !targets.insert(rule.target.to_lowercase()) {
                return fail(format!("overlay target '{}' is listed twice", rule.target));
            }
            if !self.files.iter().any(|f| f.path == rule.source) {
                return fail(format!(
                    "overlay source '{}' isn't one of its files",
                    rule.source
                ));
            }
        }
        Ok(())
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

fn is_capability_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 64
        && key
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'.' | b'_' | b'-'))
}

fn is_bare_file_name(name: &str) -> bool {
    !name.contains('/') && is_safe_relative_path(name)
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
    #[serde(default)]
    pub provides: Vec<String>,
    #[serde(default)]
    pub permissions: Vec<Permission>,
}

#[cfg(test)]
#[path = "extension_tests.rs"]
mod tests;
