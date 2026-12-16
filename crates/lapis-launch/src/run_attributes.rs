//! The attributes of the runs this launcher knows, and the `runId` of each. A run's entry is
//! made at the claim, changed under one lock that also emits the event (so every listener
//! sees changes in the order they were made) and removed with the run. The device-local
//! setting `launch.runAttributes.<gameId>` lets an engine that adopts a game it did not
//! start keep the same `runId` and attributes. Values are never logged.

use std::collections::BTreeMap;
use std::sync::{Arc, MutexGuard, PoisonError};

use lapis_domain::{RUN_ATTRIBUTES_PREFIX, RunAttributes, SettingKey, apply_run_attribute_changes};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::launcher::Engine;
use crate::{GameLauncher, LaunchError, LaunchEvent, Result};

/// A run that is live: its id and its attributes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveRun {
    pub game_id: Uuid,
    /// Made for each launch, and kept by an engine that adopts the run.
    pub run_id: Uuid,
    pub attributes: RunAttributes,
}

/// What `launch.runAttributes.<gameId>` holds.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RunAttributesRecord {
    pub run_id: Uuid,
    #[serde(default)]
    pub attributes: RunAttributes,
}

pub(crate) fn run_attributes_key(game_id: Uuid) -> SettingKey<RunAttributesRecord> {
    SettingKey::scoped(&RUN_ATTRIBUTES_PREFIX, game_id)
}

impl Engine {
    pub(crate) fn runs(&self) -> MutexGuard<'_, BTreeMap<Uuid, LiveRun>> {
        // Every change is a single insert or remove, or a whole replaced map.
        self.runs.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Writes the record. A failure leaves memory as the truth.
    fn store_run(&self, run: &LiveRun) {
        let record = RunAttributesRecord {
            run_id: run.run_id,
            attributes: run.attributes.clone(),
        };
        let _ = self
            .store
            .set_setting(&run_attributes_key(run.game_id), &record);
    }
}

/// A new run of `game_id`. Called where the game is claimed.
pub(crate) fn begin(engine: &Engine, game_id: Uuid, attributes: RunAttributes) {
    let run = LiveRun {
        game_id,
        run_id: Uuid::new_v4(),
        attributes,
    };
    engine.store_run(&run);
    engine.runs().insert(game_id, run);
}

/// The run is over, or never started.
pub(crate) fn end(engine: &Engine, game_id: Uuid) {
    engine.runs().remove(&game_id);
    let _ = engine
        .store
        .remove_setting(run_attributes_key(game_id).name());
}

/// Takes over the runs of games an earlier engine started, and drops the records of runs
/// that are over.
pub(crate) fn adopt_all(engine: &Engine, still_running: &[Uuid]) {
    let stale = engine
        .store
        .setting_keys(&RUN_ATTRIBUTES_PREFIX, "")
        .unwrap_or_default();
    for name in stale {
        let running = still_running
            .iter()
            .any(|id| name.suffix() == id.to_string());
        if !running {
            let _ = engine.store.remove_setting(&name);
        }
    }
    for &game_id in still_running {
        let stored = engine.store.setting(&run_attributes_key(game_id));
        let run = match stored {
            Ok(Some(record)) => LiveRun {
                game_id,
                run_id: record.run_id,
                attributes: record.attributes,
            },
            _ => {
                let run = LiveRun {
                    game_id,
                    run_id: Uuid::new_v4(),
                    attributes: RunAttributes::new(),
                };
                engine.store_run(&run);
                run
            }
        };
        engine.runs().insert(game_id, run);
    }
}

impl GameLauncher {
    /// The run of `game_id` this launcher knows, if it is live.
    pub fn live_run(&self, game_id: Uuid) -> Option<LiveRun> {
        self.engine.runs().get(&game_id).cloned()
    }

    /// Every live run, by game id.
    pub fn live_runs(&self) -> Vec<LiveRun> {
        self.engine.runs().values().cloned().collect()
    }

    /// Sets (`Some`) or removes (`None`) attributes of a live run, all or nothing, and
    /// returns the run as it now is. A change that alters nothing writes and emits nothing;
    /// a real one emits [`LaunchEvent::RunAttributesChanged`] before another change can start.
    pub async fn set_run_attributes(
        &self,
        game_id: Uuid,
        changes: BTreeMap<String, Option<String>>,
    ) -> Result<LiveRun> {
        let _permit = self.engine.enter()?;
        let engine = Arc::clone(&self.engine);
        engine
            .blocking(move |e| {
                let mut runs = e.runs();
                let run = runs
                    .get_mut(&game_id)
                    .ok_or(LaunchError::NotRunning(game_id))?;
                if let Some(next) = apply_run_attribute_changes(&run.attributes, &changes)? {
                    run.attributes = next;
                    e.store_run(run);
                    e.emit(LaunchEvent::RunAttributesChanged {
                        game_id,
                        run_id: run.run_id,
                        attributes: run.attributes.clone(),
                    });
                }
                Ok(run.clone())
            })
            .await
    }
}

#[cfg(test)]
#[path = "run_attributes_tests.rs"]
mod tests;
