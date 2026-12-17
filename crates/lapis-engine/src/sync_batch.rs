//! How the ops of a push are written and cut into batches (`protocol/v1/lapis-sync.md` §6.4,
//! §6.8).

use lapis_domain::{MAX_BATCH_BYTES, MAX_BATCH_OPS, OpKind, SyncOp};
use lapis_store::LoggedOp;
use serde_json::Value;

/// The op as `pushOps` carries it. One of a private dataset says `private: true`, so that an
/// instance that is not encrypted can refuse it whatever the engine believes of it.
pub(crate) fn wire_op(op: &SyncOp) -> serde_json::Result<Value> {
    let mut value = serde_json::to_value(op)?;
    let private = OpKind::parse(&op.kind).is_some_and(|kind| kind.dataset().is_private());
    if private && let Some(map) = value.as_object_mut() {
        map.insert("private".to_owned(), Value::Bool(true));
    }
    Ok(value)
}

/// `ops` cut into batches within the op and byte limits, each with save nodes before save
/// heads (the order a receiver can apply them in).
pub(crate) fn batches(ops: Vec<LoggedOp>) -> Vec<Vec<LoggedOp>> {
    let mut out: Vec<Vec<LoggedOp>> = Vec::new();
    let mut bytes = 0;
    for op in ops {
        let size = wire_op(&op.op).map_or(0, |value| value.to_string().len());
        let full = out
            .last()
            .is_none_or(|batch| batch.len() >= MAX_BATCH_OPS || bytes + size > MAX_BATCH_BYTES);
        if full {
            out.push(Vec::new());
            bytes = 0;
        }
        bytes += size;
        if let Some(batch) = out.last_mut() {
            batch.push(op);
        }
    }
    for batch in &mut out {
        batch.sort_by_key(|op| u8::from(op.op.kind == OpKind::SaveHead.as_str()));
    }
    out
}
