//! How much one sender may send (`protocol/v1/lapis-identity.md` §14.1): in any 60 seconds at
//! most 10 documents and 30 messages in all. What is over is dropped without an answer. A
//! bucket lives only while it has something in the window, so the table stays as small as the
//! number of senders heard within a minute. Since 0.1.0-beta.11.

use std::collections::{HashMap, VecDeque};

use lapis_domain::UserId;

pub(crate) const WINDOW_MS: i64 = 60_000;
pub(crate) const MAX_DOCUMENTS: usize = 10;
pub(crate) const MAX_MESSAGES: usize = 30;

/// A known user, or `None` for everyone else together.
pub(crate) type Sender = Option<UserId>;

#[derive(Debug, Default)]
struct Bucket {
    messages: VecDeque<i64>,
    documents: VecDeque<i64>,
    reported_ms: Option<i64>,
}

fn recent(at: i64, now: i64) -> bool {
    at <= now && now - at < WINDOW_MS
}

fn admit(times: &mut VecDeque<i64>, max: usize, now: i64) -> bool {
    times.retain(|at| recent(*at, now));
    let room = times.len() < max;
    if room {
        times.push_back(now);
    }
    room
}

impl Bucket {
    fn live(&self, now: i64) -> bool {
        self.messages.iter().any(|at| recent(*at, now))
            || self.reported_ms.is_some_and(|at| recent(at, now))
    }
}

#[derive(Debug, Default)]
pub(crate) struct RateLimits {
    buckets: HashMap<Sender, Bucket>,
}

impl RateLimits {
    /// Counts one message; false when the sender is over the limit.
    pub(crate) fn message(&mut self, from: &Sender, now: i64) -> bool {
        self.buckets.retain(|_, bucket| bucket.live(now));
        let bucket = self.buckets.entry(from.clone()).or_default();
        admit(&mut bucket.messages, MAX_MESSAGES, now)
    }

    /// Counts one document, after [`message`](Self::message) took it.
    pub(crate) fn document(&mut self, from: &Sender, now: i64) -> bool {
        let bucket = self.buckets.entry(from.clone()).or_default();
        admit(&mut bucket.documents, MAX_DOCUMENTS, now)
    }

    /// Whether a drop of this sender is to be noted: once a minute at most.
    pub(crate) fn report(&mut self, from: &Sender, now: i64) -> bool {
        let bucket = self.buckets.entry(from.clone()).or_default();
        let due = !bucket.reported_ms.is_some_and(|at| recent(at, now));
        if due {
            bucket.reported_ms = Some(now);
        }
        due
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.buckets.len()
    }
}
