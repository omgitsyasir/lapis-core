//! The metadata refreshes now running: one a game at most, cancellable until they write.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use lapis_transfers::CancelSignal;
use tokio::sync::watch;
use uuid::Uuid;

use crate::error::LibraryError;

/// The refreshes now running, one for a game at most.
#[derive(Debug, Default)]
pub(crate) struct Refreshes(Mutex<Running>);

#[derive(Debug, Default)]
struct Running {
    /// Set by shutdown: whatever starts from now on is cancelled.
    closed: bool,
    games: HashMap<Uuid, Refresh>,
}

#[derive(Debug)]
struct Refresh {
    cancel: watch::Sender<bool>,
    /// Too late to cancel.
    writing: bool,
}

impl Refreshes {
    fn lock(&self) -> MutexGuard<'_, Running> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether a refresh of `id` is registered.
    pub(crate) fn is_busy(&self, id: Uuid) -> bool {
        self.lock().games.contains_key(&id)
    }

    pub(crate) fn begin(&self, id: Uuid) -> Result<CancelSignal, LibraryError> {
        let mut running = self.lock();
        if running.games.contains_key(&id) {
            return Err(LibraryError::MetadataBusy(id));
        }
        let (cancel, signal) = CancelSignal::new();
        cancel.send_replace(running.closed);
        let refresh = Refresh {
            cancel,
            writing: false,
        };
        running.games.insert(id, refresh);
        Ok(signal)
    }

    pub(crate) fn cancel(&self, id: Uuid) -> bool {
        match self.lock().games.get(&id) {
            Some(refresh) if !refresh.writing => {
                refresh.cancel.send_replace(true);
                true
            }
            _ => false,
        }
    }

    /// The point of no return: `false` if the refresh has been cancelled.
    pub(crate) fn start_writing(&self, id: Uuid) -> bool {
        let mut running = self.lock();
        let Some(refresh) = running.games.get_mut(&id) else {
            return false;
        };
        refresh.writing = !*refresh.cancel.borrow();
        refresh.writing
    }

    /// Forgets the refresh of `id`, however it ended.
    pub(crate) fn end(&self, id: Uuid) {
        self.lock().games.remove(&id);
    }

    pub(crate) fn close(&self) {
        let mut running = self.lock();
        running.closed = true;
        for refresh in running.games.values().filter(|r| !r.writing) {
            refresh.cancel.send_replace(true);
        }
    }
}
