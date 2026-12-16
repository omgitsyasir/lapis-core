//! What a pass has done so far, and why one stopped.

use std::collections::BTreeSet;
use std::fmt::Display;

use lapis_fs::FsError;
use lapis_store::StoreError;
use uuid::Uuid;

use crate::EngineError;
use crate::sync_transport::TransportError;

/// Why a pass stopped.
#[derive(Debug)]
pub(crate) struct PassFail {
    pub code: String,
    pub message: String,
    /// Whether trying again later may work.
    pub retryable: bool,
}

impl PassFail {
    pub(crate) fn internal(error: &dyn Display) -> Self {
        Self {
            code: "internal".to_owned(),
            message: error.to_string(),
            retryable: false,
        }
    }
}

impl From<TransportError> for PassFail {
    fn from(error: TransportError) -> Self {
        Self {
            code: error.code,
            message: error.message,
            retryable: error.retryable,
        }
    }
}

impl From<EngineError> for PassFail {
    fn from(error: EngineError) -> Self {
        Self {
            code: error.code.to_owned(),
            message: error.message,
            retryable: false,
        }
    }
}

impl From<StoreError> for PassFail {
    fn from(error: StoreError) -> Self {
        EngineError::from(error).into()
    }
}

impl From<FsError> for PassFail {
    fn from(error: FsError) -> Self {
        Self::internal(&error)
    }
}

/// What a pass has done so far.
#[derive(Debug, Default)]
pub(crate) struct PassWork {
    pub pulled: u32,
    pub pushed: u32,
    pub applied: u32,
    pub conflicts: Vec<String>,
    pub missing_blobs: u32,
    /// Games whose ops moved, either way.
    pub moved: BTreeSet<Uuid>,
    /// Of those, the games the merge of received ops has announced as changed already.
    pub announced: BTreeSet<Uuid>,
    /// The remote said its quota is used up: no more blobs go this pass.
    pub quota_hit: bool,
}
