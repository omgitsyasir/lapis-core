use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    AchievementSource, ArtworkSet, CanonicalId, CapabilityContext, ConfigPathRule, ConfigProfile,
    CoreError, DlcEntry, EffectiveDetails, GameCapabilities, GameMetadata, GameProbe,
    GameProcessor, GameScripts, GameSource, GameState, GameSyncState, GameVersion, LaunchAction,
    OverlayState, PlaytimeLedger, ProtectionInfo, RomEntry, RuleSuggestion, SavePathRule,
    UserDetails, UserDetailsError, VersionCheck, check_title, derive_status,
};

/// How the files of an install got there.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum InstallOrigin {
    /// A transfer delivered them.
    #[default]
    Transfer,
    /// They were already on disk and the user added them; a transfer never writes over them.
    Adopted,
}

/// The one shape every client binds to, whatever the game's sources.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameEntity {
    /// The record's immutable id.
    pub id: Uuid,
    pub canonical_id: CanonicalId,
    pub title: String,
    #[serde(default)]
    pub state: GameState,
    /// Why it's `Staged` or `Broken`.
    #[serde(default)]
    pub state_detail: Option<String>,
    #[serde(default)]
    pub install_dir: Option<PathBuf>,
    #[serde(default)]
    pub install_origin: InstallOrigin,
    #[serde(default)]
    pub install_size_bytes: Option<u64>,
    /// `tree:blake3:{hex}` of the base install, when hashed.
    #[serde(default)]
    pub tree_hash: Option<String>,
    /// The installed build, when something said which.
    #[serde(default)]
    pub version: Option<GameVersion>,
    /// The newest build known to be on offer.
    #[serde(default)]
    pub available_version: Option<GameVersion>,
    /// The last answer of a provider's `version` check; `update_available` is derived.
    #[serde(default)]
    pub version_check: Option<VersionCheck>,
    #[serde(default)]
    pub dlc: Vec<DlcEntry>,
    #[serde(default)]
    pub sources: Vec<GameSource>,
    #[serde(default)]
    pub metadata: GameMetadata,
    #[serde(default)]
    pub artwork: ArtworkSet,
    #[serde(default)]
    pub actions: Vec<LaunchAction>,
    #[serde(default)]
    pub scripts: GameScripts,
    #[serde(default)]
    pub roms: Vec<RomEntry>,
    #[serde(default)]
    pub save_paths: Vec<SavePathRule>,
    /// Files the game (or a layer on it) writes its unlocks to; read while it runs.
    #[serde(default)]
    pub achievement_sources: Vec<AchievementSource>,
    /// The game's config files; see [`ConfigPathRule`].
    #[serde(default)]
    pub config_paths: Vec<ConfigPathRule>,
    #[serde(default)]
    pub config_profiles: Vec<ConfigProfile>,
    #[serde(default)]
    pub playtime: PlaytimeLedger,
    #[serde(default)]
    pub overlay: OverlayState,
    /// Derived, never authoritative: call [`GameEntity::refresh_capabilities`].
    #[serde(default)]
    pub capabilities: GameCapabilities,
    /// The player's own overrides; see [`UserDetails`].
    #[serde(default)]
    pub user: UserDetails,
    /// Derived, never stored: see `refresh_capabilities`.
    #[serde(default)]
    pub effective: EffectiveDetails,
    /// The last static folder probe, when one ran.
    #[serde(default)]
    pub probe: Option<GameProbe>,
    /// The executable processor choice and its last run.
    #[serde(default)]
    pub processor: GameProcessor,
    /// Save path hints a provider's `describe` sent; suggested, never applied.
    #[serde(default)]
    pub suggested_save_paths: Vec<RuleSuggestion<SavePathRule>>,
    /// Config path hints a provider's `describe` sent; suggested, never applied.
    #[serde(default)]
    pub suggested_config_paths: Vec<RuleSuggestion<ConfigPathRule>>,
    /// Derived, never stored: where the game stands with sync.
    #[serde(default)]
    pub sync: GameSyncState,
    /// Derived, never stored: the other records this one stands for (merged aliases).
    #[serde(default)]
    pub aliases: Vec<Uuid>,
}

impl GameEntity {
    pub fn new(canonical_id: CanonicalId, title: impl Into<String>) -> Self {
        Self {
            id: Uuid::new_v4(),
            canonical_id,
            title: title.into(),
            state: GameState::default(),
            state_detail: None,
            install_dir: None,
            install_origin: InstallOrigin::default(),
            install_size_bytes: None,
            tree_hash: None,
            version: None,
            available_version: None,
            version_check: None,
            dlc: Vec::new(),
            sources: Vec::new(),
            metadata: GameMetadata::default(),
            artwork: ArtworkSet::default(),
            actions: Vec::new(),
            scripts: GameScripts::default(),
            roms: Vec::new(),
            save_paths: Vec::new(),
            achievement_sources: Vec::new(),
            config_paths: Vec::new(),
            config_profiles: Vec::new(),
            playtime: PlaytimeLedger::default(),
            overlay: OverlayState::default(),
            capabilities: GameCapabilities::default(),
            user: UserDetails::default(),
            effective: EffectiveDetails::default(),
            probe: None,
            processor: GameProcessor::default(),
            suggested_save_paths: Vec::new(),
            suggested_config_paths: Vec::new(),
            sync: GameSyncState::default(),
            aliases: Vec::new(),
        }
    }

    pub fn is_installed_here(&self) -> bool {
        self.install_dir
            .as_ref()
            .is_some_and(|dir| !dir.as_os_str().is_empty())
    }

    /// Moves to `to`, dropping the previous state's detail.
    pub fn transition_to(&mut self, to: GameState) -> Result<(), CoreError> {
        if to != self.state {
            self.state = self.state.transition(to)?;
            self.state_detail = None;
        }
        Ok(())
    }

    /// Why the game must not be suspended, given what was `found` in its install; `None`
    /// when it may be. Kernel anti-cheat and a multiplayer-only game are refused: the one
    /// may ban the player, the other drops the connection.
    pub fn suspend_refusal(&self, found: &ProtectionInfo) -> Option<String> {
        let anti_cheat = self.metadata.protection.merge(found).kernel_anti_cheat();
        if !anti_cheat.is_empty() {
            return Some(anti_cheat.join(", "));
        }
        let online_only =
            !self.metadata.singleplayer && !self.metadata.multiplayer_modes.is_empty();
        online_only.then(|| "it is multiplayer only".to_owned())
    }

    /// Recomputes every derived field: the capabilities and the effective details.
    pub fn refresh_capabilities(&mut self, context: &CapabilityContext) {
        self.capabilities = GameCapabilities::compute(self, context);
        self.effective = EffectiveDetails::of(self);
        derive_status(self);
    }

    /// Renames the game; the title is edited directly, not overridden.
    pub fn set_title(&mut self, title: &str) -> Result<(), UserDetailsError> {
        self.title = check_title(title)?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "game_tests.rs"]
mod tests;
