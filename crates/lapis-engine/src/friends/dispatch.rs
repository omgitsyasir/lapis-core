//! The outbox of the friends transport (`protocol/v1/lapis-identity.md` §16.7). Taking a
//! message never blocks; one task sends, one call in flight for each user and at most
//! [`IN_FLIGHT`] at once, so that what was queued for a user arrives in order.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use lapis_domain::{DiagnosticLevel, DiagnosticSource, UserId};
use lapis_extensions::CallError;
use tokio::sync::{Notify, watch};
use tokio::task::JoinSet;

use super::sidecar::{daemon, send_params};
use super::transport::FriendSend;
use super::{audience, send_result};
use crate::call_rules::CALL_TIME_LIMIT;
use crate::engine::Inner;
use crate::remote_registry::locked;
use crate::sync_effects::blocking;
use crate::user_documents::sink::{DocumentSink, Outbound};

/// The most messages that wait; one more is dropped.
pub(super) const QUEUE_CAP: usize = 256;
pub(super) const IN_FLIGHT: usize = 8;
const BUSY: &str = "friends.busy";
const BUSY_WAIT: Duration = Duration::from_secs(1);
/// A diagnostic only: the outbox is full.
const SEND_DROPPED: &str = "friends.sendDropped";

/// One call to make.
#[derive(Debug)]
pub(super) struct Job {
    pub send: FriendSend,
}

#[derive(Debug, Default)]
struct State {
    intake: VecDeque<Outbound>,
    /// The jobs of each user, with how many of their message have not started.
    lanes: BTreeMap<UserId, VecDeque<(Job, Arc<AtomicUsize>)>>,
    /// Lanes that have a job and no call in flight.
    ready: VecDeque<UserId>,
    busy: BTreeSet<UserId>,
    /// Messages taken in whose calls have not all started.
    held: usize,
    /// Whether the current overflow was said, and whether it is still to be.
    dropping: bool,
    unsaid: bool,
    started: bool,
    closed: bool,
}

