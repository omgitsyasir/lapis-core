//! What an engine that stopped left behind. A game whose process is still alive keeps its
//! state, session and swapped config exactly as they are, once any suspension is lifted.

use std::collections::BTreeMap;
use std::path::Path;

use chrono::Utc;
use lapis_domain::PlaySession;
use lapis_saves::{HostEnv, SavesError, recover_profiles};
use lapis_store::Store;
use uuid::Uuid;

use crate::estimate::{Closing, close_runs};
use crate::suspend::{journaled, thaw};
use crate::{ProcessRunner, Result, liveness};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecoveryReport {
    pub still_running: Vec<Uuid>,
    /// Session ids, closed without being counted.
    pub abandoned_sessions: Vec<Uuid>,
    /// Session ids, ended at an estimated time and counted.
    pub estimated_sessions: Vec<Uuid>,
    /// Games moved from `Running` or `Suspended` back to `Installed`.
    pub released_games: Vec<Uuid>,
    pub restored_profiles: Vec<Uuid>,
    /// Games whose processes were left suspended and have been resumed.
    pub resumed: Vec<Uuid>,
    pub failed: Vec<RecoveryFailure>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryFailure {
    /// `None` when it isn't about one game.
    pub game_id: Option<Uuid>,
    pub reason: String,
}

impl RecoveryReport {
    fn fail(&mut self, game_id: Option<Uuid>, error: impl ToString) {
        self.failed.push(RecoveryFailure {
            game_id,
            reason: error.to_string(),
        });
    }
}

/// Fails only when the open sessions can't be listed: without them nothing is known to be
/// safe to touch.
pub(crate) fn recover(
    store: &Store,
    runner: &dyn ProcessRunner,
    data_dir: &Path,
    host: &HostEnv,
) -> Result<RecoveryReport> {
    let mut report = RecoveryReport::default();
    // From before the thaw, so that what it starts counting again is after every estimate.
    let now = Utc::now();
    // Whatever the game's state: its processes may be frozen still.
    match journaled(store) {
        Ok(games) => {
            for game_id in games {
                match thaw(store, runner, game_id) {
                    Ok(_) => report.resumed.push(game_id),
                    Err(error) => report.fail(Some(game_id), error),
                }
            }
        }
        Err(error) => report.fail(None, error),
    }
    let open = store.list_open_sessions()?;
    let live = &mut report.still_running;
    for session in &open {
        if !live.contains(&session.game_id) && liveness::session_alive(session) {
            live.push(session.game_id);
        }
    }
    let live = report.still_running.clone();

    // Before the config profiles are restored, which rewrites files a save rule may cover.
    let mut over: BTreeMap<Uuid, Vec<PlaySession>> = BTreeMap::new();
    for session in open.into_iter().filter(|s| !live.contains(&s.game_id)) {
        over.entry(session.game_id).or_default().push(session);
    }
    let mut closing = Closing::default();
    for (game_id, sessions) in over {
        close_runs(store, host, game_id, sessions, now, &mut closing);
    }
    report.estimated_sessions = closing.estimated;
    report.abandoned_sessions = closing.abandoned;
    report.failed.append(&mut closing.failed);
    match store.games() {
        Ok(games) => {
            let stuck = games
                .iter()
                .filter(|g| g.state.is_running() && !live.contains(&g.id));
            for game in stuck {
                match store.release_running(game.id) {
                    Ok(true) => report.released_games.push(game.id),
                    Ok(false) => {}
                    Err(error) => report.fail(Some(game.id), error),
                }
            }
        }
        Err(error) => report.fail(None, error),
    }
    match recover_profiles(data_dir, &live) {
        Ok(restored) => report.restored_profiles = restored,
        Err(SavesError::RecoveryFailed { recovered, failed }) => {
            report.restored_profiles = recovered;
            for (game_id, error) in failed {
                report.fail(Some(game_id), error);
            }
        }
        Err(error) => report.fail(None, error),
    }
    Ok(report)
}

#[cfg(test)]
#[path = "recovery_tests.rs"]
mod tests;
