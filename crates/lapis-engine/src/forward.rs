//! One task turning what the managers report into engine events, and noticing when that
//! moved a game.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use lapis_domain::{GameState, TransferState};
use lapis_launch::LaunchEvent;
use lapis_store::{Store, StoreError};
use lapis_transfers::TransferEvent;
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio::task::JoinHandle;
use uuid::Uuid;

use crate::EngineEvent;

#[derive(Debug)]
pub(crate) struct Forwarder {
    stop: oneshot::Sender<()>,
    task: JoinHandle<()>,
}

impl Forwarder {
    /// Reads what there is now, so call before the engine takes its first operation.
    pub(crate) async fn start(
        store: Arc<Store>,
        events: broadcast::Sender<EngineEvent>,
        transfers: broadcast::Receiver<TransferEvent>,
        launches: broadcast::Receiver<LaunchEvent>,
        edits: mpsc::UnboundedReceiver<Uuid>,
    ) -> Self {
        let mut tracker = Tracker {
            store,
            events,
            games: HashMap::new(),
            jobs: HashMap::new(),
        };
        tracker.reread().await;

        let (stop, stopped) = oneshot::channel();
        let task = tokio::spawn(tracker.forward(transfers, launches, edits, stopped));
        Self { stop, task }
    }

    /// Forwards what has been reported so far, then ends. Call once the managers are shut down.
    pub(crate) async fn finish(self) {
        let _ = self.stop.send(());
        // It can only fail by panicking, and then there is nothing left to forward.
        let _ = self.task.await;
    }
}

struct Tracker {
    store: Arc<Store>,
    events: broadcast::Sender<EngineEvent>,
    /// The last state seen of each game.
    games: HashMap<Uuid, GameState>,
    /// The last state seen of each job, and its game.
    jobs: HashMap<Uuid, (TransferState, Option<Uuid>)>,
}

impl Tracker {
    async fn forward(
        mut self,
        mut transfers: broadcast::Receiver<TransferEvent>,
        mut launches: broadcast::Receiver<LaunchEvent>,
        mut edits: mpsc::UnboundedReceiver<Uuid>,
        mut stopped: oneshot::Receiver<()>,
    ) {
        use broadcast::error::{RecvError, TryRecvError};
        loop {
            tokio::select! {
                biased;
                event = transfers.recv() => match event {
                    Ok(event) => self.transfer(event).await,
                    Err(RecvError::Lagged(_)) => self.resync().await,
                    Err(RecvError::Closed) => break,
                },
                event = launches.recv() => match event {
                    Ok(event) => self.launch(event).await,
                    Err(RecvError::Lagged(_)) => self.resync().await,
                    Err(RecvError::Closed) => break,
                },
                Some(game_id) = edits.recv() => self.edited(game_id).await,
                _ = &mut stopped => break,
            }
        }
        loop {
            match transfers.try_recv() {
                Ok(event) => self.transfer(event).await,
                Err(TryRecvError::Lagged(_)) => self.resync().await,
                Err(_) => break,
            }
        }
        loop {
            match launches.try_recv() {
                Ok(event) => self.launch(event).await,
                Err(TryRecvError::Lagged(_)) => self.resync().await,
                Err(_) => break,
            }
        }
        while let Ok(game_id) = edits.try_recv() {
            self.edited(game_id).await;
        }
    }

    /// A call added or edited the game: report any move first, then the change.
    async fn edited(&mut self, game_id: Uuid) {
        self.check_unless_running(game_id).await;
        self.publish(EngineEvent::GameChanged { game_id });
    }

    /// Events were lost, so what was last seen may be out of date.
    async fn resync(&mut self) {
        self.reread().await;
        self.publish(EngineEvent::Resync);
    }

