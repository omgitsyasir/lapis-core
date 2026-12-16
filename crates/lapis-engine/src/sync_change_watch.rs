//! The "on change" trigger of the scheduler: when the op log has grown and gone quiet.

use std::time::Duration;

use tokio::time::Instant;

/// A pass this long after the last growth of the op log...
pub(crate) const QUIET: Duration = Duration::from_secs(10);
/// ...and at most this long after the first.
pub(crate) const LONGEST: Duration = Duration::from_secs(60);

/// Watches the newest op of the log for the "on change" trigger.
#[derive(Debug, Default)]
pub(crate) struct ChangeWatch {
    seen: Option<i64>,
    first: Option<Instant>,
    last: Option<Instant>,
}

impl ChangeWatch {
    /// The newest op's `seq`, as seen at `now`. The first sight is a baseline, not a change.
    pub(crate) fn observe(&mut self, newest: i64, now: Instant) {
        match self.seen.replace(newest) {
            Some(before) if before != newest => {
                self.first.get_or_insert(now);
                self.last = Some(now);
            }
            _ => {}
        }
    }

    /// True once when a pass is due: [`QUIET`] since the last growth, or [`LONGEST`] since the
    /// first one that no pass has answered yet.
    pub(crate) fn due(&mut self, now: Instant) -> bool {
        let (Some(first), Some(last)) = (self.first, self.last) else {
            return false;
        };
        let due = now.duration_since(last) >= QUIET || now.duration_since(first) >= LONGEST;
        if due {
            self.first = None;
            self.last = None;
        }
        due
    }
}
