//! Accepting connections, and what the host does with them.

use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use tokio::sync::{Mutex, mpsc, watch};
use tokio::task::{AbortHandle, JoinHandle, JoinSet};
use uuid::Uuid;

use crate::endpoint::Listener;
use crate::hub::{Connected, Hub, QUEUE};
use crate::protocol::{dedup_key, notification};
use crate::{Admitted, Bound, ClientMessage, Notification, Refusal, Reply, Token, connection};

pub type HandlerFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// What the host makes of what games send.
pub trait RunHandler: fmt::Debug + Send + Sync {
    /// The game whose run `token` is, and its platform, or `None` to close the connection
    /// without a word.
    fn hello<'a>(&'a self, token: &'a Token) -> HandlerFuture<'a, Option<Admitted>>;

    /// What a connection that has just said hello is told, in this order, right after the
    /// answer to its `hello` and before any other notification of the run. Quick and not
    /// waiting: it is called while the run's other notifications are held back. Nothing by
    /// default. Since IPC 1.3.
    fn opening(&self, _game_id: Uuid, _token: &Token) -> Vec<Notification> {
        Vec::new()
    }

    /// Any message but `hello`, from a connection bound to `game_id`. The future is dropped
    /// if the connection is closed, so work that must finish belongs on its own task.
    fn handle<'a>(
        &'a self,
        game_id: Uuid,
        token: &'a Token,
        message: ClientMessage,
    ) -> HandlerFuture<'a, Result<Reply, Refusal>>;
}

/// A serving endpoint. Dropping it stops everything without waiting;
/// [`shutdown`](Self::shutdown) waits.
#[derive(Debug)]
pub struct IpcServer {
    hub: Arc<Hub>,
    stop: watch::Sender<bool>,
    accepting: Mutex<Option<JoinHandle<()>>>,
    abort: AbortHandle,
}

impl Bound {
    /// Starts answering. Call inside a tokio runtime.
    pub fn serve(self, handler: Arc<dyn RunHandler>) -> IpcServer {
        let hub = Arc::new(Hub::default());
        let (stop, stopped) = watch::channel(false);
        let accepting = tokio::spawn(accept(self.listener, Arc::clone(&hub), handler, stopped));
        IpcServer {
            hub,
            stop,
            abort: accepting.abort_handle(),
            accepting: Mutex::new(Some(accepting)),
        }
    }
}

impl IpcServer {
    /// Tells the run's connections. Never waits: a connection that isn't reading loses it.
    pub fn notify(&self, token: &Token, told: &Notification) {
        self.hub
            .notify(token, &notification(told), dedup_key(told).as_deref());
    }

    /// Asks `told` about every connection that has said hello, of every run, and tells each
    /// what it answers for it. `told` runs under the server's lock: it must be quick and must
    /// not call the server. Like [`notify`](Self::notify), never waits. Since IPC 1.4.
    pub fn notify_each(&self, mut told: impl FnMut(Connected<'_>) -> Option<Notification>) {
        self.hub.notify_each(|connection| {
            told(connection).map(|told| (notification(&told), dedup_key(&told)))
        });
    }

    /// Closes the game's connections that speak for any run but `current`.
    pub fn retain(&self, game_id: Uuid, current: Option<&Token>) {
        self.hub.retain(game_id, current);
    }

    /// Stops accepting, ends every connection and releases the endpoint.
    pub async fn shutdown(&self) {
        self.stop.send_replace(true);
        let mut accepting = self.accepting.lock().await;
        if let Some(task) = accepting.as_mut() {
            // It can only fail by panicking or being aborted, and is over either way.
            let _ = task.await;
            *accepting = None;
        }
    }
}

impl Drop for IpcServer {
    fn drop(&mut self) {
        // The connections go with the task's `JoinSet`.
        self.abort.abort();
    }
}

async fn accept(
    mut listener: Listener,
    hub: Arc<Hub>,
    handler: Arc<dyn RunHandler>,
    mut stopped: watch::Receiver<bool>,
) {
    let mut connections = JoinSet::new();
    loop {
        tokio::select! {
            biased;
            _ = stopped.changed() => break,
            Some(_) = connections.join_next() => {}
            accepted = listener.accept() => {
                let Ok(stream) = accepted else {
                    continue;
                };
                let (queue, lines) = mpsc::channel(QUEUE);
                // With no room the stream is dropped, which closes it.
                if let Some((id, closed)) = hub.admit(queue.clone()) {
                    let (hub, handler) = (Arc::clone(&hub), Arc::clone(&handler));
                    let queue = (queue, lines);
                    connections.spawn(connection::run(stream, id, hub, handler, queue, closed));
                }
            }
        }
    }
    connections.shutdown().await;
    hub.clear();
}

#[cfg(test)]
#[path = "server_tests.rs"]
mod tests;