impl State {
    fn released(&mut self) {
        self.held = self.held.saturating_sub(1);
        if self.held == 0 {
            self.dropping = false;
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct Outbox {
    state: Mutex<State>,
    wake: Notify,
}

impl Outbox {
    /// Starts the sending task, once. It ends with the engine.
    pub(super) fn start(inner: &Arc<Inner>) {
        let outbox = Arc::clone(&inner.friends.outbox);
        if !std::mem::replace(&mut locked(&outbox.state).started, true) {
            let stop = inner.stopping.subscribe();
            tokio::spawn(run(outbox, Arc::downgrade(inner), stop));
        }
    }

    /// Queues one message, or drops it when the queue is full or the engine closes.
    pub(super) fn push(&self, out: Outbound) {
        let mut state = locked(&self.state);
        if state.closed {
            return;
        }
        if state.held >= QUEUE_CAP {
            if !std::mem::replace(&mut state.dropping, true) {
                state.unsaid = true;
            }
        } else {
            state.held += 1;
            state.intake.push_back(out);
        }
        drop(state);
        self.wake.notify_one();
    }

    /// Whether everything taken in was split by user and its calls have started.
    #[cfg(test)]
    pub(super) fn drained(&self) -> bool {
        locked(&self.state).held == 0
    }

    fn next_item(&self) -> Option<Outbound> {
        locked(&self.state).intake.pop_front()
    }

    /// Puts the jobs of one message in their lanes.
    fn file(&self, jobs: Vec<Job>) {
        let mut state = locked(&self.state);
        if jobs.is_empty() {
            state.released();
            return;
        }
        let waiting = Arc::new(AtomicUsize::new(jobs.len()));
        for job in jobs {
            let user = job.send.user_id.clone();
            let idle = !state.busy.contains(&user);
            let lane = state.lanes.entry(user.clone()).or_default();
            let first = lane.is_empty();
            lane.push_back((job, Arc::clone(&waiting)));
            if first && idle {
                state.ready.push_back(user);
            }
        }
    }

    /// The next job that may start.
    fn start_one(&self) -> Option<Job> {
        let mut state = locked(&self.state);
        let user = state.ready.pop_front()?;
        let (job, waiting) = state.lanes.get_mut(&user)?.pop_front()?;
        state.busy.insert(user);
        if waiting.fetch_sub(1, Ordering::SeqCst) == 1 {
            state.released();
        }
        Some(job)
    }

    fn finished(&self, user: &UserId) {
        let mut state = locked(&self.state);
        state.busy.remove(user);
        if state.lanes.get(user).is_some_and(|lane| !lane.is_empty()) {
            state.ready.push_back(user.clone());
        } else {
            state.lanes.remove(user);
        }
    }

    /// Drops everything, so that no sender waits any more.
    fn close(&self) {
        let mut state = locked(&self.state);
        *state = State {
            closed: true,
            started: true,
            ..State::default()
        };
    }

    async fn report(&self, inner: &Weak<Inner>) {
        if !std::mem::take(&mut locked(&self.state).unsaid) {
            return;
        }
        if let Some(log) = inner.upgrade().map(|inner| Arc::clone(&inner.log)) {
            let message = "friend messages were dropped: too many are waiting".to_owned();
            let (level, source) = (DiagnosticLevel::Warning, DiagnosticSource::Engine);
            let entry = crate::diagnostics::entry(level, source, SEND_DROPPED, message, None);
            log.record(vec![entry]).await;
        }
    }
}

impl DocumentSink for Outbox {
    fn send(&self, out: Outbound) {
        self.push(out);
    }
}

/// Splits one message by user; false once the engine closes.
async fn split(outbox: &Outbox, inner: &Weak<Inner>, out: Outbound) -> bool {
    let Some(inner) = inner.upgrade() else {
        return false;
    };
    let Ok(_open) = inner.enter() else {
        return false;
    };
    // A message that cannot be addressed is dropped; it is published again later.
    let jobs = blocking(&inner, move |inner| {
        Ok(audience::resolve(inner, &out).unwrap_or_default())
    });
    outbox.file(jobs.await.unwrap_or_default());
    true
}

/// Makes the call of `job`, again once after a second when the sidecar is busy.
async fn carry(inner: Weak<Inner>, job: Job) -> UserId {
    let user = job.send.user_id.clone();
    let process = inner.upgrade().and_then(|inner| daemon(&inner));
    if let Some(process) = process.filter(|_| !job.send.transports.is_empty()) {
        let params = send_params(&job.send);
        let call = || process.call_with_limit("friend.send", params.clone(), CALL_TIME_LIMIT);
        let mut answer = call().await;
        if matches!(&answer, Err(CallError::Failed(failure)) if failure.code == BUSY) {
            tokio::time::sleep(BUSY_WAIT).await;
            answer = call().await;
        }
        if let Some(inner) = inner.upgrade() {
            send_result::take(&inner, &job.send, &answer).await;
        }
    }
    user
}

async fn run(outbox: Arc<Outbox>, inner: Weak<Inner>, mut stop: watch::Receiver<bool>) {
    let stopped = async move {
        // An engine dropped without shutdown ends the wait too.
        let _ = stop.wait_for(|stop| *stop).await;
    };
    tokio::pin!(stopped);
    let mut flights = JoinSet::new();
    loop {
        outbox.report(&inner).await;
        while let Some(item) = outbox.next_item() {
            if !split(&outbox, &inner, item).await {
                return outbox.close();
            }
        }
        while flights.len() < IN_FLIGHT
            && let Some(job) = outbox.start_one()
        {
            flights.spawn(carry(inner.clone(), job));
        }
        tokio::select! {
            () = outbox.wake.notified() => {}
            Some(ended) = flights.join_next(), if !flights.is_empty() => {
                if let Ok(user) = ended {
                    outbox.finished(&user);
                }
            }
            () = &mut stopped => break,
        }
    }
    outbox.close();
}
