//! The open connections: who each speaks for, the limits on them and what is sent to them.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Mutex, MutexGuard, PoisonError};

use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;
use uuid::Uuid;

use crate::Token;
use crate::limit::Bucket;

/// Lines that may wait to be written to one connection.
pub(crate) const QUEUE: usize = 64;
pub(crate) const MAX_CONNECTIONS: usize = 32;
/// Of those, the ones that haven't proven a token yet.
pub(crate) const MAX_UNPROVEN: usize = 8;
pub(crate) const MAX_PER_TOKEN: usize = 4;

pub(crate) type Queue = mpsc::Sender<Vec<u8>>;
/// Resolves when the hub has let go of the connection.
pub(crate) type Closed = oneshot::Receiver<()>;

#[derive(Debug, Default)]
pub(crate) struct Hub {
    state: Mutex<State>,
}

#[derive(Debug, Default)]
struct State {
    last: u64,
    connections: BTreeMap<u64, Connection>,
    /// Kept over reconnects, so that reconnecting buys no new requests.
    buckets: HashMap<Token, (Uuid, Bucket)>,
}

#[derive(Debug)]
struct Connection {
    run: Option<(Uuid, Token)>,
    queue: Queue,
    /// Dropped with the entry, which is what closes the connection.
    _open: oneshot::Sender<()>,
}

impl Hub {
    fn state(&self) -> MutexGuard<'_, State> {
        // Every change is a single insert or remove, so a poisoned lock is still sound.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `None` when there is no room for another.
    pub(crate) fn admit(&self, queue: Queue) -> Option<(u64, Closed)> {
        let mut state = self.state();
        let unproven = state.connections.values().filter(|c| c.run.is_none());
        if state.connections.len() >= MAX_CONNECTIONS || unproven.count() >= MAX_UNPROVEN {
            return None;
        }
        state.last += 1;
        let id = state.last;
        let (open, closed) = oneshot::channel();
        let connection = Connection {
            run: None,
            queue,
            _open: open,
        };
        state.connections.insert(id, connection);
        Some((id, closed))
    }

    /// Binds the connection to a run; false when the run has enough of them.
    pub(crate) fn prove(&self, id: u64, game_id: Uuid, token: &Token) -> bool {
        let mut state = self.state();
        let held = state.connections.values();
        let held = held.filter(|c| c.run.as_ref().is_some_and(|(_, t)| t == token));
        if held.count() >= MAX_PER_TOKEN {
            return false;
        }
        match state.connections.get_mut(&id) {
            Some(connection) => connection.run = Some((game_id, token.clone())),
            None => return false,
        }
        let bucket = (game_id, Bucket::new(Instant::now()));
        state.buckets.entry(token.clone()).or_insert(bucket);
        true
    }

    /// Takes one request of the run's allowance.
    pub(crate) fn allow(&self, token: &Token) -> bool {
        let mut state = self.state();
        let bucket = state.buckets.get_mut(token);
        bucket.is_none_or(|(_, bucket)| bucket.take(Instant::now()))
    }

    pub(crate) fn remove(&self, id: u64) {
        self.state().connections.remove(&id);
    }

    pub(crate) fn clear(&self) {
        let mut state = self.state();
        state.connections.clear();
        state.buckets.clear();
    }

    /// Queues `line` for the run's connections and drops it for those with no room.
    pub(crate) fn notify(&self, token: &Token, line: &[u8]) {
        let state = self.state();
        for connection in state.connections.values() {
            if connection.run.as_ref().is_some_and(|(_, t)| t == token) {
                let _ = connection.queue.try_send(line.to_vec());
            }
        }
    }

    /// Closes the game's connections that speak for any run but `current`.
    pub(crate) fn retain(&self, game_id: Uuid, current: Option<&Token>) {
        let over = |game: Uuid, token: &Token| game == game_id && Some(token) != current;
        let mut state = self.state();
        state
            .connections
            .retain(|_, c| !c.run.as_ref().is_some_and(|(g, t)| over(*g, t)));
        state.buckets.retain(|t, (g, _)| !over(*g, t));
    }
}
