//! Store-agnostic installed-version records and their validators. Build ids are only
//! recorded and compared here; nothing downloads or fetches anything.

use std::collections::HashSet;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::GameEntity;

const MAX_TOKEN_CHARS: usize = 64;
const MAX_DEPOTS: usize = 256;
const MAX_ID_DIGITS: usize = 20;

/// A depot and the manifest of it that is installed, both opaque digit strings.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DepotRef {
    pub depot_id: String,
    pub manifest_id: Option<String>,
}

/// Who named a version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VersionSource {
    Provider,
    Manual,
}

/// The cached last answer of a provider's `version` method.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionCheck {
    pub latest_build_id: String,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub depots: Vec<DepotRef>,
    pub checked_at: DateTime<Utc>,
    /// Derived from the installed build id; see [`derive_status`].
    #[serde(default)]
    pub update_available: bool,
}

/// Why a version field is refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{field} can't be used: {reason}")]
pub struct VersionError {
    pub field: &'static str,
    pub reason: &'static str,
}

fn refuse<T>(field: &'static str, reason: &'static str) -> Result<T, VersionError> {
    Err(VersionError { field, reason })
}

fn is_token(text: &str) -> bool {
    (1..=MAX_TOKEN_CHARS).contains(&text.len())
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// Whether `text` is 1 to 20 ASCII digits.
pub fn is_digit_id(text: &str) -> bool {
    (1..=MAX_ID_DIGITS).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit())
}

/// Trims `id`; 1 to 64 chars of `A-Za-z0-9._-`. Not digit-only: any store's ids pass.
pub fn check_build_id(id: &str) -> Result<String, VersionError> {
    let id = id.trim();
    if !is_token(id) {
        return refuse(
            "buildId",
            "it is 1 to 64 characters of letters, digits, '.', '_' and '-'",
        );
    }
    Ok(id.to_owned())
}

/// Trims `branch`; blank is the default branch (`None`).
pub fn check_branch(branch: Option<&str>) -> Result<Option<String>, VersionError> {
    match branch.map(str::trim).filter(|b| !b.is_empty()) {
        None => Ok(None),
        Some(b) if is_token(b) => Ok(Some(b.to_owned())),
        Some(_) => refuse(
            "branch",
            "it is 1 to 64 characters of letters, digits, '.', '_' and '-'",
        ),
    }
}

/// Trims `label`; blank is `None`, over 64 chars or a control char is refused.
pub fn check_label(label: Option<&str>) -> Result<Option<String>, VersionError> {
    match label.map(str::trim).filter(|l| !l.is_empty()) {
        None => Ok(None),
        Some(l) if l.chars().count() > MAX_TOKEN_CHARS => {
            refuse("label", "it is over 64 characters")
        }
        Some(l) if l.chars().any(char::is_control) => refuse("label", "it has a control character"),
        Some(l) => Ok(Some(l.to_owned())),
    }
}

/// Up to 256 depots, ids as digits, no depot twice; an empty manifest id is `None`.
pub fn check_depots(depots: Vec<DepotRef>) -> Result<Vec<DepotRef>, VersionError> {
    if depots.len() > MAX_DEPOTS {
        return refuse("depots", "there are more than 256");
    }
    let mut seen = HashSet::new();
    let mut checked = Vec::with_capacity(depots.len());
    for depot in depots {
        if !is_digit_id(&depot.depot_id) {
            return refuse("depots", "a depot id is 1 to 20 digits");
        }
        let manifest_id = match depot.manifest_id.as_deref() {
            None | Some("") => None,
            Some(m) if is_digit_id(m) => Some(m.to_owned()),
            Some(_) => return refuse("depots", "a manifest id is 1 to 20 digits"),
        };
        if !seen.insert(depot.depot_id.clone()) {
            return refuse("depots", "a depot is listed twice");
        }
        checked.push(DepotRef {
            depot_id: depot.depot_id,
            manifest_id,
        });
    }
    Ok(checked)
}

/// Re-derives what is derived: whether an update is available, and each DLC's `active`.
pub fn derive_status(game: &mut GameEntity) {
    let installed = game.version.as_ref().and_then(|v| v.build_id.clone());
    if let Some(check) = game.version_check.as_mut() {
        check.update_available = installed.is_some_and(|id| id != check.latest_build_id);
    }
    for dlc in &mut game.dlc {
        dlc.active = dlc.effective_active();
    }
}

#[cfg(test)]
#[path = "installed_version_tests.rs"]
mod tests;
