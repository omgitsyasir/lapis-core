//! `statsUpdated`: the latest value of each stat is stored and the host told, at most once a
//! second for a run. Calls within the second merge, the newer value of a name winning.

use std::collections::BTreeMap;
use std::sync::{Arc, Weak};

use chrono::Utc;
use lapis_rpc::types::{MAX_STAT_NAMES, StatsUpdatedParams};
use lapis_rpc::{Refusal, Token};
use serde_json::Number;
use tokio::time::{Instant, sleep_until};
use uuid::Uuid;

use crate::engine::Inner;
use crate::ipc_flush::note;
use crate::ipc_runs::{Owned, PRESENCE_EVERY, Runs, current, of};
use crate::{EngineEvent, LapisEngine, Result};

impl Runs {
    /// Whether the run may report these names on the platform: ones it has, or as many more
    /// as fit. Nothing is taken when they don't.
    pub(crate) fn admit_stats<'a>(
        &self,
        game_id: Uuid,
        token: &Token,
        platform: &str,
        names: impl Iterator<Item = &'a String>,
    ) -> bool {
        let mut games = self.games();
        let run = of(&mut games, game_id, token);
        let held = run.stat_names.entry(platform.to_owned()).or_default();
        let new: Vec<&String> = names.filter(|name| !held.contains(*name)).collect();
        if held.len().saturating_add(new.len()) > MAX_STAT_NAMES {
            return false;
        }
        held.extend(new.into_iter().cloned());
        true
    }

    /// The stats to write now, or `None` when they wait for the second to be over.
    pub(crate) fn stats(
        self: &Arc<Self>,
        inner: &Weak<Inner>,
        game_id: Uuid,
        token: &Token,
        stats: StatsUpdatedParams,
    ) -> Option<StatsUpdatedParams> {
        let mut games = self.games();
        let run = of(&mut games, game_id, token);
        let due = run.stats_sent.map(|sent| sent + PRESENCE_EVERY);
        let now = Instant::now();
        if run.stats_timer.is_none() && due.is_none_or(|due| now >= due) {
            run.stats_sent = Some(now);
            return Some(stats);
        }
        let pending = run.stats_next.entry(stats.platform).or_default();
        pending.extend(stats.stats);
        if run.stats_timer.is_none() {
            let (runs, inner, token) = (Arc::clone(self), inner.clone(), token.clone());
            let waiting = write_when_due(runs, inner, game_id, token, due.unwrap_or(now));
            run.stats_timer = Some(Owned(tokio::spawn(waiting)));
        }
        None
    }
}

/// Writes what waits once its second is over, and again while more comes in meanwhile.
async fn write_when_due(
    runs: Arc<Runs>,
    inner: Weak<Inner>,
    game_id: Uuid,
    token: Token,
    mut due: Instant,
) {
    loop {
        sleep_until(due).await;
        let pending = {
            let mut games = runs.games();
            let Some(run) = current(&mut games, game_id, &token) else {
                return;
            };
            if run.stats_next.is_empty() {
                // Nothing awaits after this, so dropping its own handle aborts nothing.
                run.stats_timer = None;
                return;
            }
            let now = Instant::now();
            run.stats_sent = Some(now);
            due = now + PRESENCE_EVERY;
            std::mem::take(&mut run.stats_next)
        };
        let Some(inner) = inner.upgrade() else {
            return;
        };
        for (platform, stats) in pending {
            // A refusal here has no one left to answer, so it is logged instead.
            let (named, count) = (platform.clone(), stats.len());
            if let Err(error) = write(&inner, game_id, platform, stats).await {
                let message = format!("{count} stats for {named} were dropped: {}", error.message);
                note(&inner, game_id, error.code, message).await;
            }
        }
    }
}

/// Stores the stats, then tells the host.
pub(crate) async fn write(
    inner: &Arc<Inner>,
    game_id: Uuid,
    platform: String,
    stats: BTreeMap<String, Number>,
) -> Result<()> {
    if stats.is_empty() {
        return Ok(());
    }
    let engine = LapisEngine::of(Arc::clone(inner));
    let (named, written) = (platform.clone(), stats.clone());
    engine
        .blocking(move |inner| {
            let at = Utc::now();
            Ok(inner.store.upsert_stats(game_id, &named, &written, at)?)
        })
        .await?;
    inner.publish(EngineEvent::StatsUpdated {
        game_id,
        platform,
        stats,
    });
    Ok(())
}

/// What the handler does with a `statsUpdated`.
pub(crate) async fn stats_updated(
    runs: &Arc<Runs>,
    inner: &Arc<Inner>,
    game_id: Uuid,
    token: &Token,
    stats: StatsUpdatedParams,
) -> std::result::Result<(), Refusal> {
    let names = stats.stats.keys();
    if !runs.admit_stats(game_id, token, &stats.platform, names) {
        return Err(Refusal::new(lapis_rpc::types::TOO_MANY_STATS));
    }
    let weak = Arc::downgrade(inner);
    if let Some(now) = runs.stats(&weak, game_id, token, stats) {
        let written = write(inner, game_id, now.platform, now.stats).await;
        written.map_err(|error| Refusal::new(error.code))?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "ipc_stats_tests.rs"]
mod tests;
