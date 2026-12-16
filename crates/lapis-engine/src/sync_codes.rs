//! The error codes of the sync API (`protocol/v1/lapis-sync.md` §5.4) that no lower crate's
//! error maps to by itself, and the `data` some of them carry.

use lapis_saves::SavesError;
use serde_json::{Value, json};

use crate::EngineError;
use crate::sync_transport::TransportError;

impl EngineError {
    /// No instance has that id.
    pub(crate) fn remote_not_found(remote_id: &str) -> Self {
        Self::new(
            "sync.remoteNotFound",
            format!("no sync instance {remote_id}"),
        )
    }

    /// Unknown, or already resolved.
    pub(crate) fn conflict_not_found(conflict_id: &str) -> Self {
        Self::new(
            "sync.conflictNotFound",
            format!("no open save conflict {conflict_id}"),
        )
    }

    /// A blob that no instance delivered. `retryable`: one answered that it may have it later.
    pub(crate) fn blob_missing(hash: &str, retryable: bool) -> Self {
        Self::new(
            "sync.blobMissing",
            format!("blob {hash} is not here and no sync instance delivered it"),
        )
        .with_data(Some(json!({ "retryable": retryable })))
    }

    pub(crate) fn invalid_batch(reason: impl ToString) -> Self {
        Self::new("sync.invalidBatch", reason)
    }

    pub(crate) fn invalid_device_name(reason: &str) -> Self {
        Self::new("sync.invalidDeviceName", reason)
    }

    /// A pass named by `sync_now` failed; `data.code` is the remote's code, unchanged.
    pub(crate) fn remote_failed(code: &str, message: &str) -> Self {
        let data = json!({ "code": code });
        Self::new("sync.remoteFailed", message).with_data(Some(data))
    }
}

impl From<TransportError> for EngineError {
    fn from(error: TransportError) -> Self {
        Self::remote_failed(&error.code, &error.message)
    }
}

/// What `sync.blobMissing` says about retrying: nothing is known here, so not.
pub(crate) fn saves_data(error: &SavesError) -> Option<Value> {
    matches!(error, SavesError::MissingBlob(_)).then(|| json!({ "retryable": false }))
}

#[cfg(test)]
#[path = "sync_codes_tests.rs"]
mod tests;
