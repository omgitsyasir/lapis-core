//! How a [`GameEntity`] is stored: a synced [`GameRecord`] and a per-device
//! [`DeviceInstall`] (`protocol/v1/lapis-sync.md` §1). The entity stays the DTO hosts bind to;
//! this split only decides which stored part holds each field. The JSON-document form of the
//! split is in `game_split_doc`.

use std::path::PathBuf;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    AchievementSource, ArtworkImage, ArtworkSet, CanonicalId, ConfigPathRule, ConfigProfile,
    DlcEntry, GameEntity, GameMetadata, GameProbe, GameProcessor, GameScripts, GameSource,
    GameState, GameVersion, InstallOrigin, LaunchAction, OverlayState, RomEntry, RuleSuggestion,
    SavePathRule, UserDetails, VersionCheck,
};

/// The shared part of a game: what every device of the library agrees on (last writer wins).
/// Playtime lives in its own tables; capabilities and effective details are derived.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameRecord {
    /// The immutable id; also the key of the install part.
    pub id: Uuid,
    pub canonical_id: CanonicalId,
    pub title: String,
    /// The DLC the game has, without this device's install flags.
    #[serde(default)]
    pub dlc: Vec<DlcCatalogEntry>,
    #[serde(default)]
    pub sources: Vec<GameSource>,
    #[serde(default)]
    pub metadata: GameMetadata,
    #[serde(default)]
    pub artwork: ArtworkSet,
    #[serde(default)]
    pub actions: Vec<LaunchAction>,
    #[serde(default)]
    pub roms: Vec<RomEntry>,
    #[serde(default)]
    pub save_paths: Vec<SavePathRule>,
    #[serde(default)]
    pub achievement_sources: Vec<AchievementSource>,
    #[serde(default)]
    pub config_paths: Vec<ConfigPathRule>,
    /// Stays in the record until config profiles are an entity of their own.
    #[serde(default)]
    pub config_profiles: Vec<ConfigProfile>,
    #[serde(default)]
    pub user: UserDetails,
}

/// A [`DlcEntry`] without the install flags: what the game offers, the same on every device.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DlcCatalogEntry {
    pub canonical_id: Option<CanonicalId>,
    pub name: String,
    pub description: Option<String>,
    pub owned: bool,
    pub size_bytes: Option<u64>,
    pub released_on: Option<DateTime<Utc>>,
    pub header: Option<ArtworkImage>,
}

/// What is true of a game on this device only. Never synced.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DeviceInstall {
    pub state: GameState,
    pub state_detail: Option<String>,
    pub install_dir: Option<PathBuf>,
    pub install_origin: InstallOrigin,
    pub install_size_bytes: Option<u64>,
    pub tree_hash: Option<String>,
    pub version: Option<GameVersion>,
    /// A provider cache: each device asks again.
    pub available_version: Option<GameVersion>,
    pub version_check: Option<VersionCheck>,
    /// The install flags of the record's DLC, matched by canonical id or else name.
    pub dlc: Vec<DlcInstall>,
    /// Never synced: a script from another device is code.
    pub scripts: GameScripts,
    pub overlay: OverlayState,
    pub probe: Option<GameProbe>,
    pub processor: GameProcessor,
    /// Hint caches: each device asks its own providers.
    pub suggested_save_paths: Vec<RuleSuggestion<SavePathRule>>,
    pub suggested_config_paths: Vec<RuleSuggestion<ConfigPathRule>>,
}

/// This device's flags for one DLC; `canonical_id` and `name` are the match keys.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DlcInstall {
    pub canonical_id: Option<CanonicalId>,
    pub name: String,
    pub installed: bool,
    pub active_override: Option<bool>,
}

