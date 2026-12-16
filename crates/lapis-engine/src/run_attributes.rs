//! Run attributes: opaque string key/values on a live run, set by a host or a game.

use std::collections::BTreeMap;

use lapis_domain::InvalidRunAttributes;
use lapis_launch::{LaunchError, LiveRun};
use serde_json::json;
use uuid::Uuid;

use crate::engine::Inner;
use crate::{EngineError, LapisEngine, Result};

/// The code of attributes that break the rules; `data.paths` names the offenders.
pub(crate) const INVALID_ATTRIBUTE: &str = "run.invalidAttribute";

/// The error of attributes that were refused. The message holds no key or value;
/// `data.paths` are JSON Pointers (RFC 6901) under `prefix`, one for each offender.
pub(crate) fn invalid_attributes(error: &InvalidRunAttributes, prefix: &str) -> EngineError {
    let data = json!({ "paths": error.paths(prefix) });
    EngineError::new(INVALID_ATTRIBUTE, error).with_data(Some(data))
}

/// The live run of `game_id`, from memory. Taken by services and the IPC.
pub(crate) fn live_run(inner: &Inner, game_id: Uuid) -> Option<LiveRun> {
    inner.launcher.live_run(game_id)
}

/// Every live run, by game id.
#[allow(dead_code)] // The first caller is P8-core-02.
pub(crate) fn live_runs(inner: &Inner) -> Vec<LiveRun> {
    inner.launcher.live_runs()
}

impl LapisEngine {
    /// The attributes of the run of `game_id`. Fails with `game.notRunning` when the game
    /// is not running. Since 0.1.0-beta.10.
    pub async fn run_attributes(&self, game_id: Uuid) -> Result<BTreeMap<String, String>> {
        self.run(|inner| async move {
            let run = live_run(&inner, game_id).ok_or(LaunchError::NotRunning(game_id))?;
            Ok(run.attributes)
        })
        .await
    }

    /// Sets (`Some`) or removes (`None`) attributes of a live run, all or nothing, and returns
    /// the whole map. A change that alters nothing emits nothing; a real one emits
    /// [`EngineEvent::RunAttributesChanged`](crate::EngineEvent::RunAttributesChanged).
    /// Since 0.1.0-beta.10.
    pub async fn set_run_attributes(
        &self,
        game_id: Uuid,
        changes: BTreeMap<String, Option<String>>,
    ) -> Result<BTreeMap<String, String>> {
        self.run(|inner| async move {
            match inner.launcher.set_run_attributes(game_id, changes).await {
                Ok(run) => Ok(run.attributes),
                // The paths point into the submitted map.
                Err(LaunchError::InvalidAttributes(invalid)) => {
                    Err(invalid_attributes(&invalid, ""))
                }
                Err(other) => Err(other.into()),
            }
        })
        .await
    }
}

#[cfg(test)]
#[path = "run_attributes_tests.rs"]
mod tests;
