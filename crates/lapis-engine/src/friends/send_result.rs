//! What became of a `friend.send`: the transports it was delivered to are reached, and a call
//! that failed is logged, at most once a minute. Neither the message nor whom it was for is
//! logged.

use std::sync::{Arc, Mutex, PoisonError};

use lapis_domain::{DiagnosticLevel, DiagnosticSource, TransportId};
use lapis_extensions::CallError;
use serde_json::Value;

use super::codes::TRANSPORT_FAILED;
use super::contact;
use super::transport::FriendSend;
use crate::engine::Inner;

const LOG_EVERY_MS: i64 = 60_000;
/// The longest code of a sidecar that is repeated.
const MAX_CODE: usize = 64;

/// When the last failure was logged, and how many were not since.
#[derive(Debug, Default)]
pub(super) struct Failures(Mutex<(Option<i64>, u32)>);

impl Failures {
    /// `Some` with the number left out when this failure is to be logged.
    pub(super) fn due(&self, now_ms: i64) -> Option<u32> {
        let held = self.0.lock();
        let mut held = held.unwrap_or_else(PoisonError::into_inner);
        if (held.0).is_some_and(|at| now_ms.saturating_sub(at) < LOG_EVERY_MS) {
            held.1 = held.1.saturating_add(1);
            return None;
        }
        let left = held.1;
        *held = (Some(now_ms), 0);
        Some(left)
    }
}

/// The sidecar's code, when it looks like one: anything else is not repeated.
fn code_of(error: &CallError) -> &str {
    let plain = |c: char| c.is_ascii_alphanumeric() || ".-_".contains(c);
    match error {
        CallError::NotRunning => "extension.notRunning",
        CallError::Timeout => "extension.callTimeout",
        CallError::Unsupported => "sidecar.unsupported",
        CallError::Failed(failure) => Some(failure.code.as_str())
            .filter(|code| code.len() <= MAX_CODE && code.chars().all(plain))
            .unwrap_or("sidecar.error"),
    }
}

/// The transports of `send` that `answer` says took the message.
fn delivered(send: &FriendSend, answer: &Value) -> Vec<TransportId> {
    let results = answer["results"].as_array().into_iter().flatten();
    results
        .filter(|result| result["state"] == "delivered")
        .filter_map(|result| serde_json::from_value(result["transport"].clone()).ok())
        .filter(|transport| send.transports.contains(transport))
        .collect()
}

/// Takes in the answer to the call that carried `send`.
pub(super) async fn take(inner: &Arc<Inner>, send: &FriendSend, answer: &Result<Value, CallError>) {
    match answer {
        Ok(answer) => {
            let reached = delivered(send, answer);
            if !reached.is_empty() {
                contact::delivered(inner, send.user_id.clone(), reached).await;
            }
        }
        Err(error) => {
            let now = inner.documents.now_ms();
            let Some(left) = inner.friends.failures.due(now) else {
                return;
            };
            let code = code_of(error);
            let message = format!("friend.send failed: {code} ({left} more not logged)");
            let (level, source) = (DiagnosticLevel::Warning, DiagnosticSource::Extension);
            let entry = crate::diagnostics::entry(level, source, TRANSPORT_FAILED, message, None);
            inner.log.record(vec![entry]).await;
        }
    }
}
