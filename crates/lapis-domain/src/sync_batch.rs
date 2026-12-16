//! A batch of ops as exported and applied (`protocol/v1/lapis-sync.md` §5.1).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::{MAX_BATCH_BYTES, MAX_BATCH_OPS, OP_SCHEMA, SyncOp};

/// The newest clock held per device, as text.
pub type VersionVector = BTreeMap<String, String>;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BatchError {
    #[error("the batch has schema {found}; this build reads {OP_SCHEMA}")]
    Schema { found: u32 },

    #[error("the batch has {count} ops; the limit is {MAX_BATCH_OPS}")]
    TooManyOps { count: usize },

    #[error("the batch is {bytes} bytes; the limit is {MAX_BATCH_BYTES}")]
    TooLarge { bytes: usize },

    #[error("op {index} is invalid: {reason}")]
    Op { index: usize, reason: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangeBatch {
    pub batch_id: Uuid,
    pub schema: u32,
    pub ops: Vec<Value>,
    pub next: VersionVector,
    pub more: bool,
}

impl ChangeBatch {
    /// Whether the batch is within the limits and every op is well formed.
    pub fn check(&self) -> Result<(), BatchError> {
        if self.schema != OP_SCHEMA {
            return Err(BatchError::Schema { found: self.schema });
        }
        if self.ops.len() > MAX_BATCH_OPS {
            return Err(BatchError::TooManyOps {
                count: self.ops.len(),
            });
        }
        let bytes: usize = self
            .ops
            .iter()
            .map(|op| serde_json::to_vec(op).map_or(usize::MAX, |b| b.len()))
            .fold(0, usize::saturating_add);
        if bytes > MAX_BATCH_BYTES {
            return Err(BatchError::TooLarge { bytes });
        }
        for (index, value) in self.ops.iter().enumerate() {
            let invalid = |reason: String| BatchError::Op { index, reason };
            let op: SyncOp = serde_json::from_value(value.clone())
                .map_err(|error| invalid(error.to_string()))?;
            op.check().map_err(|error| invalid(error.to_string()))?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "sync_batch_tests.rs"]
mod tests;
