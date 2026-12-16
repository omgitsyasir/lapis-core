//! Probing a game folder and suggesting save paths. Both are static and offline apart from
//! the wiki lookup, which only ever sends an AppID or a title.

mod emu;
mod manifest_cache;
mod manifest_fetch;
mod manifest_index;
mod manifest_lookup;
mod pcgw_parse;
mod suggest;
mod suggest_markers;
mod suggest_merge;
mod suggestions;
mod wiki;
mod wiki_http;

pub(crate) use manifest_cache::SaveManifest;
pub use manifest_cache::{Clock, SystemClock};
pub use manifest_fetch::{Fetched, FixtureManifest, HttpManifest, ManifestError, ManifestFetcher};
pub use wiki::{CargoQuery, FixtureWiki, WikiClient, WikiError};
pub use wiki_http::HttpWiki;

/// The sources of suggestions that are asked over the network.
#[derive(Debug)]
pub(crate) struct Suggesters {
    pub wiki: std::sync::Arc<dyn WikiClient>,
    pub manifest: SaveManifest,
}

#[cfg(test)]
#[path = "manifest_tests.rs"]
pub(crate) mod manifest_tests;
#[cfg(test)]
#[path = "pcgw_parse_tests.rs"]
mod pcgw_parse_tests;
#[cfg(test)]
#[path = "probe_tests.rs"]
mod probe_tests;
#[cfg(test)]
#[path = "schema_tests.rs"]
mod schema_tests;
#[cfg(test)]
#[path = "suggest_tests.rs"]
mod suggest_tests;
#[cfg(test)]
#[path = "suggestions_tests.rs"]
mod suggestions_tests;
#[cfg(test)]
#[path = "wiki_live_tests.rs"]
mod wiki_live_tests;

use std::path::PathBuf;

use chrono::Utc;
use lapis_domain::{GameEntity, GameProbe};
use lapis_fs::{FsError, ProbeLimits, probe_folder_hints};
use lapis_store::StoreError;
use uuid::Uuid;

use crate::engine::Inner;
use crate::probe_dto::ProbeTarget;
use crate::{EngineError, LapisEngine, Result};

pub(crate) fn known_game(inner: &Inner, id: Uuid) -> Result<GameEntity> {
    let game = inner.store.game(id)?;
    Ok(game.ok_or_else(|| StoreError::NotFound {
        entity: "game",
        id: id.to_string(),
    })?)
}

impl LapisEngine {
    /// Looks into a game folder without running anything in it: likely executables,
    /// Steamworks use, anti-cheat and launcher markers, and rules worth adding (see
    /// [`LapisEngine::suggestions`]). For a game of the library the result is also stored on
    /// the game as `probe`; a bare path touches no game.
    pub async fn probe_game_folder(&self, target: ProbeTarget) -> Result<GameProbe> {
        self.blocking(move |inner| probe(inner, target)).await
    }
}

fn probe(inner: &Inner, target: ProbeTarget) -> Result<GameProbe> {
    let (root, title, game) = match target {
        ProbeTarget::Game(id) => {
            let game = known_game(inner, id)?;
            let root = game
                .install_dir
                .clone()
                .filter(|_| game.is_installed_here())
                .ok_or_else(|| EngineError {
                    code: "game.notInstalled",
                    message: format!("{} is not installed on this device", game.title),
                    notices: Vec::new(),
                    data: None,
                })?;
            (root, game.title.clone(), Some(game))
        }
        ProbeTarget::Path(path) => {
            let title = folder_name(&path);
            (path, title, None)
        }
    };
    let (mut result, hints) = probe_folder_hints(&root, &title, &ProbeLimits::default())
        .map_err(|error| lapis_fs_error(&error))?;
    result.probed_at = Some(Utc::now());
    let subject = suggestions::Subject {
        title: &title,
        canonical_id: game.as_ref().map(|g| &g.canonical_id),
        game: game.as_ref(),
        folder: Some((&result, &hints)),
    };
    let found = suggestions::suggest_all(inner, &subject);
    result.suggested_save_paths = found.save_paths;
    result.suggested_achievement_sources = found.achievement_sources;
    result.suggested_config_paths = found.config_paths;
    result.suggestion_warnings = found.warnings;
    if let Some(id) = game.map(|g| g.id) {
        result.will_use_emu = result.steamworks.is_some() && emu::has_enabled_emulator(inner, id)?;
        let stored = result.clone();
        let ((), game) = inner.store.edit_game(id, move |game| {
            game.probe = Some(stored);
            Ok(())
        })?;
        inner.changed(game.id);
    }
    Ok(result)
}

fn folder_name(path: &std::path::Path) -> String {
    let name: Option<PathBuf> = path.file_name().map(PathBuf::from);
    name.map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// A folder that is not there is the same as a game that is not installed.
fn lapis_fs_error(error: &FsError) -> EngineError {
    let code = match error {
        FsError::MissingRoot(_) => "game.notInstalled",
        _ => "internal",
    };
    EngineError {
        code,
        message: error.to_string(),
        notices: Vec::new(),
        data: None,
    }
}
