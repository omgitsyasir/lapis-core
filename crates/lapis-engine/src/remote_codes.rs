//! The error and diagnostic codes of sync instances (`protocol/v1/lapis-sync.md` §5.4, §6.2)
//! that no lower crate's error maps to by itself, and the `data` some carry.

use lapis_extensions::DaemonReason;
use serde_json::json;

use crate::EngineError;

/// The extension's process is not running (or not yet).
pub(crate) const NOT_RUNNING: &str = "extension.notRunning";
/// The sidecar answered `initialize` with a protocol other than 1.
pub(crate) const PROTOCOL_MISMATCH: &str = "extension.protocolMismatch";
/// Five exits within ten minutes.
pub(crate) const CRASH_LOOP: &str = "extension.crashLoop";
/// A notification of a sidecar was dropped by the rate limit.
pub(crate) const NOTIFICATION_DROPPED: &str = "extension.notificationDropped";
/// A blob is over what a sync instance takes; it is not sent to it again.
pub(crate) const BLOB_TOO_LARGE: &str = "sync.blobTooLarge";
/// The extension is disabled, as an instance's status says it.
pub(crate) const DISABLED: &str = "extension.disabled";

impl EngineError {
    /// The extension is not a `Remote`, is disabled, or has all the instances it allows.
    pub(crate) fn not_a_remote(why: impl ToString) -> Self {
        Self::new("sync.notARemote", why)
    }

    /// A config, name or dataset list that was refused; `paths` are JSON pointers.
    pub(crate) fn invalid_remote_config(paths: Vec<String>, why: impl ToString) -> Self {
        Self::new("sync.invalidRemoteConfig", why).with_data(Some(json!({ "paths": paths })))
    }

    pub(crate) fn not_running(extension_id: &str) -> Self {
        Self::new(
            NOT_RUNNING,
            format!("extension {extension_id} is not running"),
        )
    }
}

/// The code a reason for a process not running stands for, when it has one.
pub(crate) fn reason_code(reason: &DaemonReason) -> Option<&'static str> {
    match reason {
        DaemonReason::ProtocolMismatch { .. } => Some(PROTOCOL_MISMATCH),
        DaemonReason::CrashLoop(_) => Some(CRASH_LOOP),
        _ => None,
    }
}

#[cfg(test)]
#[path = "remote_codes_tests.rs"]
mod tests;