    /// What can't be read keeps its last seen state, which must not stop the engine.
    async fn reread(&mut self) {
        let store = Arc::clone(&self.store);
        let read = tokio::task::spawn_blocking(move || {
            let games = store.games().and_then(|games| {
                let played = played(&store)?;
                Ok(games
                    .into_iter()
                    .map(|g| (g.id, settled(g.id, g.state, &played)))
                    .collect())
            });
            let jobs = store.transfers(None, u32::MAX).map(|jobs| {
                jobs.into_iter()
                    .map(|j| (j.id, (j.state, j.game_id)))
                    .collect()
            });
            (games, jobs)
        })
        .await;
        if let Ok((games, jobs)) = read {
            if let Ok(games) = games {
                self.games = games;
            }
            if let Ok(jobs) = jobs {
                self.jobs = jobs;
            }
        }
    }

    async fn transfer(&mut self, event: TransferEvent) {
        match event {
            TransferEvent::Changed(job) => {
                let (state, game) = (job.state, job.game_id);
                let before = self.jobs.insert(job.id, (state, game));
                self.publish(EngineEvent::TransferChanged { job });
                // Progress alone never moves a game.
                if let Some(game) = game
                    && before.map(|(state, _)| state) != Some(state)
                {
                    self.check_unless_running(game).await;
                }
            }
            TransferEvent::Removed(id) => {
                let game = self.jobs.remove(&id).and_then(|(_, game)| game);
                self.publish(EngineEvent::TransferRemoved { id });
                if let Some(game) = game {
                    self.check_unless_running(game).await;
                }
            }
        }
    }

    async fn launch(&mut self, event: LaunchEvent) {
        match event {
            LaunchEvent::Started {
                game_id,
                session_id,
                pid,
            } => {
                self.publish(EngineEvent::GameStarted {
                    game_id,
                    session_id,
                    pid,
                });
                // Not read back: a short game may already be over.
                self.moved(game_id, Some(GameState::Running));
            }
            LaunchEvent::Exited { game_id, summary } => {
                self.publish(EngineEvent::GameExited { game_id, summary });
                self.check(game_id).await;
            }
            LaunchEvent::Suspended { game_id } => {
                self.publish(EngineEvent::GameSuspended { game_id });
                self.moved(game_id, Some(GameState::Suspended));
            }
            LaunchEvent::Resumed { game_id } => {
                self.publish(EngineEvent::GameResumed { game_id });
                self.moved(game_id, Some(GameState::Running));
            }
        }
    }

    /// Neither a transfer nor an edit moves a game that is running; its exit reads it again.
    async fn check_unless_running(&mut self, game_id: Uuid) {
        if !self.games.get(&game_id).is_some_and(|s| s.is_running()) {
            self.check(game_id).await;
        }
    }

    async fn check(&mut self, game_id: Uuid) {
        let store = Arc::clone(&self.store);
        let read = tokio::task::spawn_blocking(move || {
            let Some(game) = store.game(game_id)? else {
                return Ok(None);
            };
            let played = played(&store)?;
            Ok::<_, StoreError>(Some(settled(game_id, game.state, &played)))
        })
        .await;
        // An unreadable record says nothing about the game having moved.
        if let Ok(Ok(state)) = read {
            self.moved(game_id, state);
        }
    }

    fn moved(&mut self, game_id: Uuid, state: Option<GameState>) {
        let before = match state {
            Some(state) => self.games.insert(game_id, state),
            None => self.games.remove(&game_id),
        };
        if before != state {
            self.publish(EngineEvent::GameStateChanged { game_id, state });
        }
    }

    fn publish(&self, event: EngineEvent) {
        // Nobody listening is fine.
        let _ = self.events.send(event);
    }
}

/// The games with a play session open.
fn played(store: &Store) -> Result<HashSet<Uuid>, StoreError> {
    let open = store.list_open_sessions()?;
    Ok(open.into_iter().map(|s| s.game_id).collect())
}

/// A launch being prepared and a save operation hold a game as `Running` and may give it
/// back without any event. Only a game with a session is really running, and only an
/// `Installed` one can be held.
fn settled(game_id: Uuid, state: GameState, played: &HashSet<Uuid>) -> GameState {
    if state == GameState::Running && !played.contains(&game_id) {
        GameState::Installed
    } else {
        state
    }
}

#[cfg(test)]
#[path = "forward_tests.rs"]
mod tests;
