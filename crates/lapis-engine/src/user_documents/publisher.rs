//! The task that publishes this user's presence and stats (`protocol/v1/lapis-identity.md`
//! §10.1): at once when the identity is ready and when a run starts or ends, a burst of
//! changes as one leading and one trailing document, and every 15 minutes while ready. It
//! holds the engine only while it works, keeps no timer while nothing is due, and ends with
//! the shutdown. Since 0.1.0-beta.11.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, PoisonError, Weak};
use std::time::Duration;

use tokio::sync::broadcast::{Receiver, error::RecvError};
use tokio::sync::{Notify, watch};
use tokio::time::Instant;

use super::Documents;
use super::presence_build::publish_presence;
use super::stats_build::publish_stats;
use crate::engine::Inner;
use crate::sync_effects::blocking;
use crate::user_identity::IdentityStateKind;
use crate::{EngineEvent, LapisEngine};

/// At most one presence in this time.
const PRESENCE_EVERY: Duration = Duration::from_secs(5);
/// At most one stats document in this time.
const STATS_EVERY: Duration = Duration::from_secs(60);
/// Both are published again after this long while ready.
const TIMER: Duration = Duration::from_secs(15 * 60);

/// What became of a publication that was due.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sent {
    /// A document went out.
    Out,
    /// It would say what the last one said, so nothing went out.
    Unchanged,
    /// No ready identity, or it failed.
    NotReady,
}

/// What was changed from outside the task (a merge, an own device's message, a setting).
#[derive(Debug, Default)]
pub(crate) struct Marks {
    presence: AtomicBool,
    stats: AtomicBool,
    wake: Arc<Notify>,
}

impl Documents {
    /// The presence is out of date: a visibility changed, or another own device's state did.
    pub(crate) fn mark_presence_dirty(&self) {
        self.marks.presence.store(true, Ordering::SeqCst);
        self.marks.wake.notify_one();
    }

    /// The stats are out of date: a merge brought playtime or achievements.
    pub(crate) fn mark_stats_dirty(&self) {
        self.marks.stats.store(true, Ordering::SeqCst);
        self.marks.wake.notify_one();
    }

    fn keep_publisher(&self, task: tokio::task::JoinHandle<()>) {
        *self
            .publisher
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(task);
    }
}

/// One kind of document and how often it may go out.
#[derive(Debug)]
struct Gate {
    dirty: bool,
    last: Option<Instant>,
    every: Duration,
}

impl Gate {
    fn new(every: Duration) -> Self {
        Self {
            dirty: true,
            last: None,
            every,
        }
    }

    /// When the document may go out: now when none did lately, else after the pause.
    fn due_at(&self) -> Option<Instant> {
        let at = self
            .last
            .map_or_else(Instant::now, |last| last + self.every);
        self.dirty.then_some(at)
    }

    fn is_due(&self, now: Instant) -> bool {
        self.dirty && self.last.is_none_or(|last| last + self.every <= now)
    }
}

#[derive(Debug)]
struct State {
    presence: Gate,
    stats: Gate,
    /// When both are published again; only while a document went out.
    timer: Option<Instant>,
    /// The next presence goes out even when nothing in it changed: the timer asked.
    presence_always: bool,
}

impl State {
    fn new() -> Self {
        Self {
            presence: Gate::new(PRESENCE_EVERY),
            stats: Gate::new(STATS_EVERY),
            timer: None,
            presence_always: false,
        }
    }

    fn mark_all(&mut self) {
        self.presence.dirty = true;
        self.stats.dirty = true;
    }

    fn next_wake(&self) -> Option<Instant> {
        [self.presence.due_at(), self.stats.due_at(), self.timer]
            .into_iter()
            .flatten()
            .min()
    }

    fn take_marks(&mut self, documents: &Documents) {
        self.presence.dirty |= documents.marks.presence.swap(false, Ordering::SeqCst);
        self.stats.dirty |= documents.marks.stats.swap(false, Ordering::SeqCst);
    }

