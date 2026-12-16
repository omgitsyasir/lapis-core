//! Tells a running game how its sync stands (`protocol/v1/lapis-sync.md` §5.5, IPC 1.2):
//! `syncStateChanged` for each dataset and `conflictDetected`, to that run's connections only.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use lapis_domain::Dataset;
use lapis_rpc::types::{ConflictDetectedNotice, MAX_SYNC_NAME, SyncStateChangedNotice};
use lapis_rpc::{IpcServer, Notification, Token};
use tokio::time::Instant;
use uuid::Uuid;

use crate::engine::Inner;
use crate::ipc_sync_state::told_state;
use crate::sync_dto::SyncEventError;
use crate::sync_dto::SyncEventState;

/// A game hears of one dataset at most this often.
const EVERY: Duration = Duration::from_secs(1);

/// The dataset a notice names when the event names none: the post-exit pass is about saves.
const DEFAULT_DATASET: Dataset = Dataset::Saves;

/// What was last seen of one dataset of one run.
#[derive(Debug, Default)]
struct Stream {
    /// The state and code last seen, sent or held.
    seen: Option<(&'static str, Option<String>)>,
    /// The instance whose pass last put the stream in `syncing`.
    syncing_for: Option<String>,
    sent_at: Option<Instant>,
    held: Option<SyncStateChangedNotice>,
    timer: bool,
}

#[derive(Debug)]
struct Run {
    token: Token,
    streams: HashMap<&'static str, Stream>,
}

/// Remembers each run's token from its start until its end, so a run can still be told during
/// the clean-up after it exited, when the launcher no longer has the token.
#[derive(Debug)]
pub(crate) struct SyncNotifier {
    server: Arc<IpcServer>,
    inner: Weak<Inner>,
    runs: Mutex<HashMap<Uuid, Run>>,
    /// Every notice sent, for the hold tests.
    #[cfg(test)]
    sent: Mutex<Vec<(Token, SyncStateChangedNotice)>>,
}

/// One `SyncStateChanged` event, as far as a game cares.
#[derive(Debug)]
pub(crate) struct StateEvent {
    pub state: SyncEventState,
    pub remote_id: Option<String>,
    pub game_ids: Option<Vec<Uuid>>,
    pub datasets: Option<Vec<Dataset>>,
    pub error: Option<SyncEventError>,
}

impl SyncNotifier {
    pub(crate) fn new(server: Arc<IpcServer>, inner: Weak<Inner>) -> Arc<Self> {
        Arc::new(Self {
            server,
            inner,
            runs: Mutex::default(),
            #[cfg(test)]
            sent: Mutex::default(),
        })
    }

    fn runs(&self) -> std::sync::MutexGuard<'_, HashMap<Uuid, Run>> {
        self.runs.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A run began: forget whatever the game's last run left, and take this run's token.
    pub(crate) async fn started(&self, game: Uuid) {
        self.runs().remove(&game);
        self.remember(game).await;
    }

    /// Takes the token of the game's run if it has one now.
    async fn remember(&self, game: Uuid) {
        let Some(inner) = self.inner.upgrade() else {
            return;
        };
        let Ok(Some(token)) = inner.launcher.ipc_token(game).await else {
            return;
        };
        let token = Token::new(token.expose());
        self.runs().entry(game).or_insert(Run {
            token,
            streams: HashMap::new(),
        });
    }

    /// The run is over and its connections are about to close: whatever was held goes now.
    pub(crate) fn ended(&self, game: Uuid) {
        let run = self.runs().remove(&game);
        let Some(run) = run else { return };
        for stream in run.streams.into_values() {
            if let Some(held) = stream.held {
                self.send(&run.token, held);
            }
        }
    }

    fn send(&self, token: &Token, notice: SyncStateChangedNotice) {
        #[cfg(test)]
        self.sent
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((token.clone(), notice.clone()));
        self.server
            .notify(token, &Notification::SyncStateChanged(notice));
    }

