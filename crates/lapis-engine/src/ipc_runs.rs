//! What is kept for each run that talks: the names it has used, its throttles and the save
//! flush it is waiting for. The flush, stats and snapshot work lives in their own files.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use lapis_rpc::Token;
use lapis_rpc::types::RichPresenceParams;
use serde_json::Number;
use tokio::sync::Notify;
use tokio::task::JoinHandle;
use tokio::time::{Instant, sleep_until};
use uuid::Uuid;

use crate::EngineEvent;
use crate::engine::Inner;

/// The most different achievement names one run may report.
pub(crate) const MAX_NAMES: usize = 10_000;
/// How often the host hears a run's rich presence, and its stats are written.
pub(crate) const PRESENCE_EVERY: Duration = Duration::from_secs(1);

/// A task that goes with the run it works for.
#[derive(Debug)]
pub(crate) struct Owned(pub(crate) JoinHandle<()>);

impl Drop for Owned {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// A `takeSnapshot` waiting for its flush.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Snapshot {
    pub(crate) label: Option<String>,
}

#[derive(Debug, Default)]
pub(crate) struct Run {
    pub(crate) token: Option<Token>,
    pub(crate) names: HashSet<String>,
    pub(crate) presence_sent: Option<Instant>,
    pub(crate) presence_next: Option<RichPresenceParams>,
    pub(crate) presence_timer: Option<Owned>,
    /// The stat names used, by platform.
    pub(crate) stat_names: HashMap<String, HashSet<String>>,
    pub(crate) stats_sent: Option<Instant>,
    /// Stats waiting for the second to be over, by platform.
    pub(crate) stats_next: BTreeMap<String, BTreeMap<String, Number>>,
    pub(crate) stats_timer: Option<Owned>,
    /// When the first request of the burst came, and when the flush is due.
    pub(crate) flush_due: Option<(Instant, Instant)>,
    pub(crate) flush_task: Option<Owned>,
    /// Wakes a flush task that waits, when a snapshot wants it now.
    pub(crate) flush_wake: Arc<Notify>,
    pub(crate) snapshot: Option<Snapshot>,
    pub(crate) skip_noted: bool,
    pub(crate) app_id_noted: bool,
}

#[derive(Debug)]
pub(crate) struct Runs {
    pub(crate) flush_delay: Duration,
    games: Mutex<HashMap<Uuid, Run>>,
}

impl Runs {
    pub(crate) fn new(flush_delay: Duration) -> Self {
        Self {
            flush_delay,
            games: Mutex::default(),
        }
    }

    pub(crate) fn games(&self) -> MutexGuard<'_, HashMap<Uuid, Run>> {
        // What a panic could leave half changed is only a throttle or a timer.
        self.games.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Drops what is pending for the game unless it belongs to `current`.
    pub(crate) fn retain(&self, game_id: Uuid, current: Option<&Token>) {
        let mut games = self.games();
        if games
            .get(&game_id)
            .is_some_and(|run| run.token.as_ref() != current)
        {
            games.remove(&game_id);
        }
    }

    pub(crate) fn clear(&self) {
        self.games().clear();
    }

    /// Whether the run may report `name`: one it has, or one more.
    pub(crate) fn admit_name(&self, game_id: Uuid, token: &Token, name: &str) -> bool {
        let mut games = self.games();
        let names = &mut of(&mut games, game_id, token).names;
        if names.contains(name) {
            return true;
        }
        names.len() < MAX_NAMES && names.insert(name.to_owned())
    }

    /// True the first time for the run.
    pub(crate) fn note_app_id(&self, game_id: Uuid, token: &Token) -> bool {
        let mut games = self.games();
        let run = of(&mut games, game_id, token);
        !std::mem::replace(&mut run.app_id_noted, true)
    }

    /// Tells the host now, or the newest of them when the second is over.
    pub(crate) fn presence(
        self: &Arc<Self>,
        inner: &Weak<Inner>,
        game_id: Uuid,
        token: &Token,
        presence: RichPresenceParams,
    ) {
        let mut games = self.games();
        let run = of(&mut games, game_id, token);
        let due = run.presence_sent.map(|sent| sent + PRESENCE_EVERY);
        let now = Instant::now();
        if run.presence_timer.is_none() && due.is_none_or(|due| now >= due) {
            run.presence_sent = Some(now);
            publish(inner, game_id, presence);
            return;
        }
        run.presence_next = Some(presence);
        if run.presence_timer.is_none() {
            let (runs, inner, token) = (Arc::clone(self), inner.clone(), token.clone());
            let due = due.unwrap_or(now);
            run.presence_timer = Some(Owned(tokio::spawn(async move {
                sleep_until(due).await;
                let mut games = runs.games();
                let Some(run) = current(&mut games, game_id, &token) else {
                    return;
                };
                run.presence_sent = Some(Instant::now());
                if let Some(presence) = run.presence_next.take() {
                    publish(&inner, game_id, presence);
                }
                run.presence_timer = None;
            })));
        }
    }
}

/// The game's entry, started afresh for a new run.
pub(crate) fn of<'a>(
    games: &'a mut HashMap<Uuid, Run>,
    game_id: Uuid,
    token: &Token,
) -> &'a mut Run {
    let run = games.entry(game_id).or_default();
    if run.token.as_ref() != Some(token) {
        *run = Run {
            token: Some(token.clone()),
            ..Run::default()
        };
    }
    run
}

pub(crate) fn current<'a>(
    games: &'a mut HashMap<Uuid, Run>,
    game_id: Uuid,
    token: &Token,
) -> Option<&'a mut Run> {
    let run = games.get_mut(&game_id);
    run.filter(|run| run.token.as_ref() == Some(token))
}

fn publish(inner: &Weak<Inner>, game_id: Uuid, presence: RichPresenceParams) {
    if let Some(inner) = inner.upgrade() {
        inner.publish(EngineEvent::RichPresence {
            game_id,
            platform: presence.platform,
            status: presence.status,
            fields: presence.fields,
        });
    }
}

#[cfg(test)]
#[path = "ipc_runs_tests.rs"]
mod tests;
