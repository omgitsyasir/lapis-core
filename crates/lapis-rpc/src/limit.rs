//! How many requests one run may make.

use tokio::time::Instant;

/// Requests that may come at once.
pub(crate) const BURST: u32 = 100;
/// Requests a second after that.
pub(crate) const PER_SECOND: u32 = 20;

/// A token bucket.
#[derive(Debug)]
pub(crate) struct Bucket {
    left: f64,
    at: Instant,
    burst: u32,
    per_second: u32,
}

impl Bucket {
    /// The run's allowance: [`BURST`] at once, then [`PER_SECOND`].
    pub(crate) fn new(now: Instant) -> Self {
        Self::with_rate(now, BURST, PER_SECOND)
    }

    /// A bucket of `burst` requests at once that refills `per_second` a second.
    pub(crate) fn with_rate(now: Instant, burst: u32, per_second: u32) -> Self {
        Self {
            left: f64::from(burst),
            at: now,
            burst,
            per_second,
        }
    }

    /// Takes one request, if there is one left.
    pub(crate) fn take(&mut self, now: Instant) -> bool {
        let passed = now.saturating_duration_since(self.at).as_secs_f64();
        self.at = now;
        let refilled = self.left + passed * f64::from(self.per_second);
        self.left = refilled.min(f64::from(self.burst));
        let allowed = self.left >= 1.0;
        if allowed {
            self.left -= 1.0;
        }
        allowed
    }
}

#[cfg(test)]
#[path = "limit_tests.rs"]
mod tests;
