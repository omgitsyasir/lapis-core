use serde::{Deserialize, Serialize};

use crate::{ConnectivityState, GameEntity, GameSourceKind, GameState, SetupStatus};

/// What's reachable now, for [`GameCapabilities::compute`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapabilityContext {
    pub connectivity: ConnectivityState,
    /// Saves can be kept in a folder on this computer.
    pub local_save_backups: bool,
    /// The P2P sidecar is running.
    pub p2p_available: bool,
}

impl Default for CapabilityContext {
    fn default() -> Self {
        Self {
            connectivity: ConnectivityState::default(),
            local_save_backups: true,
            p2p_available: false,
        }
    }
}

/// What the player can do with a game here and now. Clients show an action only when it's true.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GameCapabilities {
    pub can_play: bool,
    pub can_install: bool,
    pub can_uninstall: bool,
    pub can_configure_overlay: bool,
    pub can_verify_tree_hash: bool,
    pub can_sync_saves: bool,
    #[serde(rename = "canShareP2P")]
    pub can_share_p2p: bool,
    pub can_report_issue: bool,
    pub shows_server_cloud_status: bool,
    pub can_manage_server_library: bool,
    pub has_server_tools: bool,
    /// Whether the game can be launched here: derived, see [`SetupStatus`].
    pub setup: SetupStatus,
}

impl GameCapabilities {
    /// Pure: the same game and context always give the same answer.
    pub fn compute(game: &GameEntity, context: &CapabilityContext) -> Self {
        use GameState::*;

        let server = context
            .connectivity
            .server_key
            .as_deref()
            .is_some_and(|key| {
                game.sources
                    .iter()
                    .any(|s| s.kind == GameSourceKind::Server && s.scope.eq_ignore_ascii_case(key))
            });
        let server_online = server && context.connectivity.server_online();
        let installed_here = game.is_installed_here();
        // Something here can deliver its files: the server while online, a depot tool or a peer.
        let deliverable = server_online
            || game
                .sources
                .iter()
                .any(|s| matches!(s.kind, GameSourceKind::Depot | GameSourceKind::Peer));
        let state = game.state;

        Self {
            can_play: state == Installed && installed_here,
            can_install: matches!(state, Available | Catalog | Broken) && deliverable,
            can_uninstall: installed_here && matches!(state, Installed | Staged | Broken),
            can_configure_overlay: installed_here && matches!(state, Installed | Staged),
            can_verify_tree_hash: installed_here && state.has_files(),
            can_sync_saves: installed_here && (server || context.local_save_backups),
            can_share_p2p: installed_here
                && state == Installed
                && context.p2p_available
                && game.tree_hash.as_ref().is_some_and(|h| !h.is_empty()),
            can_report_issue: server_online,
            shows_server_cloud_status: server,
            can_manage_server_library: server_online,
            has_server_tools: server_online,
            setup: SetupStatus::of(game),
        }
    }
}

#[cfg(test)]
#[path = "capabilities_tests.rs"]
mod tests;
