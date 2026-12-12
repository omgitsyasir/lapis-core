//! What a manifest says it provides, what it asks for, and the data an overlay pack carries.

use serde::{Deserialize, Serialize};

use crate::ExtensionKind;

/// Something an extension asks to do. It decides what the engine offers it; it is not a sandbox.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Permission {
    Network,
    Server,
    GameFiles,
}

impl Permission {
    /// The manifest's spelling.
    pub fn name(self) -> &'static str {
        match self {
            Self::Network => "network",
            Self::Server => "server",
            Self::GameFiles => "gameFiles",
        }
    }
}

/// Which files an overlay pack puts over a game's own.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayRules {
    #[serde(default)]
    pub replace: Vec<ReplaceRule>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplaceRule {
    /// A bare file name, matched anywhere in the game folder, ignoring case.
    pub target: String,
    /// The path, among the manifest's `files`, of what replaces it.
    pub source: String,
}

impl ExtensionKind {
    /// What every `provides` entry of this kind starts with, before the `:`.
    pub fn capability_prefix(self) -> &'static str {
        match self {
            Self::Overlay => "overlay",
            Self::Discover => "discover",
            Self::ManifestSource => "manifest-source",
            Self::Acquisition => "acquisition",
            Self::SaveSync => "save-sync",
            Self::Preset => "preset",
        }
    }
}
