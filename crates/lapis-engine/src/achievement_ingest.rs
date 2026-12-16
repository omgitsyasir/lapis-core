//! Reads the achievement files of games this engine started: every poll while they run, and
//! once more when they exit. Unlocks go through the ordinary unlock path.

use std::collections::HashMap;
use std::sync::{Arc, Weak};
use std::time::Duration;

use lapis_saves::ResolveContext;
use tokio::sync::broadcast::{self, error::RecvError};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio::time::MissedTickBehavior;
use uuid::Uuid;

use crate::EngineEvent;
use crate::achievement_ingest_read::{RunState, ingest, native_context};
use crate::engine::Inner;

const MIN_POLL: Duration = Duration::from_millis(10);
const MAX_POLL: Duration = Duration::from_secs(2);

/// The task that starts and ends a watcher per run.
#[derive(Debug)]
pub(crate) struct Ingest {
    task: JoinHandle<()>,
}

impl Ingest {
    /// Subscribe before anything can start a game, so no start is missed.
    pub(crate) fn start(
        events: broadcast::Receiver<EngineEvent>,
        inner: &Arc<Inner>,
        poll: Duration,
    ) -> Self {
        let poll = poll.clamp(MIN_POLL, MAX_POLL);
        let task = tokio::spawn(follow(events, Arc::downgrade(inner), poll));
        Self { task }
    }
}

/// Stops the task and every watcher with it.
impl Drop for Ingest {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// One run's watcher; told to finish when the run exits.
struct Watcher {
    exited: oneshot::Sender<()>,
    task: JoinHandle<()>,
}

/// The running watchers, and the reads at a run's end still going. All are aborted when this
/// is dropped, as when the task is aborted.
#[derive(Default)]
struct Watchers {
    running: HashMap<Uuid, Watcher>,
    ending: Vec<JoinHandle<()>>,
}

impl Watchers {
    fn ended(&mut self, task: JoinHandle<()>) {
        self.ending.retain(|task| !task.is_finished());
        self.ending.push(task);
    }
}

impl Drop for Watchers {
    fn drop(&mut self) {
        let ending = self.ending.iter();
        for task in self.running.values().map(|w| &w.task).chain(ending) {
            task.abort();
        }
    }
}

async fn follow(mut events: broadcast::Receiver<EngineEvent>, inner: Weak<Inner>, poll: Duration) {
    let mut watchers = Watchers::default();
    loop {
        let event = match events.recv().await {
            Ok(event) => event,
            // A watcher also notices by itself that its run is over.
            Err(RecvError::Lagged(_)) => continue,
            Err(RecvError::Closed) => return,
        };
        match event {
            EngineEvent::GameStarted { game_id, .. } => {
                if let Some(old) = watchers.running.remove(&game_id) {
                    old.task.abort();
                }
                let (exited, exit) = oneshot::channel();
                let task = tokio::spawn(watch(inner.clone(), game_id, poll, exit));
                watchers.running.insert(game_id, Watcher { exited, task });
            }
            EngineEvent::GameExited { game_id, .. } => {
                let task = match watchers.running.remove(&game_id) {
                    Some(watcher) => {
                        // Gone already when it saw the end first.
                        let _ = watcher.exited.send(());
                        watcher.task
                    }
                    // A run this engine didn't start, such as one an earlier engine left.
                    None => tokio::spawn(read_once(inner.clone(), game_id)),
                };
                watchers.ended(task);
            }
            EngineEvent::ShutDown => return,
            _ => {}
        }
    }
}

/// Polls one run's files until it ends, then reads them all once more.
async fn watch(inner: Weak<Inner>, game_id: Uuid, poll: Duration, mut exit: oneshot::Receiver<()>) {
    let mut context: Option<ResolveContext> = None;
    let mut state = RunState::default();
    let mut ticks = tokio::time::interval(poll);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        let mut ended = tokio::select! {
            _ = &mut exit => true,
            _ = ticks.tick() => false,
        };
        let Some(strong) = inner.upgrade() else {
            return;
        };
        let mut gone = false;
        if !ended {
            match strong.launcher.run_context(game_id).await {
                Ok(Some(found)) => context = Some(found),
                Ok(None) => gone = true,
                // Tried again on the next tick.
                Err(_) => continue,
            }
        }
        let known = context.clone();
        let step = crate::blocking_count::spawn(move || {
            // No run any more: over, unless it is yet to be recorded.
            if gone && (known.is_some() || !running(&strong, game_id)) {
                ended = true;
            }
            if ended || known.is_some() {
                let context = known.or_else(|| {
                    let game = strong.store.game(game_id).ok().flatten()?;
                    Some(native_context(&strong, &game))
                });
                if let Some(context) = context {
                    ingest(&strong, game_id, &context, &mut state, ended);
                }
            }
            (state, ended)
        })
        .await;
        let Ok((kept, ended)) = step else {
            return;
        };
        if ended {
            return;
        }
        state = kept;
    }
}

/// Reads every file of a run that wasn't watched, once, as it ends.
async fn read_once(inner: Weak<Inner>, game_id: Uuid) {
    let Some(inner) = inner.upgrade() else {
        return;
    };
    let _ = crate::blocking_count::spawn(move || {
        let Ok(Some(game)) = inner.store.game(game_id) else {
            return;
        };
        let context = native_context(&inner, &game);
        ingest(&inner, game_id, &context, &mut RunState::default(), true);
    })
    .await;
}

fn running(inner: &Inner, game_id: Uuid) -> bool {
    let game = inner.store.game(game_id).ok().flatten();
    game.is_some_and(|game| game.state.is_running())
}

#[cfg(test)]
#[path = "achievement_ingest_tests.rs"]
mod tests;
