//! How a long-lived sidecar is supervised (`protocol/v1/lapis-sync.md` §6.2): the state it is
//! in and when a process that exited is started again. Pure: time is passed in.

use std::collections::VecDeque;
use std::time::Duration;

use serde::Serialize;
use tokio::time::Instant;

/// The first delay before a restart; each later one doubles.
const FIRST_DELAY: Duration = Duration::from_secs(1);
/// The longest delay.
const MAX_DELAY: Duration = Duration::from_secs(5 * 60);
/// A process that ran this long was healthy: the next exit starts again from the first delay.
const HEALTHY: Duration = Duration::from_secs(10 * 60);
/// This many exits within [`WINDOW`] make a crash loop.
const CRASH_EXITS: usize = 5;
const WINDOW: Duration = Duration::from_secs(10 * 60);

/// Where the process of an extension is in its life.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DaemonState {
    /// Being started: spawned, `initialize` and the engine's `configure` calls under way.
    Starting,
    Running,
    /// Exited; waiting to be started again.
    Backoff,
    /// Not started again until it is reset: a crash loop, a protocol mismatch, or unusable.
    Failed,
    /// Stopped on purpose.
    Stopped,
}

/// What happens after an exit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Next {
    /// Start again after this long.
    Restart(Duration),
    /// A crash loop: stay down until [`Restarts::reset`].
    GiveUp,
}

/// The restart policy: delays of 1 s, 2 s, 4 s ... up to 5 min that start over after 10 min
/// up, and 5 exits within 10 min give up.
#[derive(Debug, Default)]
pub(crate) struct Restarts {
    /// Exits since the last healthy run.
    streak: u32,
    exits: VecDeque<Instant>,
    /// Starts after the first, in all.
    total: u32,
}

impl Restarts {
    /// A process that started at `started` has exited at `now`.
    pub fn on_exit(&mut self, started: Instant, now: Instant) -> Next {
        if now.saturating_duration_since(started) >= HEALTHY {
            self.streak = 0;
        }
        self.exits.push_back(now);
        while self
            .exits
            .front()
            .is_some_and(|first| now.saturating_duration_since(*first) > WINDOW)
        {
            self.exits.pop_front();
        }
        if self.exits.len() >= CRASH_EXITS {
            return Next::GiveUp;
        }
        let shift = self.streak.min(16);
        self.streak += 1;
        self.total += 1;
        Next::Restart((FIRST_DELAY * 2u32.pow(shift)).min(MAX_DELAY))
    }

    /// A start that was asked for (a changed config), which is no exit.
    pub fn on_requested(&mut self) {
        self.total += 1;
    }

    /// Forgets every exit, for an extension that is enabled again.
    pub fn reset(&mut self) {
        self.streak = 0;
        self.exits.clear();
    }

    /// How many times the process was started again.
    pub fn total(&self) -> u32 {
        self.total
    }
}

#[cfg(test)]
#[path = "daemon_state_tests.rs"]
mod tests;