    pub(crate) async fn state_changed(self: &Arc<Self>, event: StateEvent) {
        let Some(inner) = self.inner.upgrade() else {
            return;
        };
        let remote = event
            .remote_id
            .as_deref()
            .and_then(|id| inner.sync.transport(id))
            .map(|t| t.name().to_owned())
            .filter(|name| name.len() <= MAX_SYNC_NAME);
        drop(inner);
        let Some((state, code)) = told_state(event.state, event.error.as_ref()) else {
            return;
        };
        let datasets = match &event.datasets {
            Some(datasets) if !datasets.is_empty() => datasets.clone(),
            _ => vec![DEFAULT_DATASET],
        };
        // A run the game is named for may not be known yet.
        for game in event.game_ids.iter().flatten() {
            self.remember(*game).await;
        }
        let games: Vec<Uuid> = {
            let runs = self.runs();
            runs.keys()
                .copied()
                .filter(|game| match &event.game_ids {
                    Some(named) => named.contains(game),
                    None => true,
                })
                .collect()
        };
        for game in games {
            for dataset in &datasets {
                let notice = SyncStateChangedNotice {
                    state: state.to_owned(),
                    dataset: Some(dataset.as_str().to_owned()),
                    remote: remote.clone(),
                    code: code.clone(),
                };
                self.tell(
                    game,
                    dataset.as_str(),
                    state,
                    notice,
                    event.remote_id.as_deref(),
                );
            }
        }
        // A pass over everything ends for the runs it began for, named or not.
        if state != "syncing"
            && let Some(remote_id) = event.remote_id.as_deref()
        {
            self.finish_for(remote_id, state, &code, &remote, &event.game_ids);
        }
    }

    /// Ends the `syncing` of every stream that `remote_id`'s pass began and the event did not
    /// name, so no game is left being told it syncs.
    fn finish_for(
        self: &Arc<Self>,
        remote_id: &str,
        state: &'static str,
        code: &Option<String>,
        remote: &Option<String>,
        named: &Option<Vec<Uuid>>,
    ) {
        let open: Vec<(Uuid, &'static str)> = {
            let runs = self.runs();
            let mut open = Vec::new();
            for (game, run) in runs.iter() {
                if named.as_ref().is_some_and(|n| n.contains(game)) {
                    continue;
                }
                for (dataset, stream) in &run.streams {
                    if stream.syncing_for.as_deref() == Some(remote_id) {
                        open.push((*game, *dataset));
                    }
                }
            }
            open
        };
        for (game, dataset) in open {
            let notice = SyncStateChangedNotice {
                state: state.to_owned(),
                dataset: Some(dataset.to_owned()),
                remote: remote.clone(),
                code: code.clone(),
            };
            self.tell(game, dataset, state, notice, Some(remote_id));
        }
    }

    /// Sends or holds one notice, when it is a change.
    fn tell(
        self: &Arc<Self>,
        game: Uuid,
        dataset: &'static str,
        state: &'static str,
        notice: SyncStateChangedNotice,
        remote_id: Option<&str>,
    ) {
        let now = Instant::now();
        let mut runs = self.runs();
        let Some(run) = runs.get_mut(&game) else {
            return;
        };
        let stream = run.streams.entry(dataset).or_default();
        let seen = (state, notice.code.clone());
        if stream.seen.as_ref() == Some(&seen) {
            return;
        }
        stream.syncing_for = (seen.0 == "syncing")
            .then(|| remote_id.map(str::to_owned))
            .flatten();
        stream.seen = Some(seen);
        let due = stream.sent_at.map(|at| at + EVERY);
        match due {
            Some(due) if due > now => {
                // Within the second: the newest state replaces the one held.
                stream.held = Some(notice);
                if !stream.timer {
                    stream.timer = true;
                    let this = Arc::clone(self);
                    tokio::spawn(async move {
                        tokio::time::sleep_until(due).await;
                        this.release(game, dataset);
                    });
                }
            }
            _ => {
                stream.sent_at = Some(now);
                stream.held = None;
                let token = run.token.clone();
                drop(runs);
                self.send(&token, notice);
            }
        }
    }

    /// The second is over: sends what was held.
    fn release(&self, game: Uuid, dataset: &'static str) {
        let mut runs = self.runs();
        let Some(run) = runs.get_mut(&game) else {
            return;
        };
        let token = run.token.clone();
        let Some(stream) = run.streams.get_mut(dataset) else {
            return;
        };
        stream.timer = false;
        let held = stream.held.take();
        if held.is_some() {
            stream.sent_at = Some(Instant::now());
        }
        drop(runs);
        if let Some(held) = held {
            self.send(&token, held);
        }
    }

    /// A save conflict of the game's: its run is told at once, with no limit.
    pub(crate) async fn conflict(&self, game: Uuid, conflict_id: String) {
        if conflict_id.len() > MAX_SYNC_NAME {
            return;
        }
        self.remember(game).await;
        let token = self.runs().get(&game).map(|run| run.token.clone());
        if let Some(token) = token {
            let notice = ConflictDetectedNotice {
                dataset: Dataset::Saves.as_str().to_owned(),
                conflict_id,
            };
            self.server
                .notify(&token, &Notification::ConflictDetected(notice));
        }
    }
}

#[cfg(test)]
#[path = "ipc_sync_hold_tests.rs"]
mod hold_tests;
#[cfg(test)]
#[path = "ipc_sync_tests.rs"]
mod tests;
