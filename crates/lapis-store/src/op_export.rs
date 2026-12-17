//! Exporting the op log as batches (`protocol/v1/lapis-sync.md` §5.1): everything newer than
//! what the other side holds, per device, so that each device's part is a prefix of its ops.

use std::collections::BTreeMap;

use lapis_domain::{ChangeBatch, MAX_BATCH_BYTES, MAX_BATCH_OPS, OP_SCHEMA, OpKind, VersionVector};
use rusqlite::params;
use serde_json::Value;
use uuid::Uuid;

use crate::{Result, Store, StoreError};

/// One op as stored: its clock text, device and verbatim JSON.
struct Row {
    hlc: String,
    device: String,
    text: String,
}

/// The kinds of the datasets that are not synced, as a quoted SQL list.
pub(crate) fn local_only_kinds() -> String {
    let kinds = OpKind::ALL.into_iter().filter(|k| !k.dataset().is_synced());
    let quoted: Vec<String> = kinds.map(|k| format!("'{}'", k.as_str())).collect();
    quoted.join(", ")
}

impl Store {
    /// Up to `limit` ops (at most [`MAX_BATCH_OPS`] and 4 MiB of JSON) newer than `since`,
    /// ordered by clock then device. Ops come out as stored, so unknown kinds, schemas and
    /// members survive. Ops pulled through any instance are exported too. Ops of the datasets
    /// that are not synced never are.
    pub fn export_changes(&self, since: &VersionVector, limit: u32) -> Result<ChangeBatch> {
        let limit = usize::try_from(limit)
            .unwrap_or(usize::MAX)
            .clamp(1, MAX_BATCH_OPS);
        let local_only = local_only_kinds();
        let query = format!(
            "SELECT hlc, op FROM sync_ops WHERE device_id = ?1 AND hlc > ?2
                 AND unvetted = 0 AND kind NOT IN ({local_only})
             ORDER BY hlc LIMIT ?3"
        );
        let (taken, more) = self.read(|tx| {
            let devices: Vec<String> = tx
                .prepare("SELECT DISTINCT device_id FROM sync_ops")?
                .query_map([], |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            let mut rows = Vec::new();
            for device in devices {
                let after = since.get(&device).map_or("", String::as_str);
                let found = tx
                    .prepare(&query)?
                    .query_map(params![device, after, limit as i64 + 1], |row| {
                        Ok(Row {
                            hlc: row.get(0)?,
                            device: device.clone(),
                            text: row.get(1)?,
                        })
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                rows.extend(found);
            }
            rows.sort_by(|a, b| (&a.hlc, &a.device).cmp(&(&b.hlc, &b.device)));
            let mut bytes = 0;
            let mut count = 0;
            for row in &rows {
                bytes += row.text.len();
                if count == limit || (count > 0 && bytes > MAX_BATCH_BYTES) {
                    break;
                }
                count += 1;
            }
            let more = count < rows.len();
            rows.truncate(count);
            Ok((rows, more))
        })?;

        let mut next: VersionVector = since.clone();
        let mut ops = Vec::with_capacity(taken.len());
        let mut newest: BTreeMap<&str, &str> = BTreeMap::new();
        for row in &taken {
            ops.push(serde_json::from_str::<Value>(&row.text).map_err(StoreError::from)?);
            newest.insert(&row.device, &row.hlc);
        }
        for (device, hlc) in newest {
            next.insert(device.to_owned(), hlc.to_owned());
        }
        Ok(ChangeBatch {
            batch_id: Uuid::new_v4(),
            schema: OP_SCHEMA,
            ops,
            next,
            more,
        })
    }
}

#[cfg(test)]
#[path = "op_export_tests.rs"]
mod tests;
