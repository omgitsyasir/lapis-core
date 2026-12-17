//! What keeps a replayed or repeated `hello` from doing anything
//! (`protocol/v1/lapis-identity.md` §16.3): a user's `hello` must be newer than the newest
//! taken from them, held here and, at most once in 10 minutes, in the field `helloAtMs`.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use lapis_domain::{FriendField, UserId};
use lapis_store::FriendFields;
use serde_json::Value;

/// How often a `hello` may change the record it was taken for.
const REFRESH_MS: i64 = 10 * 60 * 1000;
const MAX_SEEN: usize = 1024;
/// A clock set back further than this is followed, not outrun.
const AHEAD_MS: i64 = 60 * 1000;

#[derive(Debug, Default, Clone, Copy)]
struct Seen {
    newest_ms: i64,
    refreshed_at_ms: Option<i64>,
}

#[derive(Debug, Default)]
struct State {
    sent_ms: i64,
    seen: BTreeMap<UserId, Seen>,
}

#[derive(Debug, Default)]
pub(super) struct Hellos(Mutex<State>);

impl Hellos {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The `issuedAtMs` of the next `hello` sent: no two are alike, so that a receiver takes
    /// each of them.
    pub(super) fn stamp(&self, now_ms: i64) -> i64 {
        let mut state = self.state();
        let last = state.sent_ms;
        let outrun = last >= now_ms && last - now_ms < AHEAD_MS;
        state.sent_ms = if outrun { last + 1 } else { now_ms };
        state.sent_ms
    }

    /// The `issuedAtMs` of the newest `hello` of `user` that was taken, here or before.
    pub(super) fn newest(&self, user: &UserId, fields: &FriendFields) -> Option<i64> {
        let written = fields.get(&FriendField::HelloAtMs).and_then(Value::as_i64);
        written.max(self.state().seen.get(user).map(|seen| seen.newest_ms))
    }

    /// Whether another `hello` of `user` may change their record.
    pub(super) fn refresh_due(&self, user: &UserId, now_ms: i64) -> bool {
        let at = self.state().seen.get(user).and_then(|s| s.refreshed_at_ms);
        at.is_none_or(|at| now_ms.saturating_sub(at).saturating_abs() >= REFRESH_MS)
    }

    /// Remembers a `hello` of `user`, and when it changed the record.
    pub(super) fn took(&self, user: &UserId, issued_ms: i64, refreshed_at_ms: Option<i64>) {
        let mut state = self.state();
        if state.seen.len() >= MAX_SEEN && !state.seen.contains_key(user) {
            let oldest = state.seen.iter().min_by_key(|(_, seen)| seen.newest_ms);
            if let Some(oldest) = oldest.map(|(user, _)| user.clone()) {
                state.seen.remove(&oldest);
            }
        }
        let seen = state.seen.entry(user.clone()).or_default();
        seen.newest_ms = seen.newest_ms.max(issued_ms);
        seen.refreshed_at_ms = refreshed_at_ms.or(seen.refreshed_at_ms);
    }

    /// Starts afresh with `user`, when this user asks them or forgets them.
    pub(super) fn forget(&self, user: &UserId) {
        self.state().seen.remove(user);
    }
}