    fn on_event(&mut self, documents: &Documents, event: &EngineEvent) {
        match event {
            EngineEvent::GameStarted { game_id, .. } => {
                documents.note_run_started(*game_id);
                self.presence.dirty = true;
            }
            EngineEvent::GameExited { .. } => self.mark_all(),
            EngineEvent::RunAttributesChanged { .. } => self.presence.dirty = true,
            EngineEvent::AchievementUnlocked { .. } => self.stats.dirty = true,
            EngineEvent::IdentityChanged {
                state: IdentityStateKind::Ready,
            } => self.mark_all(),
            _ => {}
        }
    }

    /// Publishes what is due. An identity that is not ready publishes nothing and keeps no
    /// timer; what failed is tried again with the next change or the timer.
    async fn flush(&mut self, inner: &Arc<Inner>) {
        let now = Instant::now();
        if self.timer.is_some_and(|at| at <= now) {
            self.mark_all();
            self.presence_always = true;
            self.timer = Some(now + TIMER);
        }
        let (presence, stats) = (self.presence.is_due(now), self.stats.is_due(now));
        if !(presence || stats) {
            return;
        }
        let Ok(_permit) = inner.enter() else {
            // Shutting down: nothing more goes out.
            self.presence.dirty = false;
            self.stats.dirty = false;
            return;
        };
        let always = self.presence_always;
        let done = blocking(inner, move |inner| {
            let presence =
                presence.then(|| publish_presence(inner, always).unwrap_or(Sent::NotReady));
            let stats = stats.then(|| match publish_stats(inner) {
                Ok(true) => Sent::Out,
                _ => Sent::NotReady,
            });
            Ok((presence, stats))
        })
        .await;
        let (presence_sent, stats_sent) =
            done.unwrap_or((Some(Sent::NotReady), Some(Sent::NotReady)));
        if presence_sent.is_some() {
            self.presence_always = false;
        }
        let (mut went_out, mut not_ready) = (false, false);
        for (gate, sent) in [
            (&mut self.presence, presence_sent),
            (&mut self.stats, stats_sent),
        ] {
            let Some(sent) = sent else { continue };
            gate.dirty = false;
            match sent {
                Sent::Out => {
                    gate.last = Some(now);
                    went_out = true;
                }
                Sent::Unchanged => {}
                Sent::NotReady => not_ready = true,
            }
        }
        if went_out {
            self.timer.get_or_insert(now + TIMER);
        } else if not_ready {
            self.timer = None;
        }
    }
}

async fn sleep_until(at: Option<Instant>) {
    match at {
        Some(at) => tokio::time::sleep_until(at).await,
        None => std::future::pending().await,
    }
}

async fn run(
    mut events: Receiver<EngineEvent>,
    weak: Weak<Inner>,
    wake: Arc<Notify>,
    mut stopped: watch::Receiver<bool>,
) {
    let mut state = State::new();
    loop {
        let Some(inner) = weak.upgrade() else { return };
        state.take_marks(&inner.documents);
        state.flush(&inner).await;
        drop(inner);
        tokio::select! {
            _ = stopped.wait_for(|stopping| *stopping) => return,
            () = wake.notified() => {}
            () = sleep_until(state.next_wake()) => {}
            event = events.recv() => match event {
                Ok(EngineEvent::ShutDown) | Err(RecvError::Closed) => return,
                Ok(event) => match weak.upgrade() {
                    Some(inner) => state.on_event(&inner.documents, &event),
                    None => return,
                },
                // What was missed is made up by publishing again.
                Err(RecvError::Lagged(_)) => state.mark_all(),
            },
        }
    }
}

/// Starts the task. It subscribes before it first looks, so no start or end is missed, and
/// it publishes once when the identity is ready.
pub(crate) fn start(inner: &Arc<Inner>) {
    let events = LapisEngine::of(Arc::clone(inner)).subscribe();
    let wake = Arc::clone(&inner.documents.marks.wake);
    let stopped = inner.stopping.subscribe();
    let task = tokio::spawn(run(events, Arc::downgrade(inner), wake, stopped));
    inner.documents.keep_publisher(task);
}
