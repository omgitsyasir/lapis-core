//! The running tasks. A job's task is its only writer while it lives, so others ask it to
//! stop through here.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use tokio::sync::watch;
use uuid::Uuid;

/// What a task has been asked to do.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Signal {
    #[default]
    None,
    Pause,
    Cancel,
    Shutdown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Phase {
    Waiting,
    Downloading,
    Finalizing,
    Committing,
}

/// Becomes an error when the task has ended, which is the signal waited for.
pub(crate) type Done = watch::Receiver<()>;

#[derive(Debug)]
struct Entry {
    phase: Phase,
    signal: watch::Sender<Signal>,
    /// The task is writing its outcome and will take no more signals.
    closing: bool,
    /// Set once a pause or cancel has been persisted.
    stopped: watch::Receiver<bool>,
    done: Done,
}

/// The task's end of its entry. Dropping it removes the entry.
#[derive(Debug)]
pub(crate) struct Handle<'a> {
    registry: &'a Registry,
    id: Uuid,
    pub signal: watch::Receiver<Signal>,
    pub stopped: watch::Sender<bool>,
}

/// The receiving half, held until the task is spawned.
#[derive(Debug)]
pub(crate) struct Ticket {
    id: Uuid,
    signal: watch::Receiver<Signal>,
    stopped: watch::Sender<bool>,
    done: watch::Sender<()>,
}

/// The answer to asking a task to stop.
#[derive(Debug)]
pub(crate) enum Asked {
    /// No task: the caller writes the job itself.
    Idle,
    /// The task will persist the stop and then report it here.
    Signalled(watch::Receiver<bool>),
    /// Already stopping or finishing; wait and ask again.
    Busy(Done),
    Refused,
}

#[derive(Debug, Default)]
struct State {
    entries: HashMap<Uuid, Entry>,
    closed: bool,
}

#[derive(Debug, Default)]
pub(crate) struct Registry {
    state: Mutex<State>,
}

impl Registry {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Makes the job's entry. `None` once shut down or when it already has a task.
    pub fn register(&self, id: Uuid, phase: Phase) -> Option<Ticket> {
        let mut state = self.lock();
        if state.closed || state.entries.contains_key(&id) {
            return None;
        }
        let (signal, signal_rx) = watch::channel(Signal::None);
        let (stopped_tx, stopped) = watch::channel(false);
        let (done_tx, done) = watch::channel(());
        let entry = Entry {
            phase,
            signal,
            closing: false,
            stopped,
            done,
        };
        state.entries.insert(id, entry);
        Some(Ticket {
            id,
            signal: signal_rx,
            stopped: stopped_tx,
            done: done_tx,
        })
    }

    /// Splits a ticket into the handle the task uses and the guard that ends it.
    pub fn attach(&self, ticket: Ticket) -> (Handle<'_>, watch::Sender<()>) {
        let handle = Handle {
            registry: self,
            id: ticket.id,
            signal: ticket.signal,
            stopped: ticket.stopped,
        };
        (handle, ticket.done)
    }

    /// Asks the task to stop, if it is in a phase that `allows` it.
    pub fn ask(&self, id: Uuid, signal: Signal, allows: fn(Phase) -> bool) -> Asked {
        let state = self.lock();
        let Some(entry) = state.entries.get(&id) else {
            return Asked::Idle;
        };
        if entry.closing || *entry.signal.borrow() != Signal::None {
            return Asked::Busy(entry.done.clone());
        }
        if !allows(entry.phase) {
            return Asked::Refused;
        }
        entry.signal.send_replace(signal);
        Asked::Signalled(entry.stopped.clone())
    }

    pub fn done(&self, id: Uuid) -> Option<Done> {
        self.lock().entries.get(&id).map(|e| e.done.clone())
    }

    pub fn is_closed(&self) -> bool {
        self.lock().closed
    }

    /// Refuses new tasks and asks each one that can still stop to do so.
    pub fn close(&self) -> Vec<Done> {
        let mut state = self.lock();
        state.closed = true;
        for entry in state.entries.values() {
            let idle = *entry.signal.borrow() == Signal::None;
            if idle && entry.phase != Phase::Committing {
                entry.signal.send_replace(Signal::Shutdown);
            }
        }
        state.entries.values().map(|e| e.done.clone()).collect()
    }
}

impl Handle<'_> {
    /// Moves to the next phase, unless a stop or a shutdown was asked for first.
    pub fn advance(&self, phase: Phase) -> Result<(), Signal> {
        let mut state = self.registry.lock();
        let signal = *self.signal.borrow();
        if signal != Signal::None {
            return Err(signal);
        }
        // A task that was committing when the registry closed was not signalled.
        if state.closed {
            return Err(Signal::Shutdown);
        }
        if let Some(entry) = state.entries.get_mut(&self.id) {
            entry.phase = phase;
        }
        Ok(())
    }

    /// Stops taking signals before writing an outcome, unless a stop was asked for first.
    pub fn close(&self) -> Result<(), Signal> {
        let mut state = self.registry.lock();
        let signal = *self.signal.borrow();
        if signal != Signal::None {
            return Err(signal);
        }
        if let Some(entry) = state.entries.get_mut(&self.id) {
            entry.closing = true;
        }
        Ok(())
    }
}

impl Drop for Handle<'_> {
    fn drop(&mut self) {
        self.registry.lock().entries.remove(&self.id);
    }
}

/// Waits for a task to end.
pub(crate) async fn ended(mut done: Done) {
    while done.changed().await.is_ok() {}
}
