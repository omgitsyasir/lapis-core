//! `GameEntity.sync`: where each game stands with sync, derived on every read from the op
//! log, the save conflicts and the passes running now (`protocol/v1/lapis-sync.md` §5.1).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use chrono::{DateTime, Utc};
use lapis_domain::{GameEntity, GameSyncKind, GameSyncState};
use uuid::Uuid;

use crate::engine::Inner;
use crate::sync_effects::blocking;

/// What every game's state is read from, loaded once for a whole list of games.
#[derive(Debug, Default)]
pub(crate) struct SyncView {
    /// No instance carries anything.
    idle: bool,
    pending: BTreeMap<Uuid, u32>,
    conflicts: BTreeSet<Uuid>,
    last_synced_at: Option<DateTime<Utc>>,
    /// Games a running pass covers; `all` when it covers every game.
    all_syncing: bool,
    syncing: BTreeSet<Uuid>,
}

impl SyncView {
    /// Reads what the state of any game is made of. What can't be read counts as nothing
    /// there: a state is a hint, never a reason for a read to fail.
    pub(crate) fn load(inner: &Inner) -> Self {
        let transports = inner.sync.transports();
        let mut view = Self {
            idle: transports.iter().all(|t| t.datasets().is_empty()),
            ..Self::default()
        };
        if view.idle {
            return view;
        }
        let remotes: Vec<_> = transports
            .iter()
            .map(|t| (t.remote_id().to_owned(), t.datasets()))
            .collect();
        if let Ok(pending) = inner.store.pending_by_game(&remotes) {
            view.pending = pending.by_game;
        }
        if let Ok(conflicts) = inner.store.save_conflicts(None) {
            view.conflicts = conflicts.into_iter().map(|c| c.game_id).collect();
        }
        let states: Vec<_> = transports
            .iter()
            .map(|t| inner.store.remote_state(t.remote_id()).ok())
            .map(|state| state.and_then(|s| s.last_ok_at))
            .collect();
        // Only as old as the instance that synced longest ago, and only once all have synced.
        view.last_synced_at = states
            .iter()
            .copied()
            .collect::<Option<Vec<_>>>()
            .and_then(|all| all.into_iter().min());
        for pass in inner.sync.running() {
            match pass.game {
                Some(game) if !pass.datasets.is_empty() => {
                    view.syncing.insert(game);
                }
                None if !pass.datasets.is_empty() => view.all_syncing = true,
                _ => {}
            }
        }
        view
    }

    pub(crate) fn of(&self, game: Uuid) -> GameSyncState {
        if self.conflicts.contains(&game) {
            return self.state(GameSyncKind::Conflict, game);
        }
        if self.idle {
            return GameSyncState::default();
        }
        let kind = match () {
            () if self.all_syncing || self.syncing.contains(&game) => GameSyncKind::Syncing,
            () if self.pending.contains_key(&game) => GameSyncKind::Pending,
            () => GameSyncKind::Synced,
        };
        self.state(kind, game)
    }

    fn state(&self, state: GameSyncKind, game: Uuid) -> GameSyncState {
        GameSyncState {
            state,
            last_synced_at: self.last_synced_at,
            pending_ops: self.pending.get(&game).copied().unwrap_or(0),
        }
    }

    /// The games a change of state can show on: the ones with something to say.
    fn candidates(&self) -> BTreeSet<Uuid> {
        let listed = self
            .pending
            .keys()
            .chain(&self.conflicts)
            .chain(&self.syncing);
        listed.copied().collect()
    }
}

/// Fills `GameEntity.sync` of every game from one read of the state.
pub(crate) fn fill_sync(inner: &Inner, games: &mut [GameEntity]) {
    let view = SyncView::load(inner);
    for game in games {
        game.sync = view.of(game.id);
    }
}

/// Announces `gameChanged` for every game whose sync state differs from what was last
/// announced, but for `already` announced ones. Games that are plainly synced (or not synced) are not tracked: only the ones with
/// ops waiting, a conflict or a pass of their own, and the ones that just left that set.
pub(crate) async fn announce_changes(inner: &Arc<Inner>, already: &BTreeSet<Uuid>) {
    let Ok(changed) = blocking(inner, |inner| Ok(diff(inner))).await else {
        return;
    };
    for game in changed.into_iter().filter(|game| !already.contains(game)) {
        inner.changed(game);
    }
}

fn diff(inner: &Inner) -> Vec<Uuid> {
    let view = SyncView::load(inner);
    let mut known: HashMap<Uuid, GameSyncState> = inner
        .sync
        .reported
        .lock()
        .map(|reported| reported.clone())
        .unwrap_or_default();
    let mut changed = Vec::new();
    let mut now = HashMap::new();
    let mut games = view.candidates();
    games.extend(known.keys().copied());
    for game in games {
        let state = view.of(game);
        let before = known.remove(&game).unwrap_or_default();
        if state != before {
            changed.push(game);
        }
        if view.candidates().contains(&game) {
            now.insert(game, state);
        }
    }
    if let Ok(mut reported) = inner.sync.reported.lock() {
        *reported = now;
    }
    changed
}

#[cfg(test)]
#[path = "sync_state_tests.rs"]
mod tests;
