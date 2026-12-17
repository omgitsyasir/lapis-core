//! Where each sync instance stands: how far this device has pushed to it, the cursor it
//! pulled up to, and how its last pass went (`protocol/v1/lapis-sync.md` §5).

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Utc};
use lapis_domain::{Dataset, OpKind};
use rusqlite::{OptionalExtension, Transaction, params};
use uuid::Uuid;

use crate::codec::{time_from_text, time_to_text};
use crate::merge_classify::game_of;
use crate::op_log::LoggedOp;
use crate::{Result, Store, StoreError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteState {
    pub remote_id: String,
    /// Ops with a `seq` up to this one were pushed.
    pub pushed_seq: i64,
    /// Incremented each time the push restarts; `advance_pushed` must name the one it read.
    pub push_generation: i64,
    pub cursor: Option<String>,
    pub last_ok_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
}

/// Ops waiting to be pushed to at least one instance.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PendingOps {
    pub total: u32,
    pub by_game: BTreeMap<Uuid, u32>,
}

/// SQL selecting the kinds of `datasets`, and every kind this build does not know (those are
/// passed on, §9). Kind names are fixed words, so they are inlined.
fn kind_filter(datasets: &[Dataset]) -> String {
    let quote = |kinds: Vec<&str>| {
        kinds
            .into_iter()
            .map(|k| format!("'{k}'"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let wanted: BTreeSet<&str> = datasets
        .iter()
        .flat_map(|d| d.kinds())
        .map(|k| k.as_str())
        .collect();
    let known: Vec<&str> = OpKind::ALL.iter().map(|k| k.as_str()).collect();
    let mut clause = format!("kind NOT IN ({})", quote(known));
    if !wanted.is_empty() {
        clause.push_str(&format!(
            " OR kind IN ({})",
            quote(wanted.into_iter().collect())
        ));
    }
    format!("({clause})")
}

fn state_in(tx: &Transaction<'_>, id: &str) -> Result<RemoteState> {
    let found = tx
        .query_row(
            "SELECT pushed_seq, cursor, last_ok_at, last_error, push_generation FROM sync_remote_state
             WHERE remote_id = ?1",
            [id],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, Option<String>>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, i64>(4)?,
                ))
            },
        )
        .optional()?;
    let Some((pushed_seq, cursor, ok, last_error, push_generation)) = found else {
        return Ok(RemoteState {
            remote_id: id.to_owned(),
            pushed_seq: 0,
            push_generation: 0,
            cursor: None,
            last_ok_at: None,
            last_error: None,
        });
    };
    Ok(RemoteState {
        remote_id: id.to_owned(),
        pushed_seq,
        push_generation,
        cursor,
        last_ok_at: ok
            .map(|t| time_from_text("sync_remote_state.last_ok_at", &t))
            .transpose()?,
        last_error,
    })
}

pub(crate) fn touch(tx: &Transaction<'_>, id: &str) -> Result<()> {
    tx.execute(
        "INSERT OR IGNORE INTO sync_remote_state (remote_id) VALUES (?1)",
        [id],
    )?;
    Ok(())
}

/// Sets the push position of `id` back to 0 and starts a new generation, so every op of what
/// it carries is sent again and a pass that began earlier can't move the position.
pub(crate) fn restart_push_in(tx: &Transaction<'_>, id: &str) -> Result<()> {
    touch(tx, id)?;
    tx.execute(
        "UPDATE sync_remote_state SET pushed_seq = 0, push_generation = push_generation + 1
         WHERE remote_id = ?1",
        [id],
    )?;
    Ok(())
}

/// Forgets how far the pull got, so the next pass pulls from the start what was refused
/// before. Only with [`restart_push_in`] in the same transaction: its new generation is what
/// keeps a pass that began earlier from moving the cursor again.
pub(crate) fn forget_cursor_in(tx: &Transaction<'_>, id: &str) -> Result<()> {
    touch(tx, id)?;
    tx.execute(
        "UPDATE sync_remote_state SET cursor = NULL WHERE remote_id = ?1",
        [id],
    )?;
    Ok(())
}

