use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::ProtectionInfo;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OverlaySafety {
    Automatic,
    /// May work; the player confirms first.
    AskFirst,
    /// Never apply.
    Blocked,
    /// Nothing for the overlay to do here.
    NotApplicable,
}

impl OverlaySafety {
    /// The safety a plan must have given what's known about the game's protection.
    pub fn for_protection(protection: &ProtectionInfo, wanted: Self) -> Self {
        if protection.blocks_automatic_overlay() {
            Self::Blocked
        } else if protection.is_known() && wanted == Self::Automatic {
            Self::AskFirst
        } else {
            wanted
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayFileChange {
    pub relative_path: String,
    /// The original is kept in `.lapis-vanilla/`.
    pub replaces_original: bool,
}

/// Files applied over the base install.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayLayer {
    pub provider_key: String,
    pub version: Option<String>,
    /// Hash of the overlay's files alone.
    pub tree_hash: Option<String>,
    pub applied_at: DateTime<Utc>,
    #[serde(default)]
    pub files: Vec<OverlayFileChange>,
}

/// The overlays on a game, in the order applied. Empty means the base install is untouched.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OverlayState {
    pub layers: Vec<OverlayLayer>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protection_lowers_what_an_overlay_may_do() {
        use OverlaySafety::*;
        let unknown = ProtectionInfo::default();
        let known = ProtectionInfo {
            drm: vec!["SteamStub".into()],
            ..Default::default()
        };
        let invasive = ProtectionInfo {
            drm: vec!["Denuvo".into()],
            ..Default::default()
        };

        assert_eq!(
            OverlaySafety::for_protection(&unknown, Automatic),
            Automatic
        );
        assert_eq!(OverlaySafety::for_protection(&known, Automatic), AskFirst);
        assert_eq!(OverlaySafety::for_protection(&invasive, AskFirst), Blocked);
    }
}
