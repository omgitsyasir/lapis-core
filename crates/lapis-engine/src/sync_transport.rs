//! The plug point of sync passes: what an instance must do for one (`protocol/v1/lapis-sync.md`
//! §6.4). The engine runs the passes (§6.6); a transport only moves ops and blobs.
//!
//! P4-core-06's `Remote` adapter implements [`SyncTransport`] over a sidecar process, one
//! method for each of the sidecar's, and registers it with
//! [`SyncConductor::register`](crate::sync_conductor::SyncConductor::register). Tests register a
//! fake. Nothing here is public: a host never sees a transport.

use std::collections::BTreeSet;
use std::fmt;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;

use lapis_domain::Dataset;
use serde_json::Value;
use uuid::Uuid;

/// What a transport call returns while it works.
pub(crate) type TransportFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, TransportError>> + Send + 'a>>;

/// Told `(bytes_done, bytes_total)`; `bytes_total` is unknown to some remotes.
pub(crate) type ProgressFn = Arc<dyn Fn(u64, Option<u64>) + Send + Sync>;

/// How the instance is, as a pass starts (`Status.state` of §6.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TransportState {
    Ok,
    /// The pass runs although part of the remote is down.
    Degraded,
    Offline,
    AuthRequired,
    Locked,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TransportStatus {
    pub state: TransportState,
    /// A stable code (`remote.*`), kept unchanged.
    pub code: Option<String>,
}

impl TransportStatus {
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn ok() -> Self {
        Self {
            state: TransportState::Ok,
            code: None,
        }
    }
}

/// A page of ops pulled.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PulledPage {
    /// Op JSON as stored by the remote, in any order.
    pub ops: Vec<Value>,
    /// Opaque; stored and passed back unchanged.
    pub cursor: String,
    pub more: bool,
}

/// A failed call. The code is the remote's (`remote.offline`, `remote.cursor-expired`, ...)
/// and is never rewritten.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub(crate) struct TransportError {
    pub code: String,
    pub message: String,
    pub retryable: bool,
}

/// The code a transport reports for a remote that can't be reached.
pub(crate) const OFFLINE: &str = "remote.offline";
/// The code of a remote that has no room for more blobs.
pub(crate) const QUOTA_EXCEEDED: &str = "remote.quota-exceeded";
/// The code of a blob over what the remote takes.
pub(crate) const TOO_LARGE: &str = "remote.too-large";
/// The code of a blob the remote does not hold.
pub(crate) const BLOB_NOT_FOUND: &str = "remote.blob-not-found";
/// The code of a blob a remote may deliver later.
pub(crate) const BLOB_UNAVAILABLE: &str = "remote.blob-unavailable";

/// One sync instance. Calls may run concurrently with calls of other instances, never with
/// another pass of this one.
pub(crate) trait SyncTransport: Send + Sync + fmt::Debug {
    /// Names the instance in the store, in events and in reports.
    fn remote_id(&self) -> &str;

    /// What hosts are shown for it, such as in IPC notifications.
    fn name(&self) -> &str;

    /// What the instance carries.
    fn datasets(&self) -> Vec<Dataset>;

    fn status(&self) -> TransportFuture<'_, TransportStatus>;

    /// Ops written since `cursor` (`None`: from the beginning), at most `limit`.
    fn pull(&self, cursor: Option<String>, limit: u32) -> TransportFuture<'_, PulledPage>;

    /// Idempotent by `batch_id`; the engine re-sends an id only with the same ops.
    fn push(&self, batch_id: Uuid, ops: Vec<Value>) -> TransportFuture<'_, ()>;

    /// Which of `hashes` (at most 1000) the instance holds.
    fn has_blobs(&self, hashes: Vec<String>) -> TransportFuture<'_, BTreeSet<String>>;

    /// Stores the blob at `path` (hashing to `hash`); a blob already there is success. The
    /// file must not be changed.
    fn put_blob(&self, hash: String, size: u64, path: PathBuf) -> TransportFuture<'_, ()>;

    /// Writes the blob to `dest`, which does not exist yet. The engine verifies the hash and
    /// deletes `dest` after a failure; `dest` is under `<data_dir>/blobs/.incoming/`.
    fn get_blob(
        &self,
        hash: String,
        dest: PathBuf,
        progress: ProgressFn,
    ) -> TransportFuture<'_, ()>;
}
