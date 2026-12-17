//! Reading a `friend_documents` row (Since 0.1.0-beta.11): the columns, and the document they
//! make. The cache itself is in `document_cache`.

use lapis_domain::UserId;
use rusqlite::{OptionalExtension, Transaction, params};
use serde_json::Value;

use crate::Result;
use crate::document_cache::DocRow;

pub(crate) const SELECT: &str = "SELECT kind, version, issued_at_ms, received_at_ms, via_relay, doc, envelope \
                      FROM friend_documents";

type Raw = (String, String, i64, i64, bool, String, Option<String>);

pub(crate) fn read_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<RawRow> {
    let raw: Raw = (
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
        row.get(4)?,
        row.get(5)?,
        row.get(6)?,
    );
    Ok(RawRow(raw))
}

pub(crate) struct RawRow(Raw);

impl RawRow {
    pub(crate) fn into_doc(self) -> Result<DocRow> {
        let (kind, version, issued_at_ms, received_at_ms, via_relay, doc, envelope) = self.0;
        Ok(DocRow {
            kind,
            version,
            issued_at_ms,
            received_at_ms,
            via_relay,
            doc: serde_json::from_str(&doc)?,
            envelope,
        })
    }
}

pub(crate) fn document_in(
    tx: &Transaction<'_>,
    user_id: &UserId,
    kind: &str,
) -> Result<Option<DocRow>> {
    let raw = tx
        .query_row(
            &format!("{SELECT} WHERE user_id = ?1 AND kind = ?2"),
            params![user_id.as_str(), kind],
            read_row,
        )
        .optional()?;
    raw.map(RawRow::into_doc).transpose()
}

fn last_seen(doc: &Value) -> i64 {
    doc.get("lastSeenMs")
        .and_then(Value::as_i64)
        .unwrap_or(i64::MIN)
}

pub(crate) fn is_hint(doc: &Value) -> bool {
    doc.get("hint").and_then(Value::as_bool) == Some(true)
}

/// `row` with `lastSeenMs` of `seen`, when that is later than its own.
fn seen_no_earlier(mut row: DocRow, seen: &Value) -> DocRow {
    if last_seen(seen) > last_seen(&row.doc)
        && let Some(members) = row.doc.as_object_mut()
    {
        members.insert("lastSeenMs".to_owned(), Value::from(last_seen(seen)));
    }
    row
}

/// The row to keep when `new` arrives while `held` is cached, or `None` when `new` adds
/// nothing (D5, D12). A greater version wins. A last-seen hint only raises `lastSeenMs`: a
/// direct presence keeps everything else, its version and time of receipt included. A direct
/// presence always replaces a hint, keeping the later `lastSeenMs`.
pub(crate) fn merged(held: &DocRow, new: &DocRow) -> Option<DocRow> {
    if is_hint(&new.doc) {
        if last_seen(&new.doc) <= last_seen(&held.doc) {
            return None;
        }
        return Some(if is_hint(&held.doc) {
            new.clone()
        } else {
            seen_no_earlier(held.clone(), &new.doc)
        });
    }
    if is_hint(&held.doc) {
        return Some(seen_no_earlier(new.clone(), &held.doc));
    }
    (new.version > held.version).then(|| new.clone())
}
