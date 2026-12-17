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
    /// Reads the library (titles, tags, playtime, artwork links, what is being played). It
    /// gates both `service.events` delivery and the service-to-engine calls. Any kind may
    /// declare it; only a `Service` uses it. Since 0.1.0-beta.10.
    Library,
    /// Carries friend messages: a `Service` with it (and `network`) is the friend transport.
    /// Since 0.1.0-beta.12.
    Friends,
}

impl Permission {
    /// The manifest's spelling.
    pub fn name(self) -> &'static str {
        match self {
            Self::Network => "network",
            Self::Server => "server",
            Self::GameFiles => "gameFiles",
            Self::Library => "library",
            Self::Friends => "friends",
        }
    }
}

/// Which files an overlay pack puts over a game's own.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayRules {
    #[serde(default)]
    pub replace: Vec<ReplaceRule>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub add: Vec<AddRule>,
    /// What the pack is, for people and hosts; core treats every role the same.
    #[serde(default)]
    pub role: OverlayRole,
    /// A canonical-id namespace the pack stands in for, `^[a-z0-9-]{1,64}$`. Core never
    /// interprets it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emulates: Option<String>,
    /// Before each launch, run the pack's program (`entryPoints[0]`) with the sidecar
    /// `prepare` call and lay the files it stages over the game too. Schema version 2 only.
    #[serde(default, skip_serializing_if = "is_false")]
    pub prepare: bool,
    /// A failed `prepare` only warns and the launch goes on without its files. Needs `prepare`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub prepare_optional: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// What an overlay pack is. Only a label: it changes nothing about how the pack is applied.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OverlayRole {
    /// It stands in for a store's runtime.
    Emulator,
    /// It changes a game's files; what a manifest without `role` is.
    #[default]
    Patch,
    /// It adds to or changes a game's content.
    Mod,
}

/// A file an overlay pack puts into a game whether or not one is there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddRule {
    /// Relative, `/`-separated; below the game folder, or below each folder holding `beside`.
    pub path: String,
    /// The path, among the manifest's `files`, of what is written.
    pub source: String,
    /// A bare file name: `path` then goes in the folder of every game file of that name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beside: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplaceRule {
    /// A bare file name, matched anywhere in the game folder, ignoring case.
    pub target: String,
    /// The path, among the manifest's `files`, of what replaces it.
    pub source: String,
    /// The rule only applies to game files built for this machine. Schema version 2 only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arch: Option<MachineArch>,
}

/// The machine a PE, ELF or Mach-O binary is built for, as an overlay rule names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MachineArch {
    #[serde(rename = "x86")]
    X86,
    #[serde(rename = "x86_64")]
    X86_64,
    #[serde(rename = "arm64")]
    Arm64,
}

impl MachineArch {
    /// The manifest's spelling.
    pub fn name(self) -> &'static str {
        match self {
            Self::X86 => "x86",
            Self::X86_64 => "x86_64",
            Self::Arm64 => "arm64",
        }
    }
}

impl ExtensionKind {
    /// What every `provides` entry of this kind starts with, before the `:`.
    pub fn capability_prefix(self) -> &'static str {
        match self {
            Self::Overlay => "overlay",
            Self::Acquisition => "acquisition",
            Self::MetadataProvider => "metadata",
            Self::Companion => "companion",
            Self::Remote => "remote",
            Self::Service => "service",
        }
    }
}
