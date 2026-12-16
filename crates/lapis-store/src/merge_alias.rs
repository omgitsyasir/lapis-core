//! Two records for one game (`protocol/v1/lapis-sync.md` §3.7). Records merge on provider ids
//! only; the smaller id survives and the other gets an `alias` op. Rows keep their own game
//! id: this only decides and stores what follows what.

use std::collections::{BTreeMap, BTreeSet};

use lapis_domain::{CanonicalId, OpChange, OpKind};
use rusqlite::{OptionalExtension, Transaction, params};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::codec::uuid_from_text;
use crate::merge_lww::{Order, candidates_in};
use crate::merge_report::MergeReport;
use crate::op_log::append_local_in;
use crate::{Result, Store, StoreError};

/// Namespaces a host makes up for itself: equal ids there mean nothing.
const HOST_MADE: &[&str] = &["local", "lapis-tree-v1"];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AliasValue {
    into: Option<Uuid>,
    apart_from: Option<Uuid>,
}

/// What `entity` follows, and every record it was split apart from.
fn state_of(tx: &Transaction<'_>, entity: &str) -> Result<(Option<Uuid>, BTreeSet<Uuid>)> {
    let candidates = candidates_in(tx, OpKind::Alias, entity)?;
    let mut apart = BTreeSet::new();
    let mut newest: Option<(&Order, Option<Uuid>)> = None;
    for candidate in &candidates {
        let Some(value) = candidate.value() else {
            continue;
        };
        let value: AliasValue = serde_json::from_value(value.clone())?;
        apart.extend(value.apart_from);
        if newest.is_none_or(|(order, _)| &candidate.order > order) {
            newest = Some((&candidate.order, value.into));
        }
    }
    let into = newest
        .and_then(|(_, into)| into)
        .filter(|into| !apart.contains(into));
    Ok((into, apart))
}

/// Writes `game_aliases` for each of `entities` from its ops, reporting what changed.
pub(crate) fn materialize_aliases_in(
    tx: &Transaction<'_>,
    entities: impl IntoIterator<Item = Uuid>,
    report: &mut MergeReport,
) -> Result<()> {
    for alias in entities {
        let key = alias.to_string();
        let (into, _) = state_of(tx, &key)?;
        let before: Option<String> = tx
            .query_row(
                "SELECT into_id FROM game_aliases WHERE alias_id = ?1",
                [&key],
                |row| row.get(0),
            )
            .optional()?;
        let after = into.map(|into| into.to_string());
        if before == after {
            continue;
        }
        match &after {
            Some(into) => tx.execute(
                "INSERT INTO game_aliases (alias_id, into_id) VALUES (?1, ?2)
                 ON CONFLICT(alias_id) DO UPDATE SET into_id = excluded.into_id",
                params![key, into],
            )?,
            None => tx.execute("DELETE FROM game_aliases WHERE alias_id = ?1", [&key])?,
        };
        report.aliased.push((alias, into));
    }
    Ok(())
}

/// Looks for other records of the game `id` is a record of, and aliases the larger ids to the
/// smallest.
pub(crate) fn detect_in(tx: &Transaction<'_>, id: Uuid, report: &mut MergeReport) -> Result<()> {
    let canonical: Option<String> = tx
        .query_row(
            "SELECT canonical_id FROM game_records WHERE id = ?1",
            [id.to_string()],
            |row| row.get(0),
        )
        .optional()?;
    let Some(canonical) = canonical else {
        return Ok(());
    };
    match CanonicalId::parse(&canonical) {
        Ok(parsed) if !HOST_MADE.contains(&parsed.namespace()) => {}
        _ => return Ok(()),
    }
    let mut group: Vec<String> = tx
        .prepare("SELECT id FROM game_records WHERE canonical_id = ?1 COLLATE NOCASE ORDER BY id")?
        .query_map([&canonical], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    group.sort();
    let Some((survivor, others)) = group.split_first() else {
        return Ok(());
    };
    let survivor_id = uuid_from_text("game_records.id", survivor)?;
    let (_, survivor_apart) = state_of(tx, survivor)?;
    let mut changed = Vec::new();
    for other in others {
        let other_id = uuid_from_text("game_records.id", other)?;
        let (into, apart) = state_of(tx, other)?;
        let split = apart.contains(&survivor_id) || survivor_apart.contains(&other_id);
        if split || into == Some(survivor_id) {
            continue;
        }
        let value = json!({ "into": survivor });
        append_local_in(tx, OpKind::Alias, other, "", OpChange::Set(value))?;
        changed.push(other_id);
    }
    materialize_aliases_in(tx, changed, report)
}

impl Store {
    /// The records that follow another one, by alias id. Rows keep their own game id.
    pub fn aliases(&self) -> Result<BTreeMap<Uuid, Uuid>> {
        self.read(|tx| {
            let mut statement = tx.prepare("SELECT alias_id, into_id FROM game_aliases")?;
            let rows = statement.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
            let mut found = BTreeMap::new();
            for row in rows {
                let (alias, into) = row?;
                found.insert(
                    uuid_from_text("game_aliases.alias_id", &alias)?,
                    uuid_from_text("game_aliases.into_id", &into)?,
                );
            }
            Ok(found)
        })
    }

    /// Undoes an alias on every device: the pair is never merged again. Returns the record
    /// that `alias_id` followed. `NotFound` when it follows none.
    pub fn split_alias(&self, alias_id: Uuid) -> Result<Uuid> {
        self.write(|tx| {
            let key = alias_id.to_string();
            let into: Option<String> = tx
                .query_row(
                    "SELECT into_id FROM game_aliases WHERE alias_id = ?1",
                    [&key],
                    |row| row.get(0),
                )
                .optional()?;
            let into = into.ok_or_else(|| StoreError::not_found("alias", alias_id))?;
            let survivor = uuid_from_text("game_aliases.into_id", &into)?;
            let value = json!({ "into": null, "apartFrom": survivor });
            append_local_in(tx, OpKind::Alias, &key, "", OpChange::Set(value))?;
            materialize_aliases_in(tx, [alias_id], &mut MergeReport::default())?;
            Ok(survivor)
        })
    }
}