/// Unpushed ops for `id` as `(seq, op text)`, oldest first. An unvetted `userKey` record is
/// never passed on.
pub(crate) fn pending_rows(
    tx: &Transaction<'_>,
    id: &str,
    datasets: &[Dataset],
    limit: i64,
) -> Result<Vec<(i64, String, bool, bool)>> {
    let pushed = state_in(tx, id)?.pushed_seq;
    let sql = format!(
        "SELECT seq, op, from_remote, applied FROM sync_ops
         WHERE seq > ?1 AND remote_id IS NOT ?2 AND unvetted = 0 AND {} ORDER BY seq LIMIT ?3",
        kind_filter(datasets)
    );
    let rows = tx
        .prepare(&sql)?
        .query_map(params![pushed, id, limit], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

impl Store {
    /// The state of instance `id`; an untouched default when it has none yet.
    pub fn remote_state(&self, id: &str) -> Result<RemoteState> {
        self.read(|tx| state_in(tx, id))
    }

    /// Remembers how far the pull got.
    pub fn set_cursor(&self, id: &str, cursor: Option<&str>) -> Result<()> {
        self.write(|tx| {
            touch(tx, id)?;
            tx.execute(
                "UPDATE sync_remote_state SET cursor = ?2 WHERE remote_id = ?1",
                params![id, cursor],
            )?;
            Ok(())
        })
    }

    /// [`set_cursor`](Self::set_cursor) for a running pass: nothing changes, and `false`, once
    /// a restart came since the pass read `generation`.
    pub fn advance_cursor(&self, id: &str, cursor: &str, generation: i64) -> Result<bool> {
        self.write(|tx| {
            touch(tx, id)?;
            let moved = tx.execute(
                "UPDATE sync_remote_state SET cursor = ?2
                 WHERE remote_id = ?1 AND push_generation = ?3",
                params![id, cursor, generation],
            )?;
            Ok(moved > 0)
        })
    }

    /// Moves the push position forward; it never moves back, except by a restart. `generation`
    /// is the one the pass read at its start: after a restart it no longer matches and nothing
    /// changes, so the next pass pushes from the start. Returns whether the generation matched.
    pub fn advance_pushed(&self, id: &str, seq: i64, generation: i64) -> Result<bool> {
        self.write(|tx| {
            touch(tx, id)?;
            let moved = tx.execute(
                "UPDATE sync_remote_state SET pushed_seq = max(pushed_seq, ?2)
                 WHERE remote_id = ?1 AND push_generation = ?3",
                params![id, seq, generation],
            )?;
            Ok(moved > 0)
        })
    }

    /// Notes how a pass ended: on success the time and no error, else the error text.
    pub fn note_pass(
        &self,
        id: &str,
        ok: bool,
        at: DateTime<Utc>,
        error: Option<&str>,
    ) -> Result<()> {
        self.write(|tx| {
            touch(tx, id)?;
            if ok {
                tx.execute(
                    "UPDATE sync_remote_state SET last_ok_at = ?2, last_error = NULL
                     WHERE remote_id = ?1",
                    params![id, time_to_text(at)],
                )?;
            } else {
                tx.execute(
                    "UPDATE sync_remote_state SET last_error = ?2 WHERE remote_id = ?1",
                    params![id, error.unwrap_or("failed")],
                )?;
            }
            Ok(())
        })
    }

    /// Drops what is known of an instance that was removed.
    pub fn forget_remote_state(&self, id: &str) -> Result<()> {
        self.write(|tx| {
            tx.execute("DELETE FROM sync_remote_state WHERE remote_id = ?1", [id])?;
            Ok(())
        })
    }

    /// Up to `limit` ops that `id` has not been sent, oldest first: not ones that came
    /// through it, only those of `datasets` and of kinds this build doesn't know, and no
    /// unvetted `userKey` record.
    pub fn pending_for_remote(
        &self,
        id: &str,
        datasets: &[Dataset],
        limit: u32,
    ) -> Result<Vec<LoggedOp>> {
        self.read(|tx| {
            pending_rows(tx, id, datasets, i64::from(limit))?
                .into_iter()
                .map(|(seq, text, from_remote, applied)| {
                    Ok::<_, StoreError>(LoggedOp {
                        seq,
                        op: serde_json::from_str(&text)?,
                        from_remote,
                        applied,
                    })
                })
                .collect()
        })
    }

    /// How many ops wait for at least one of `remotes`, in all and per game.
    pub fn pending_by_game(&self, remotes: &[(String, Vec<Dataset>)]) -> Result<PendingOps> {
        self.read(|tx| {
            let mut seen = BTreeSet::new();
            let mut pending = PendingOps::default();
            for (id, datasets) in remotes {
                for (seq, text, _, _) in pending_rows(tx, id, datasets, i64::MAX)? {
                    if !seen.insert(seq) {
                        continue;
                    }
                    pending.total += 1;
                    let op: lapis_domain::SyncOp = serde_json::from_str(&text)?;
                    if let Some(game) = game_of(&op) {
                        *pending.by_game.entry(game).or_default() += 1;
                    }
                }
            }
            Ok(pending)
        })
    }
}

#[cfg(test)]
#[path = "remote_state_tests.rs"]
mod tests;
