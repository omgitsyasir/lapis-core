//! A request of a long-lived sidecar to the engine (Since 0.1.0-beta.10), and its answers.
//! A request is answered exactly once; one dropped unanswered answers "method not found", so a
//! sidecar is never left waiting. Params are never logged.

use std::fmt;

use serde_json::Value;
use tokio::sync::mpsc;

use crate::daemon_wire::{METHOD_NOT_FOUND, error_line, failure_line, result_line};

/// How many requests may wait for the engine; the next one is answered `extension.rateLimited`.
pub(crate) const REQUESTS_QUEUE: usize = 64;
/// JSON-RPC's "invalid params".
const INVALID_PARAMS: i64 = -32602;
const NOT_FOUND_MESSAGE: &str = "method not found";

/// One request of the sidecar: answer it with [`answer`](Self::answer), [`fail`](Self::fail),
/// [`invalid_params`](Self::invalid_params) or [`not_found`](Self::not_found).
pub struct SidecarRequest {
    id: Value,
    /// The method the sidecar called.
    pub method: String,
    /// Its params; `null` when absent.
    pub params: Value,
    writer: Option<mpsc::Sender<Vec<u8>>>,
}

impl fmt::Debug for SidecarRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The params may hold a game's data and are never shown.
        f.debug_struct("SidecarRequest")
            .field("method", &self.method)
            .finish_non_exhaustive()
    }
}

impl SidecarRequest {
    pub(crate) fn new(
        id: Value,
        method: String,
        params: Value,
        writer: mpsc::Sender<Vec<u8>>,
    ) -> Self {
        Self {
            id,
            method,
            params,
            writer: Some(writer),
        }
    }

    /// Answers with `result`, echoing the request's own id.
    pub fn answer(self, result: Value) {
        let line = result_line(&self.id, &result);
        self.finish(line);
    }

    /// Answers with a failure: JSON-RPC -32000 whose `data.code` is `code` and whose other
    /// `data` members are those of `data` (an object), if any.
    pub fn fail(self, code: &str, message: &str, data: Option<Value>) {
        let line = failure_line(&self.id, code, message, data);
        self.finish(line);
    }

    /// Answers -32602: the params are missing or of the wrong type.
    pub fn invalid_params(self, message: &str) {
        let line = error_line(&self.id, INVALID_PARAMS, message);
        self.finish(line);
    }

    /// Answers -32601 "method not found", the way beta.9 answered every request.
    pub fn not_found(self) {
        let line = error_line(&self.id, METHOD_NOT_FOUND, NOT_FOUND_MESSAGE);
        self.finish(line);
    }

    fn finish(mut self, line: Vec<u8>) {
        if let Some(writer) = self.writer.take() {
            // A full queue means the sidecar is not reading; a closed one that it is gone.
            let _ = writer.try_send(line);
        }
    }
}

impl Drop for SidecarRequest {
    fn drop(&mut self) {
        if let Some(writer) = self.writer.take() {
            let line = error_line(&self.id, METHOD_NOT_FOUND, NOT_FOUND_MESSAGE);
            let _ = writer.try_send(line);
        }
    }
}

/// Queues `request` for the engine. A full queue answers `extension.rateLimited` at once; a
/// queue nobody reads any more drops the request, which answers "method not found".
pub(crate) fn offer(queue: &mpsc::Sender<SidecarRequest>, request: SidecarRequest) {
    if let Err(mpsc::error::TrySendError::Full(request)) = queue.try_send(request) {
        request.fail(
            "extension.rateLimited",
            "too many requests are waiting",
            None,
        );
    }
}

#[cfg(test)]
#[path = "daemon_request_tests.rs"]
mod tests;
