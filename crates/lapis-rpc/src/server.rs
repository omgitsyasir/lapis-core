//! Accepting connections, and what the host does with them.

use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use tokio::sync::{Mutex, mpsc, watch};
use tokio::task::{AbortHandle, JoinHandle, JoinSet};
use uuid::Uuid;

use crate::endpoint::Listener;
use crate::hub::{Hub, QUEUE};
use crate::protocol::notification;
use crate::{Admitted, Bound, ClientMessage, Notification, Refusal, Reply, Token, connection};

pub type HandlerFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// What the host makes of what games send.
pub trait RunHandler: fmt::Debug + Send + Sync {
    /// The game whose run `token` is, and its platform, or `None` to close the connection
    /// without a word.
    fn hello<'a>(&'a self, token: &'a Token) -> HandlerFuture<'a, Option<Admitted>>;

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
        self.hub.notify(token, &notification(told));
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
