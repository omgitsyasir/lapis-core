//! Probing a game folder and suggesting save paths. Both are static and offline apart from
//! the wiki lookup, which only ever sends an AppID or a title.

mod emu;
mod pcgw_parse;
mod suggest;
mod wiki;
mod wiki_http;

pub use wiki::{CargoQuery, FixtureWiki, WikiClient, WikiError};
pub use wiki_http::HttpWiki;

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
#[path = "wiki_live_tests.rs"]
mod wiki_live_tests;

use std::path::PathBuf;

use chrono::Utc;
use lapis_domain::{GameEntity, GameProbe};
use lapis_fs::{FsError, ProbeLimits, probe_folder};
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
    /// Steamworks use, anti-cheat and launcher markers. For a game of the library the result
    /// is also stored on the game as `probe`; a bare path touches no game.
    pub async fn probe_game_folder(&self, target: ProbeTarget) -> Result<GameProbe> {
        self.blocking(move |inner| probe(inner, target)).await
    }
}

fn probe(inner: &Inner, target: ProbeTarget) -> Result<GameProbe> {
    let (root, title, game_id) = match target {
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
                })?;
            (root, game.title, Some(id))
        }
        ProbeTarget::Path(path) => {
            let title = folder_name(&path);
            (path, title, None)
        }
    };
    let mut result = probe_folder(&root, &title, &ProbeLimits::default())
        .map_err(|error| lapis_fs_error(&error))?;
    result.probed_at = Some(Utc::now());
    if let Some(id) = game_id {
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
    }
}
