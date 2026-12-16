//! The save-history ops (`saveNode`, `saveLabel`, `saveHead`) that a local save appends, all
//! inside the caller's transaction (`protocol/v1/lapis-sync.md` §3.6).

use std::collections::BTreeMap;

use lapis_domain::{OpChange, OpKind, SaveNodeValue, SyncOp, is_blob_hex, save_node_id};
use rusqlite::{OptionalExtension, Transaction, params};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::codec::{time_from_text, uuid_from_text};
use crate::op_clock::{device_in, is_own_device};
use crate::op_log::append_local_in;
use crate::{Result, StoreError};

/// What an op says about its entity: a value, or that it was deleted.
fn change_of(op: &SyncOp) -> Option<Value> {
    match op.tombstone {
        Some(true) => None,
        _ => op.value.clone(),
    }
}

/// The value of the newest op (by clock, then device) for `kind` and `entity`, local or
/// received. `Some(None)` is a tombstone; `None` is no op at all.
pub(crate) fn latest_value_in(
    tx: &Transaction<'_>,
    kind: OpKind,
    entity: &str,
) -> Result<Option<Option<Value>>> {
    let text: Option<String> = tx
        .query_row(
            "SELECT op FROM sync_ops WHERE kind = ?1 AND entity = ?2 AND field = ''
             ORDER BY hlc DESC, device_id DESC LIMIT 1",
            params![kind.as_str(), entity],
            |row| row.get(0),
        )
        .optional()?;
    match text {
        Some(text) => Ok(Some(change_of(&serde_json::from_str(&text)?))),
        None => Ok(None),
    }
}

