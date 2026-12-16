//! What is queued for one `Service` (Since 0.1.0-beta.10): a FIFO drained by one task, so the
//! notifications reach the process in the order they were made, at most 20 in any second.
//! `richPresence`, `statsUpdated` and `runPidsChanged` of one game are coalesced to the
//! latest while queued, and `runStarted` and `runEnded` are never coalesced or dropped.
//! Past 1024 queued entries the others are dropped and counted; once the queue is below the
//! cap again the service is told, in one `eventsDropped`, before any newer event.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::Value;
use tokio::sync::Notify;
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::remote_registry::locked;
use crate::service_feed_events::{Note, events_dropped};

/// The most notifications in any second.
pub(crate) const MAX_PER_SECOND: usize = 20;
/// The most entries queued before events other than `runStarted` and `runEnded` are dropped.
pub(crate) const CAP: usize = 1024;
const WINDOW: Duration = Duration::from_secs(1);

/// What a push came to.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Pushed {
    /// Queued, or merged into a queued one.
    Queued,
    /// Dropped for want of room; `report` is true for the first drop in a second.
    Dropped { report: bool },
}

#[derive(Debug, Default)]
struct Queue {
    entries: VecDeque<Note>,
    /// Events dropped since the service was last told.
    dropped: u64,
    reported: Option<Instant>,
    /// When the last sends were made, oldest first; at most [`MAX_PER_SECOND`].
    sent: VecDeque<Instant>,
    closed: bool,
}

impl Queue {
    /// Puts the notice of what was dropped behind what is queued, once there is room.
    fn tell_of_drops(&mut self) {
        if self.dropped > 0 && self.entries.len() < CAP {
            let notice = events_dropped(std::mem::take(&mut self.dropped));
            self.entries.push_back(notice);
        }
    }
}

/// What one step of delivery came to.
enum Step {
    Closed,
    /// Nothing is queued.
    Idle,
    /// Something is queued, but 20 were sent in the last second; the time it may be sent.
    Wait(Instant),
    Sent,
}

pub(crate) struct Outbox {
    queue: Mutex<Queue>,
    wake: Notify,
    send: Box<dyn Fn(&Value) + Send + Sync>,
}

impl std::fmt::Debug for Outbox {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Outbox").finish_non_exhaustive()
    }
}

fn coalesced(kind: &str) -> bool {
    matches!(kind, "richPresence" | "statsUpdated" | "runPidsChanged")
}

fn never_dropped(kind: &str) -> bool {
    matches!(kind, "runStarted" | "runEnded")
}

impl Outbox {
    /// An outbox that hands each notification's params to `send`, which must not block.
    pub(crate) fn new(send: impl Fn(&Value) + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self {
            queue: Mutex::default(),
            wake: Notify::new(),
            send: Box::new(send),
        })
    }

    pub(crate) fn push(&self, note: Note) -> Pushed {
        let mut queue = locked(&self.queue);
        if queue.closed {
            return Pushed::Queued;
        }
        if coalesced(note.kind) {
            let same = |e: &Note| e.kind == note.kind && e.game_id == note.game_id;
            if let Some(held) = queue.entries.iter_mut().find(|e| same(e)) {
                held.params = note.params;
                return Pushed::Queued;
            }
        }
        if queue.entries.len() >= CAP && !never_dropped(note.kind) {
            queue.dropped += 1;
            let now = Instant::now();
            let report = (queue.reported).is_none_or(|at| now.duration_since(at) >= WINDOW);
            if report {
                queue.reported = Some(now);
            }
            return Pushed::Dropped { report };
        }
        queue.tell_of_drops();
        queue.entries.push_back(note);
        drop(queue);
        self.wake.notify_one();
        Pushed::Queued
    }

    /// Ends delivery and forgets what is queued.
    pub(crate) fn close(&self) {
        let mut queue = locked(&self.queue);
        queue.closed = true;
        queue.entries.clear();
        queue.dropped = 0;
        drop(queue);
        self.wake.notify_one();
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        locked(&self.queue).entries.len()
    }

    fn step(&self) -> Step {
        let mut queue = locked(&self.queue);
        if queue.closed {
            return Step::Closed;
        }
        queue.tell_of_drops();
        if queue.entries.is_empty() {
            return Step::Idle;
        }
        let now = Instant::now();
        if queue.sent.len() == MAX_PER_SECOND
            && let Some(&oldest) = queue.sent.front()
        {
            if now < oldest + WINDOW {
                return Step::Wait(oldest + WINDOW);
            }
            queue.sent.pop_front();
        }
        let Some(note) = queue.entries.pop_front() else {
            return Step::Idle;
        };
        queue.sent.push_back(now);
        (self.send)(&note.params);
        Step::Sent
    }

    /// Sends what the rate allows right now, without waiting for more.
    pub(crate) fn flush(&self) {
        while matches!(self.step(), Step::Sent) {}
    }
}

/// Sends what is queued, one at a time and within the rate, until the outbox is closed.
/// What is queued while it waits for the rate still coalesces.
pub(crate) fn spawn(outbox: Arc<Outbox>) -> JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            match outbox.step() {
                Step::Closed => return,
                Step::Idle => outbox.wake.notified().await,
                Step::Wait(until) => tokio::time::sleep_until(until).await,
                Step::Sent => {}
            }
        }
    })
}

#[cfg(test)]
#[path = "service_outbox_tests.rs"]
mod tests;
