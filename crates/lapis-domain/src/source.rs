use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GameSourceKind {
    /// A folder on this computer.
    Local,
    /// A Lapis (or LANCommander) server's library.
    Server,
    /// A depot/acquisition tool.
    Depot,
    /// Legacy peer-share source kind (kept for stored JSON compatibility; no longer deliverable).
    Peer,
    /// A store catalog; knows the game but doesn't deliver it.
    Discover,
}

/// One place a game comes from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameSource {
    pub kind: GameSourceKind,
    /// The driver that serves it (`lapis-server`, `local`, a tool's id).
    pub driver_key: String,
    /// Which instance (server key, device id, peer id); empty when there's only one.
    #[serde(default)]
    pub scope: String,
    /// The source's own id for the game.
    pub external_key: String,
    #[serde(default)]
    pub label: Option<String>,
    /// The tree hash this source offers, when known.
    #[serde(default)]
    pub manifest_hash: Option<String>,
}

impl GameSource {
    pub fn new(
        kind: GameSourceKind,
        driver_key: impl Into<String>,
        external_key: impl Into<String>,
    ) -> Self {
        Self {
            kind,
            driver_key: driver_key.into(),
            scope: String::new(),
            external_key: external_key.into(),
            label: None,
            manifest_hash: None,
        }
    }
}
