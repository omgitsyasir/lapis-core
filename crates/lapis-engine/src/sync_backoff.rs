//! When an instance may be tried again after a pass failed (`protocol/v1/lapis-sync.md` §6.6):
//! a retryable failure waits 30 s, doubling to 30 min; anything else waits for the user.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use tokio::time::Instant;

use crate::sync_transport::OFFLINE;

/// The first retry comes after this long.
pub(crate) const RETRY_FIRST: Duration = Duration::from_secs(30);
/// No retry waits longer.
pub(crate) const RETRY_LAST: Duration = Duration::from_secs(30 * 60);

/// Why an instance is not synced automatically right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Wait {
    #[default]
    None,
    /// The `attempt`th retry (1 for the first) is due at `until`.
    Retry { attempt: u32, until: Instant },
    /// Only a change by the user or the sidecar, or `sync_now`, ends it.
    User,
}

/// How a pass ended, as far as the schedule is concerned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ended {
    Ok,
    /// A retryable failure, or the remote being offline or its process not running.
    Retryable,
    /// Anything else: an error that will repeat, a sign-in, a lock, a quota.
    NeedsUser,
}

impl Ended {
    /// What a failure with this code means; `retryable` is the transport's own word.
    pub(crate) fn of_failure(code: &str, retryable: bool) -> Self {
        let not_running = code == crate::remote_codes::NOT_RUNNING;
        match retryable || code == OFFLINE || not_running {
            true => Self::Retryable,
            false => Self::NeedsUser,
        }
    }
}

/// The delay before retry number `attempt` (1 for the first).
pub(crate) fn retry_delay(attempt: u32) -> Duration {
    let doublings = attempt.saturating_sub(1).min(16);
    RETRY_FIRST
        .saturating_mul(1u32 << doublings)
        .min(RETRY_LAST)
}

impl Wait {
    /// What follows a pass that ended as `ended` at `now`.
    pub(crate) fn after(self, ended: Ended, now: Instant) -> Self {
        match (ended, self) {
            (Ended::Ok, _) => Self::None,
            (Ended::NeedsUser, _) => Self::User,
            (Ended::Retryable, Self::Retry { attempt, .. }) => Self::retry(attempt + 1, now),
            (Ended::Retryable, _) => Self::retry(1, now),
        }
    }

    fn retry(attempt: u32, now: Instant) -> Self {
        Self::Retry {
            attempt,
            until: now + retry_delay(attempt),
        }
    }

    /// Whether an automatic pass is held back at `now`.
    pub(crate) fn blocks(&self, now: Instant) -> bool {
        match self {
            Self::None => false,
            Self::Retry { until, .. } => *until > now,
            Self::User => true,
        }
    }
}

/// The wait of every instance.
#[derive(Debug, Default)]
pub(crate) struct Backoff(Mutex<HashMap<String, Wait>>);

impl Backoff {
    fn map(&self) -> std::sync::MutexGuard<'_, HashMap<String, Wait>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Records how a pass of `remote_id` ended.
    pub(crate) fn report(&self, remote_id: &str, ended: Ended, now: Instant) {
        let mut waits = self.map();
        let before = waits.get(remote_id).copied().unwrap_or_default();
        match before.after(ended, now) {
            Wait::None => waits.remove(remote_id),
            wait => waits.insert(remote_id.to_owned(), wait),
        };
    }

    /// Whether an automatic pass of `remote_id` is held back.
    pub(crate) fn blocks(&self, remote_id: &str, now: Instant) -> bool {
        let waits = self.map();
        waits.get(remote_id).is_some_and(|wait| wait.blocks(now))
    }

    pub(crate) fn wait_of(&self, remote_id: &str) -> Wait {
        self.map().get(remote_id).copied().unwrap_or_default()
    }

    /// Ends any wait of the instance: something the wait was for has changed.
    pub(crate) fn clear(&self, remote_id: &str) {
        self.map().remove(remote_id);
    }

    /// Ends a wait for the user, and says whether there was one.
    pub(crate) fn clear_user(&self, remote_id: &str) -> bool {
        let mut waits = self.map();
        let waiting = waits.get(remote_id) == Some(&Wait::User);
        if waiting {
            waits.remove(remote_id);
        }
        waiting
    }

    /// The instances whose retry is due at `now`.
    pub(crate) fn due_retries(&self, now: Instant) -> Vec<String> {
        let waits = self.map();
        let mut due: Vec<String> = waits
            .iter()
            .filter(|(_, wait)| matches!(wait, Wait::Retry { until, .. } if *until <= now))
            .map(|(id, _)| id.clone())
            .collect();
        due.sort();
        due
    }

    /// The network is back: every instance waiting to retry is due now. Returns them.
    pub(crate) fn reconnected(&self, now: Instant) -> Vec<String> {
        let mut waits = self.map();
        let mut due = Vec::new();
        for (id, wait) in waits.iter_mut() {
            if let Wait::Retry { attempt, .. } = *wait {
                *wait = Wait::Retry {
                    attempt,
                    until: now,
                };
                due.push(id.clone());
            }
        }
        due.sort();
        due
    }
}

#[cfg(test)]
#[path = "sync_backoff_tests.rs"]
mod tests;
