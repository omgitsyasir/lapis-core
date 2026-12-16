//! The run table and the subscriptions of `Service` extensions (Since 0.1.0-beta.10): who
//! hears of which run event, and what a service that starts mid-run is caught up on.
//! `service_feed_pump.rs` feeds it from the engine's events.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex};

use lapis_extensions::DaemonHandle;
use uuid::Uuid;

use crate::remote_registry::{key, locked};
use crate::service_feed_events::{FeedRun, Note, run_started};
use crate::service_outbox::{self as outbox, Outbox, Pushed};

/// What a service asked to hear.
#[derive(Debug, Clone, Default)]
pub(crate) struct Subscription {
    /// Known event names only.
    pub events: BTreeSet<String>,
    /// The manifest holds the `library` permission; with it, nothing is delivered.
    pub library: bool,
}

impl Subscription {
    fn hears(&self, kind: &str) -> bool {
        self.library && (self.events.contains(kind) || kind == "eventsDropped")
    }
}

#[derive(Debug)]
struct Entry {
    subscription: Subscription,
    /// Present while the process is up (between `initialize` and its end).
    outbox: Option<Arc<Outbox>>,
}

#[derive(Debug, Default)]
struct State {
    subscriptions: HashMap<String, Entry>,
    runs: BTreeMap<Uuid, FeedRun>,
}

/// Who hears of what, and the runs on this device.
#[derive(Debug, Default)]
pub(crate) struct ServiceFeed {
    state: Mutex<State>,
}

impl ServiceFeed {
    /// Registers what the service lists; a process of it has no outbox until it is ready.
    pub(crate) fn subscribe(&self, extension: &str, subscription: Subscription) {
        let mut state = locked(&self.state);
        let entry = Entry {
            subscription,
            outbox: None,
        };
        if let Some(old) = state.subscriptions.insert(key(extension), entry)
            && let Some(outbox) = old.outbox
        {
            outbox.close();
        }
    }

    pub(crate) fn unsubscribe(&self, extension: &str) {
        if let Some(old) = locked(&self.state).subscriptions.remove(&key(extension))
            && let Some(outbox) = old.outbox
        {
            outbox.close();
        }
    }

    /// Opens the outbox of a process that is ready, and queues what it missed: a
    /// `runStarted` for each live run, then that run's latest `richPresence`. Under the
    /// lock, so that no event comes between what is queued and the first one after.
    pub(crate) fn open(&self, extension: &str, handle: DaemonHandle) {
        let mut state = locked(&self.state);
        let State {
            subscriptions,
            runs,
        } = &mut *state;
        let Some(entry) = subscriptions.get_mut(&key(extension)) else {
            return;
        };
        if let Some(old) = entry.outbox.take() {
            old.close();
        }
        let queue = Outbox::new(move |params| handle.notify("event", params));
        let sub = &entry.subscription;
        for (game_id, run) in runs.iter() {
            if sub.hears("runStarted") {
                queue.push(run_started(*game_id, run));
            }
            let latest = run.presence.clone().filter(|_| sub.hears("richPresence"));
            if let Some(params) = latest {
                queue.push(Note {
                    kind: "richPresence",
                    game_id: Some(*game_id),
                    params,
                });
            }
        }
        // What was missed is sent before this returns, so before anything the engine asks
        // of the process; the rest follows within the rate.
        queue.flush();
        outbox::spawn(Arc::clone(&queue));
        entry.outbox = Some(queue);
    }

    /// The process is gone or going: what was queued for it is dropped.
    pub(crate) fn close(&self, extension: &str) {
        let mut state = locked(&self.state);
        if let Some(entry) = state.subscriptions.get_mut(&key(extension))
            && let Some(outbox) = entry.outbox.take()
        {
            outbox.close();
        }
    }

    pub(crate) fn close_all(&self) {
        let mut state = locked(&self.state);
        state.subscriptions.values_mut().for_each(|entry| {
            if let Some(outbox) = entry.outbox.take() {
                outbox.close();
            }
        });
    }

    /// Changes the run table and queues the note the change makes (if any) for every service
    /// that hears of its type, or for the one named, all under one lock: a service opened
    /// meanwhile is caught up on the table either before or after, never both. Returns the
    /// extensions that had an event dropped and are due a log entry.
    pub(crate) fn act(
        &self,
        only: Option<&str>,
        change: impl FnOnce(&mut BTreeMap<Uuid, FeedRun>) -> Option<Note>,
    ) -> Vec<String> {
        let mut state = locked(&self.state);
        let Some(note) = change(&mut state.runs) else {
            return Vec::new();
        };
        let mut report = Vec::new();
        for (name, entry) in &state.subscriptions {
            let wanted = only.is_none_or(|only| key(only) == *name);
            let Some(outbox) = entry.outbox.as_ref().filter(|_| wanted) else {
                continue;
            };
            if entry.subscription.hears(note.kind)
                && outbox.push(note.clone()) == (Pushed::Dropped { report: true })
            {
                report.push(name.clone());
            }
        }
        report
    }

    /// Whether any service wants `runPidsChanged` of the runs there are.
    pub(crate) fn wants_pids(&self) -> bool {
        let state = locked(&self.state);
        let hears = |e: &Entry| e.outbox.is_some() && e.subscription.hears("runPidsChanged");
        !state.runs.is_empty() && state.subscriptions.values().any(hears)
    }

    pub(crate) fn runs(&self) -> Vec<(Uuid, FeedRun)> {
        let state = locked(&self.state);
        state
            .runs
            .iter()
            .map(|(id, run)| (*id, run.clone()))
            .collect()
    }
}

#[cfg(test)]
#[path = "service_feed_tests.rs"]
mod tests;
