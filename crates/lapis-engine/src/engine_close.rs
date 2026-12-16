//! Shutting the engine down: the order in which everything is stopped.

use std::sync::{Arc, PoisonError};

use crate::EngineEvent;
use crate::engine::Inner;

pub(crate) async fn close(inner: Arc<Inner>) {
    // Before waiting on the gate, which a hung metadata provider would otherwise hold.
    inner.refreshes.close();
    // Likewise a download, which may take as long as it likes.
    inner.stopping.send_replace(true);
    // First, so that no game asks for anything more.
    let ipc = inner
        .ipc
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
    if let Some(ipc) = ipc {
        ipc.stop().await;
    }
    // Dropping it stops it, and every watcher with it.
    let _ = inner.ingest.lock().map(|mut held| held.take());
    // Pending calls of a pass fail, so that the pass ends and lets go of the gate.
    tokio::join!(
        crate::remote_open::stop_all(&inner),
        crate::services::stop_all(&inner)
    );
    let _all_done = inner.gate.write().await;
    tokio::join!(inner.transfers.shutdown(), inner.launcher.shutdown());
    let forwarder = inner
        .forwarder
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
    if let Some(forwarder) = forwarder {
        forwarder.finish().await;
    }
    inner.publish(EngineEvent::ShutDown);
    let store = Arc::clone(&inner.store);
    // Only tidying: the write-ahead log is read on the next open either way.
    let _ = crate::blocking_count::spawn(move || store.checkpoint()).await;
    let lock = inner
        .lock
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
    drop(lock);
    inner.closed.send_replace(true);
}
