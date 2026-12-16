use std::collections::HashSet;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::{
    CoreError, ExtensionSource, OverlayRules, Permission, RemoteManifest, ServiceManifest,
};

/// The schema version new manifests are written with.
pub const SCHEMA_VERSION: u32 = 2;
/// What a manifest without `schemaVersion` is read as.
const DEFAULT_SCHEMA_VERSION: u32 = 1;
const EXECUTABLE_SUFFIXES: &[&str] = &[
    ".dll", ".exe", ".so", ".dylib", ".ps1", ".sh", ".bat", ".cmd", ".py", ".com",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ExtensionKind {
    Overlay,
    Acquisition,
    /// A program that describes games.
    MetadataProvider,
    /// A program that runs beside a game, such as its HUD.
    Companion,
    /// A program that syncs this device's data with a remote, run as a long-lived sidecar
    /// (`protocol/v1/lapis-sync.md` §6).
    Remote,
    /// A long-running program the engine supervises; reached through `extension_call`.
    Service,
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

/// `lapis-extension.json`, schema version 2 (version 1 still reads). Unknown fields are
/// ignored, so fields older manifests carry (`publisherKey`, `signature`) still read.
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
    /// Capability keys, `<kind prefix>:<key>`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub provides: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub permissions: Vec<Permission>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overlay: Option<OverlayRules>,
    /// What the extension can be configured with: a JSON Schema in core's subset (see
    /// [`check_config_schema`](crate::check_config_schema)). Schema version 2 only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_schema: Option<serde_json::Value>,
    /// What a game's settings for this extension may hold, any kind: a JSON Schema in core's
    /// subset without secrets (see [`check_game_settings_schema`](crate::check_game_settings_schema)).
    /// Schema version 2 only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_settings_schema: Option<serde_json::Value>,
    /// What a `Remote` extension carries; required for that kind and refused for any other.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote: Option<RemoteManifest>,
    /// What a `Service` extension says about its process; refused for any other kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service: Option<ServiceManifest>,
}

fn schema_version() -> u32 {
    DEFAULT_SCHEMA_VERSION
}

impl ExtensionManifest {
    /// Whether anything in it can run code. Such packages are disabled when first installed.
    pub fn is_executable(&self) -> bool {
        !self.entry_points.is_empty()
            || matches!(
                self.kind,
                ExtensionKind::Overlay
                    | ExtensionKind::Acquisition
                    | ExtensionKind::MetadataProvider
                    | ExtensionKind::Companion
                    | ExtensionKind::Remote
                    | ExtensionKind::Service
            )
            || self.files.iter().any(|f| {
                let path = f.path.to_ascii_lowercase();
                EXECUTABLE_SUFFIXES.iter().any(|s| path.ends_with(s))
            })
    }

    /// Checks shape only (safe id and paths, well-formed hashes), not file contents.
    pub fn validate(&self) -> Result<(), CoreError> {
        let fail = |reason: String| Err(CoreError::InvalidManifest(reason));

        if !(DEFAULT_SCHEMA_VERSION..=SCHEMA_VERSION).contains(&self.schema_version) {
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
        self.check_overlay()?;
        self.check_service()?;
        self.check_remote()?;
        self.check_schemas()
    }

    fn check_remote(&self) -> Result<(), CoreError> {
        let fail = |reason: String| Err(CoreError::InvalidManifest(reason));
        let Some(remote) = &self.remote else {
            return match self.kind {
                ExtensionKind::Remote => fail("a Remote extension needs a 'remote' section".into()),
                _ => Ok(()),
            };
        };
        if self.kind != ExtensionKind::Remote {
            return fail("'remote' is only for kind Remote".into());
        }
        if self.schema_version < 2 {
            return fail("remote needs schema version 2".into());
        }
        if self.entry_points.is_empty() {
            return fail("a Remote extension needs an entry point".into());
        }
        remote.problem().map_or(Ok(()), fail)
    }

    /// These values are shown to people and used as names, so a line break or other control
    /// character in them is refused.
    fn check_single_lines(&self) -> Result<(), CoreError> {
        let fields = [("displayName", &self.display_name)]
            .into_iter()
            .chain(self.platforms.iter().map(|p| ("platforms", p)))
            .chain(self.entry_points.iter().map(|e| ("entryPoints", e)));

        for (field, value) in fields {
            if value.chars().any(char::is_control) {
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
}

/// Whether `id` is a valid extension id: the rule a manifest's `id` follows.
pub fn is_valid_extension_id(id: &str) -> bool {
    is_safe_name(id, b".-_")
}

pub(crate) fn is_safe_name(value: &str, punctuation: &[u8]) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || punctuation.contains(&b))
        && !value.starts_with('.')
        && !value.ends_with('.')
}

pub(crate) fn is_safe_relative_path(path: &str) -> bool {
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

pub(crate) fn is_bare_file_name(name: &str) -> bool {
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
    /// Where it was installed from.
    pub source: ExtensionSource,
    pub installed_at: DateTime<Utc>,
    #[serde(default)]
    pub provides: Vec<String>,
    #[serde(default)]
    pub permissions: Vec<Permission>,
    /// Why it can't be used, for people.
    #[serde(default)]
    pub problem: Option<String>,
}

#[cfg(test)]
#[path = "extension_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "extension_v2_tests.rs"]
mod v2_tests;
