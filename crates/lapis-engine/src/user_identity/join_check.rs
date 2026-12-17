//! The rules of the join mailbox that need no keys: which requests are open, how many a device
//! may have, when two requests are told apart by their code, and what this device remembers of
//! the requests it answered (`protocol/v1/lapis-identity.md` §7).

use std::collections::HashMap;

use lapis_domain::{
    JoinRequestRecord, MAX_OPEN_PER_DEVICE, MAX_OPEN_TOTAL, is_request_id, join_code,
};
use lapis_store::IdentityOpRow;

/// How long a device remembers a request it saw expire, be used, be rejected or be cancelled.
const REMEMBER_MS: i64 = 24 * 60 * 60 * 1000;
/// The wrong codes that end a request: the second one cancels it.
const MISMATCHES_TO_CANCEL: u8 = 2;

/// What one device remembers of the requests it answered. It is in memory: a request ended in
/// the op log (a tombstone) stays ended for good, so a restart loses nothing that matters.
/// Time is the injected clock's, in Unix milliseconds.
#[derive(Debug, Default)]
pub(crate) struct JoinMemory {
    /// Wrong codes typed for a request, and when the last one was.
    mismatches: HashMap<String, (u8, i64)>,
    /// Requests seen ended, and when.
    ended: HashMap<String, i64>,
}

impl JoinMemory {
    fn prune(&mut self, now_ms: i64) {
        let fresh = |at: i64| now_ms - at < REMEMBER_MS;
        self.ended.retain(|_, at| fresh(*at));
        self.mismatches.retain(|_, (_, at)| fresh(*at));
    }

    /// Whether this device saw the request end in the last 24 hours.
    pub(crate) fn is_ended(&mut self, request_id: &str, now_ms: i64) -> bool {
        self.prune(now_ms);
        self.ended.contains_key(request_id)
    }

    /// Remembers that the request ended: expired, used, rejected or cancelled.
    pub(crate) fn end(&mut self, request_id: &str, now_ms: i64) {
        self.prune(now_ms);
        self.mismatches.remove(request_id);
        self.ended.insert(request_id.to_owned(), now_ms);
    }

    /// Counts a wrong code; true when it is the one that cancels the request.
    pub(crate) fn mismatch(&mut self, request_id: &str, now_ms: i64) -> bool {
        self.prune(now_ms);
        let entry = self.mismatches.entry(request_id.to_owned()).or_default();
        *entry = (entry.0.saturating_add(1), now_ms);
        entry.0 >= MISMATCHES_TO_CANCEL
    }
}

/// The record a request op holds: `None` for a tombstone, a value that is not a well-formed
/// record, or a record that is not the one its entity names.
pub(crate) fn parse_request(row: &IdentityOpRow) -> Option<JoinRequestRecord> {
    let record: JoinRequestRecord = serde_json::from_value(row.value.clone()?).ok()?;
    let fits = is_request_id(&row.entity) && record.request_id == row.entity;
    (fits && record.check().is_ok()).then_some(record)
}

/// Whether the request is past its end by the clock.
pub(crate) fn is_expired(record: &JoinRequestRecord, now_ms: i64) -> bool {
    now_ms >= record.expires_at_ms
}

/// The requests that are open: well formed, not expired and not granted, oldest first.
pub(crate) fn open_requests(
    requests: &[IdentityOpRow],
    grants: &[IdentityOpRow],
    now_ms: i64,
) -> Vec<JoinRequestRecord> {
    let granted = |id: &str| grants.iter().any(|g| g.entity == id);
    let mut open: Vec<JoinRequestRecord> = requests
        .iter()
        .filter_map(parse_request)
        .filter(|r| !is_expired(r, now_ms) && !granted(&r.request_id))
        .collect();
    open.sort_by(|a, b| (a.created_at_ms, &a.request_id).cmp(&(b.created_at_ms, &b.request_id)));
    open
}

/// The open requests that count: of each device the newest three, of all the newest ten. The
/// oldest extra ones are ignored, neither announced nor approvable. Oldest first.
pub(crate) fn visible(open: &[JoinRequestRecord]) -> Vec<JoinRequestRecord> {
    let mut per_device: HashMap<&str, usize> = HashMap::new();
    let mut kept: Vec<&JoinRequestRecord> = Vec::new();
    for record in open.iter().rev() {
        let count = per_device.entry(&record.device_id).or_default();
        if *count < MAX_OPEN_PER_DEVICE && kept.len() < MAX_OPEN_TOTAL {
            *count += 1;
            kept.push(record);
        }
    }
    kept.into_iter().rev().cloned().collect()
}

/// The open requests another device may approve: the visible ones that are not this device's.
pub(crate) fn approvable(open: &[JoinRequestRecord], own_device: &str) -> Vec<JoinRequestRecord> {
    let mut found = visible(open);
    found.retain(|r| r.device_id != own_device);
    found
}

/// Whether `device_id` may not open another request.
pub(crate) fn is_full(open: &[JoinRequestRecord], device_id: &str) -> bool {
    let mine = open.iter().filter(|r| r.device_id == device_id).count();
    mine >= MAX_OPEN_PER_DEVICE || open.len() >= MAX_OPEN_TOTAL
}

/// The code of a request: the one the joining device shows.
pub(crate) fn real_code(record: &JoinRequestRecord) -> String {
    let key = record.join_key_bytes().unwrap_or_default();
    join_code(&record.request_id, &key)
}

/// Whether another request of `open` has the same code as `request_id`'s, by `code_of`. Two
/// such requests are both refused: a typed code could not tell them apart.
pub(crate) fn shares_code(
    open: &[JoinRequestRecord],
    request_id: &str,
    code_of: &dyn Fn(&JoinRequestRecord) -> String,
) -> bool {
    let Some(this) = open.iter().find(|r| r.request_id == request_id) else {
        return false;
    };
    let code = code_of(this);
    open.iter()
        .filter(|r| r.request_id != request_id)
        .any(|r| code_of(r) == code)
}
