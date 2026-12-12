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
}

impl Bucket {
    pub(crate) fn new(now: Instant) -> Self {
        Self {
            left: f64::from(BURST),
            at: now,
        }
    }

    /// Takes one request, if there is one left.
    pub(crate) fn take(&mut self, now: Instant) -> bool {
        let passed = now.saturating_duration_since(self.at).as_secs_f64();
        self.at = now;
        self.left = (self.left + passed * f64::from(PER_SECOND)).min(f64::from(BURST));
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
