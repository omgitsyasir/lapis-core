//! The open connections: who each speaks for, the limits on them and what is sent to them.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Mutex, MutexGuard, PoisonError};

use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;
use uuid::Uuid;

use crate::Token;
use crate::limit::Bucket;

/// One connection that has said hello, as [`IpcServer::notify_each`](crate::IpcServer) shows
/// it.
#[derive(Debug, Clone, Copy)]
pub struct Connected<'a> {
    /// Told apart from every other connection of this server, the closed ones too.
    pub id: u64,
    /// The token of the run it speaks for.
    pub token: &'a Token,
    /// When it said hello.
    pub since: Instant,
}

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

/// A line and the key by which an equal repeat is dropped, when it has one.
pub(crate) type Told = (Vec<u8>, Option<String>);

#[derive(Debug)]
struct Connection {
    run: Option<(Uuid, Token)>,
    queue: Queue,
    /// When it said hello; meaningful once `run` is set.
    since: Instant,
    /// While the connection is being opened (bound, but its arrival snapshot not taken yet):
    /// what was sent to the run meanwhile, in order, to go after the snapshot.
    pending: Option<Vec<Told>>,
    /// The last line sent for each dedup key (a sync notice's dataset): an equal one is dropped.
    last: HashMap<String, Vec<u8>>,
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
            since: Instant::now(),
            pending: None,
            last: HashMap::new(),
            _open: open,
        };
        state.connections.insert(id, connection);
        Some((id, closed))
    }

    /// Binds the connection to a run, which subscribes it to the run's notifications; false when
    /// the run has enough connections. `first` makes the lines it is sent before anything else
    /// (its `hello` answer). Until [`open`](Self::open) what the run is sent is held back for
    /// this connection, so that it comes after the snapshot taken on arrival.
    pub(crate) fn prove(
        &self,
        id: u64,
        game_id: Uuid,
        token: &Token,
        first: impl FnOnce() -> Vec<Vec<u8>>,
    ) -> bool {
        let mut state = self.state();
        let held = state.connections.values();
        let held = held.filter(|c| c.run.as_ref().is_some_and(|(_, t)| t == token));
        if held.count() >= MAX_PER_TOKEN {
            return false;
        }
        match state.connections.get_mut(&id) {
            Some(connection) => {
                connection.run = Some((game_id, token.clone()));
                connection.since = Instant::now();
                // A queue that was just made has room.
                first().into_iter().for_each(|line| {
                    let _ = connection.queue.try_send(line);
                });
                connection.pending = Some(Vec::new());
            }
            None => return false,
        }
        let bucket = (game_id, Bucket::new(Instant::now()));
        state.buckets.entry(token.clone()).or_insert(bucket);
        true
    }

    /// Sends the snapshot taken on arrival, then what the run was sent since the connection was
    /// bound, dropping any line equal to the last one sent for its key. From now on the
    /// connection is told as it happens.
    pub(crate) fn open(&self, id: u64, snapshot: Vec<Told>) {
        let mut state = self.state();
        let Some(connection) = state.connections.get_mut(&id) else {
            return;
        };
        let held = connection.pending.take().unwrap_or_default();
        for (line, key) in snapshot.into_iter().chain(held) {
            connection.deliver(line, key);
        }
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

    /// Queues `line` for the run's connections and drops it for those with no room. A line
    /// with a `key` is dropped for a connection that was last sent exactly that for the key.
    pub(crate) fn notify(&self, token: &Token, line: &[u8], key: Option<&str>) {
        let mut state = self.state();
        for connection in state.connections.values_mut() {
            if connection.run.as_ref().is_some_and(|(_, t)| t == token) {
                connection.tell(line.to_vec(), key.map(str::to_owned));
            }
        }
    }

    /// Queues for each connection that has said hello the line `told` makes for it, if any.
    /// `told` runs under the hub's lock: it must be quick and must not call the server.
    pub(crate) fn notify_each(&self, mut told: impl FnMut(Connected<'_>) -> Option<Told>) {
        let mut state = self.state();
        for (&id, connection) in &mut state.connections {
            let since = connection.since;
            let listener = connection.run.as_ref();
            let listener = listener.map(|(_, token)| Connected { id, token, since });
            if let Some((line, key)) = listener.and_then(&mut told) {
                connection.tell(line, key);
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

impl Connection {
    /// Delivers the line, or holds it back while the connection is being opened.
    fn tell(&mut self, line: Vec<u8>, key: Option<String>) {
        match self.pending.as_mut() {
            Some(held) if held.len() < QUEUE => held.push((line, key)),
            Some(_) => {}
            None => self.deliver(line, key),
        }
    }

    /// Queues the line unless it repeats the last one sent for its key.
    fn deliver(&mut self, line: Vec<u8>, key: Option<String>) {
        if let Some(key) = key {
            if self.last.get(&key) == Some(&line) {
                return;
            }
            self.last.insert(key, line.clone());
        }
        let _ = self.queue.try_send(line);
    }
}