impl GameEntity {
    /// The stored parts. Every field is named here, so a new `GameEntity` field fails to
    /// compile until it is classified.
    pub fn split(&self) -> (GameRecord, DeviceInstall) {
        let GameEntity {
            id,
            canonical_id,
            title,
            state,
            state_detail,
            install_dir,
            install_origin,
            install_size_bytes,
            tree_hash,
            version,
            available_version,
            version_check,
            dlc,
            sources,
            metadata,
            artwork,
            mut actions,
            scripts,
            roms,
            save_paths,
            achievement_sources,
            config_paths,
            config_profiles,
            playtime: _,
            overlay,
            capabilities: _,
            user,
            effective: _,
            probe,
            processor,
            suggested_save_paths,
            suggested_config_paths,
            sync: _,
            aliases: _,
        } = self.clone();

        actions.iter_mut().for_each(|action| action.pending = false);
        let mut catalog = Vec::with_capacity(dlc.len());
        let mut flags = Vec::with_capacity(dlc.len());
        for entry in dlc {
            flags.push(DlcInstall {
                canonical_id: entry.canonical_id.clone(),
                name: entry.name.clone(),
                installed: entry.installed,
                active_override: entry.active_override,
            });
            catalog.push(DlcCatalogEntry {
                canonical_id: entry.canonical_id,
                name: entry.name,
                description: entry.description,
                owned: entry.owned,
                size_bytes: entry.size_bytes,
                released_on: entry.released_on,
                header: entry.header,
            });
        }

        let record = GameRecord {
            id,
            canonical_id,
            title,
            dlc: catalog,
            sources,
            metadata,
            artwork,
            actions,
            roms,
            save_paths,
            achievement_sources,
            config_paths,
            config_profiles,
            user,
        };
        let install = DeviceInstall {
            state,
            state_detail,
            install_dir,
            install_origin,
            install_size_bytes,
            tree_hash,
            version,
            available_version,
            version_check,
            dlc: flags,
            scripts,
            overlay,
            probe,
            processor,
            suggested_save_paths,
            suggested_config_paths,
        };
        (record, install)
    }

    /// The entity of a record and this device's install part. Playtime, capabilities and
    /// effective details are left default for the caller to fill. Each record DLC takes the
    /// first unused flags with its canonical id (when it has one), else its name; DLC without
    /// flags are not installed, and flags without DLC are dropped.
    pub fn join(record: GameRecord, install: DeviceInstall) -> GameEntity {
        let DeviceInstall {
            state,
            state_detail,
            install_dir,
            install_origin,
            install_size_bytes,
            tree_hash,
            version,
            available_version,
            version_check,
            dlc: flags,
            scripts,
            overlay,
            probe,
            processor,
            suggested_save_paths,
            suggested_config_paths,
        } = install;

        let mut used = vec![false; flags.len()];
        let dlc = record
            .dlc
            .into_iter()
            .map(|entry| {
                let found = flags.iter().enumerate().position(|(i, flag)| {
                    !used[i]
                        && match &entry.canonical_id {
                            Some(id) => flag.canonical_id.as_ref() == Some(id),
                            None => flag.name == entry.name,
                        }
                });
                let flag = found.map(|i| {
                    used[i] = true;
                    &flags[i]
                });
                let mut joined = DlcEntry {
                    canonical_id: entry.canonical_id,
                    name: entry.name,
                    description: entry.description,
                    owned: entry.owned,
                    installed: flag.is_some_and(|f| f.installed),
                    active_override: flag.and_then(|f| f.active_override),
                    active: false,
                    size_bytes: entry.size_bytes,
                    released_on: entry.released_on,
                    header: entry.header,
                };
                joined.active = joined.effective_active();
                joined
            })
            .collect();

        GameEntity {
            id: record.id,
            canonical_id: record.canonical_id,
            title: record.title,
            state,
            state_detail,
            install_dir,
            install_origin,
            install_size_bytes,
            tree_hash,
            version,
            available_version,
            version_check,
            dlc,
            sources: record.sources,
            metadata: record.metadata,
            artwork: record.artwork,
            actions: record.actions,
            scripts,
            roms: record.roms,
            save_paths: record.save_paths,
            achievement_sources: record.achievement_sources,
            config_paths: record.config_paths,
            config_profiles: record.config_profiles,
            playtime: Default::default(),
            overlay,
            capabilities: Default::default(),
            user: record.user,
            effective: Default::default(),
            probe,
            processor,
            suggested_save_paths,
            suggested_config_paths,
            sync: Default::default(),
            aliases: Vec::new(),
        }
    }
}

#[cfg(test)]
#[path = "game_split_tests.rs"]
mod tests;