/// The newest value of every entity of `kind`; `None` for a tombstoned one.
pub(crate) fn latest_by_entity_in(
    tx: &Transaction<'_>,
    kind: OpKind,
) -> Result<BTreeMap<String, Option<Value>>> {
    let mut latest = BTreeMap::new();
    let mut statement = tx.prepare(
        "SELECT entity, op FROM sync_ops WHERE kind = ?1 AND field = ''
         ORDER BY hlc, device_id",
    )?;
    let rows = statement.query_map([kind.as_str()], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    for row in rows {
        let (entity, text) = row?;
        latest.insert(entity, change_of(&serde_json::from_str(&text)?));
    }
    Ok(latest)
}

/// Appends `value` for `kind` and `entity` unless it is already the newest one.
pub(crate) fn append_if_new(
    tx: &Transaction<'_>,
    kind: OpKind,
    entity: &str,
    value: Value,
) -> Result<()> {
    if latest_value_in(tx, kind, entity)? != Some(Some(value.clone())) {
        append_local_in(tx, kind, entity, "", OpChange::Set(value))?;
    }
    Ok(())
}

/// The `saveLabel` value of a node; `null` takes the name away.
pub(crate) fn label_ops_in(
    tx: &Transaction<'_>,
    game_id: &str,
    save_id: &str,
    label: Option<&str>,
) -> Result<()> {
    let nodes: Vec<String> = tx
        .prepare(
            "SELECT DISTINCT node_id FROM save_lineage
             WHERE game_id = ?1 AND save_id = ?2 AND node_id IS NOT NULL",
        )?
        .query_map(params![game_id, save_id], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    for node in nodes {
        let value = json!({ "label": label });
        let unchanged = match latest_value_in(tx, OpKind::SaveLabel, &node)? {
            None => label.is_none(),
            Some(latest) => latest.as_ref() == Some(&value),
        };
        if !unchanged {
            append_local_in(tx, OpKind::SaveLabel, &node, "", OpChange::Set(value))?;
        }
    }
    Ok(())
}

struct Row {
    game_id: String,
    provider: String,
    parent: Option<String>,
    device: Option<String>,
    saved_at: String,
    size: Option<i64>,
    label: Option<String>,
    reason: Option<String>,
    node: Option<String>,
}

/// Gives the lineage row `seq` its node and appends what that adds to the op log: the
/// `saveNode` (once per node), its `saveLabel` and, when it is this device's newest row of the
/// game, the `saveHead`. Rows that are not this device's own local saves are left alone
/// (`None`); one that has a node already is not touched again.
pub(crate) fn node_in(tx: &Transaction<'_>, seq: i64, manifest: &str) -> Result<Option<String>> {
    if !is_blob_hex(manifest) {
        return Err(StoreError::InvalidBlob(manifest.to_owned()));
    }
    let row = tx
        .query_row(
            "SELECT game_id, provider, parent_save_id, device_id, saved_at, size_bytes,
                    label, reason, node_id
             FROM save_lineage WHERE seq = ?1",
            [seq],
            |row| {
                Ok(Row {
                    game_id: row.get(0)?,
                    provider: row.get(1)?,
                    parent: row.get(2)?,
                    device: row.get(3)?,
                    saved_at: row.get(4)?,
                    size: row.get(5)?,
                    label: row.get(6)?,
                    reason: row.get(7)?,
                    node: row.get(8)?,
                })
            },
        )
        .optional()?;
    let Some(row) = row else {
        return Err(StoreError::not_found("save", seq));
    };
    let Some(device) = row.device.clone() else {
        return Ok(None);
    };
    if row.provider != "local" || !is_own_device(tx, &device)? {
        return Ok(None);
    }
    if let Some(node) = row.node {
        return Ok(Some(node));
    }
    let game_id = uuid_from_text("save_lineage.game_id", &row.game_id)?;

    let parents: Vec<String> = match &row.parent {
        Some(parent) => tx
            .query_row(
                "SELECT node_id FROM save_lineage
                 WHERE game_id = ?1 AND save_id = ?2 AND node_id IS NOT NULL
                 ORDER BY recorded_at DESC, seq DESC LIMIT 1",
                params![row.game_id, parent],
                |row| row.get(0),
            )
            .optional()?
            .into_iter()
            .collect(),
        None => Vec::new(),
    };
    let node = save_node_id(&game_id, manifest, &parents);
    tx.execute(
        "UPDATE save_lineage SET node_id = ?2, manifest = ?3 WHERE seq = ?1",
        params![seq, node, manifest],
    )?;

    if latest_value_in(tx, OpKind::SaveNode, &node)?.is_none() {
        let value = node_value(tx, &row, game_id, &device, manifest, parents)?;
        let change = OpChange::Set(serde_json::to_value(value)?);
        append_local_in(tx, OpKind::SaveNode, &node, "", change)?;
    }
    if let Some(label) = &row.label {
        let value = json!({ "label": label });
        append_if_new(tx, OpKind::SaveLabel, &node, value)?;
    }
    let newest: Option<i64> = tx
        .query_row(
            "SELECT seq FROM save_lineage WHERE game_id = ?1 AND device_id IS ?2
             ORDER BY recorded_at DESC, seq DESC LIMIT 1",
            params![row.game_id, device],
            |row| row.get(0),
        )
        .optional()?;
    if newest == Some(seq) {
        let entity = format!("{}/{device}", row.game_id);
        append_if_new(tx, OpKind::SaveHead, &entity, json!({ "node": node }))?;
    }
    Ok(Some(node))
}

fn node_value(
    tx: &Transaction<'_>,
    row: &Row,
    game_id: Uuid,
    device: &str,
    manifest: &str,
    parents: Vec<String>,
) -> Result<SaveNodeValue> {
    let playtime: Option<i64> = tx
        .query_row(
            "SELECT seconds FROM playtime_totals WHERE game_id = ?1 AND device_id = ?2",
            params![row.game_id, device_in(tx)?],
            |row| row.get(0),
        )
        .optional()?;
    Ok(SaveNodeValue {
        game_id,
        parents,
        manifest: manifest.to_owned(),
        device_id: device.to_owned(),
        saved_at: time_from_text("save_lineage.saved_at", &row.saved_at)?,
        size_bytes: row.size.and_then(|s| u64::try_from(s).ok()),
        playtime_seconds: playtime.and_then(|s| u64::try_from(s).ok()).unwrap_or(0),
        reason: row.reason.clone(),
    })
}
