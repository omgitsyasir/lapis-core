//! The secret a run proves itself with on the local IPC, and which run a secret is.

use std::fmt;
use std::sync::Arc;

use lapis_domain::Runtime;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::command::Command;
use crate::launcher::Engine;
use crate::postexit::{RunRecord, run_record_key};
use crate::{GameLauncher, Result};

pub(crate) const ENDPOINT_VARIABLE: &str = "LAPIS_IPC_ENDPOINT";
pub(crate) const TOKEN_VARIABLE: &str = "LAPIS_IPC_TOKEN";
/// What every run record's key starts with; the game's id follows.
const RUN_PREFIX: &str = "launch.run.";

/// 64 hex digits, new for every run. Its `Debug` doesn't show them.
#[derive(Clone, Serialize, Deserialize)]
#[serde(transparent)]
pub struct IpcToken(String);

impl IpcToken {
    pub(crate) fn new() -> Self {
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        Self(format!("{}{}", a.simple(), b.simple()))
    }

    pub fn expose(&self) -> &str {
        &self.0
    }

    /// Takes the same time wherever the two differ.
    pub(crate) fn matches(&self, other: &str) -> bool {
        let (mine, theirs) = (self.0.as_bytes(), other.as_bytes());
        let differ = mine.iter().zip(theirs).fold(0, |d, (a, b)| d | (a ^ b));
        mine.len() == theirs.len() && std::hint::black_box(differ) == 0
    }
}

impl fmt::Debug for IpcToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("IpcToken(..)")
    }
}

/// Tells a native run where the IPC is and gives it a token. Wine and Proton runs are told
/// nothing, and get a token only for a companion to use. The token counts from here on: the
/// game may connect before its run is recorded.
pub(crate) async fn hand_out_token(
    engine: &Engine,
    game_id: Uuid,
    command: &mut Command,
) -> Option<IpcToken> {
    let endpoint = engine.config.ipc_endpoint.as_ref()?;
    let native = command.runtime == Runtime::Native;
    if !native {
        let source = Arc::clone(engine.config.companions.as_ref()?);
        let installed = tokio::task::spawn_blocking(move || source.installed()).await;
        if !installed.unwrap_or(false) {
            return None;
        }
    }
    let token = IpcToken::new();
    if native {
        let env = &mut command.spec.env;
        let ours = [
            (ENDPOINT_VARIABLE, endpoint.as_str()),
            (TOKEN_VARIABLE, token.expose()),
        ];
        for (name, value) in ours {
            // The action's own, in any case Windows would take for the same, don't stand.
            env.retain(|key, _| !key.eq_ignore_ascii_case(name));
            env.insert(name.to_owned(), value.to_owned());
        }
    }
    engine.tokens().insert(game_id, Some(token.clone()));
    Some(token)
}

impl Engine {
    /// The record of a run that an earlier engine started and that isn't over.
    fn open_record(&self, game_id: Uuid) -> Result<Option<RunRecord>> {
        // One that can't be read proves nothing.
        let record: Option<RunRecord> = self.store.setting(&run_record_key(game_id)).ok().flatten();
        let Some(record) = record else {
            return Ok(None);
        };
        let open = self.store.list_open_sessions()?;
        let running = open
            .iter()
            .any(|s| s.id == record.session_id && s.game_id == game_id);
        Ok(running.then_some(record))
    }

    fn run_of(&self, token: &str) -> Result<Option<Uuid>> {
        {
            let tokens = self.tokens();
            let found = tokens
                .iter()
                .find(|(_, held)| held.as_ref().is_some_and(|held| held.matches(token)));
            if let Some((&game_id, _)) = found {
                return Ok(Some(game_id));
            }
        }
        for key in self.store.setting_keys(RUN_PREFIX)? {
            let id = key.strip_prefix(RUN_PREFIX);
            let Some(game_id) = id.and_then(|id| Uuid::parse_str(id).ok()) else {
                continue;
            };
            // A run this engine knows is judged by what it holds, not by the record.
            if self.tokens().contains_key(&game_id) {
                continue;
            }
            let record = self.open_record(game_id)?;
            let held = record.and_then(|r| r.ipc_token);
            if held.is_some_and(|held| held.matches(token)) {
                return Ok(Some(game_id));
            }
        }
        Ok(None)
    }

    fn token_of(&self, game_id: Uuid) -> Result<Option<IpcToken>> {
        if let Some(held) = self.tokens().get(&game_id) {
            return Ok(held.clone());
        }
        Ok(self.open_record(game_id)?.and_then(|r| r.ipc_token))
    }
}

impl GameLauncher {
    /// The game whose current run `token` is. A run that ended or was forgotten, or whose
    /// game was uninstalled, is refused.
    pub async fn ipc_run(&self, token: &str) -> Result<Option<Uuid>> {
        let permit = self.engine.enter()?;
        let token = token.to_owned();
        self.engine
            .blocking(move |e| {
                let _permit = permit;
                e.run_of(&token)
            })
            .await
    }

    /// The token of the game's current run, if it has one.
    pub async fn ipc_token(&self, game_id: Uuid) -> Result<Option<IpcToken>> {
        let permit = self.engine.enter()?;
        self.engine
            .blocking(move |e| {
                let _permit = permit;
                e.token_of(game_id)
            })
            .await
    }
}

#[cfg(test)]
#[path = "ipc_tests.rs"]
mod tests;
