//! `setRunAttribute` (IPC 1.3): a game sets or removes one attribute of its own run, through
//! the same path as [`LapisEngine::set_run_attributes`](crate::LapisEngine::set_run_attributes),
//! so the host and every connection of the run hear of it in order.

use std::collections::BTreeMap;

use lapis_domain::RunAttributeFault;
use lapis_launch::LaunchError;
use lapis_rpc::types::{RUN_INVALID_ATTRIBUTE, SetRunAttributeParams};
use lapis_rpc::{Refusal, Reply};
use uuid::Uuid;

use crate::EngineError;
use crate::engine::Inner;

/// Where in the params of `setRunAttribute` the fault is.
const KEY: &[&str] = &["/key"];
const VALUE: &[&str] = &["/value"];

/// The run's attributes as they now are; a key that breaks the pattern, a value over 256 bytes
/// or a 33rd attribute is `run.invalidAttribute`, and a run that is over is `ipc.runOver`.
pub(crate) async fn set_run_attribute(
    inner: &Inner,
    game_id: Uuid,
    params: SetRunAttributeParams,
) -> Result<Reply, Refusal> {
    let changes = BTreeMap::from([(params.key, params.value)]);
    match inner.launcher.set_run_attributes(game_id, changes).await {
        Ok(run) => Ok(Reply::Attributes(run.attributes)),
        Err(LaunchError::NotRunning(_)) => Err(Refusal::RUN_OVER),
        Err(LaunchError::InvalidAttributes(invalid)) => {
            let value = invalid
                .problems
                .iter()
                .any(|(_, fault)| *fault == RunAttributeFault::ValueTooLong);
            Err(Refusal::with_paths(
                RUN_INVALID_ATTRIBUTE,
                if value { VALUE } else { KEY },
            ))
        }
        Err(other) => Err(Refusal::new(EngineError::from(other).code)),
    }
}

#[cfg(test)]
#[path = "ipc_attributes_tests.rs"]
mod tests;
