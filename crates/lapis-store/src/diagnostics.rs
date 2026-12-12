//! The `diagnostics` table: the newest entries of the engine's log.

use chrono::{DateTime, Utc};
use lapis_domain::{Diagnostic, DiagnosticFilter, DiagnosticLevel, NewDiagnostic};
use rusqlite::{Row, params};
use uuid::Uuid;

use crate::codec::{
    enum_from_text, enum_to_text, from_sql_int, time_from_text, time_to_text, uuid_from_text,
};
use crate::{Result, Store, StoreError};

/// The most entries kept, and the most one read returns.
const KEPT: u32 = 2000;

impl Store {
    /// Writes an entry and drops the oldest beyond the 2000 kept.
    pub fn append_diagnostic(
        &self,
        run_id: Uuid,
        time: DateTime<Utc>,
        entry: NewDiagnostic,
    ) -> Result<Diagnostic> {
        let source = enum_to_text("diagnostics.source", &entry.source)?;
        let seq = self.write(|tx| {
            tx.execute(
                "INSERT INTO diagnostics (run_id, time, level, source, code, message, game)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    run_id.to_string(),
                    time_to_text(time),
                    level_number(entry.level),
                    source,
                    entry.code,
                    entry.message,
                    entry.game.map(|id| id.to_string()),
                ],
            )?;
            let seq = tx.last_insert_rowid();
            tx.execute(
                "DELETE FROM diagnostics WHERE seq <= ?1",
                [seq - i64::from(KEPT)],
            )?;
            Ok(seq)
        })?;
        Ok(Diagnostic {
            id: from_sql_int("diagnostics.seq", seq)?,
            run_id,
            time,
            level: entry.level,
            source: entry.source,
            code: entry.code,
            message: entry.message,
            game: entry.game,
        })
    }

    /// The entries `filter` picks, newest first.
    pub fn diagnostics(&self, filter: &DiagnosticFilter) -> Result<Vec<Diagnostic>> {
        let source = filter
            .source
            .map(|s| enum_to_text("diagnostics.source", &s))
            .transpose()?;
        let limit = filter.limit.unwrap_or(KEPT).min(KEPT);
        self.read(|tx| {
            tx.prepare(
                "SELECT * FROM diagnostics
                 WHERE (?1 IS NULL OR run_id = ?1) AND (?2 IS NULL OR game = ?2)
                       AND (?3 IS NULL OR level >= ?3) AND (?4 IS NULL OR source = ?4)
                 ORDER BY seq DESC LIMIT ?5",
            )?
            .query_and_then(
                params![
                    filter.run_id.map(|id| id.to_string()),
                    filter.game.map(|id| id.to_string()),
                    filter.min_level.map(level_number),
                    source,
                    limit
                ],
                read_entry,
            )?
            .collect()
        })
    }
}

/// Levels are numbers so that they compare.
fn level_number(level: DiagnosticLevel) -> u8 {
    match level {
        DiagnosticLevel::Info => 0,
        DiagnosticLevel::Warning => 1,
        DiagnosticLevel::Error => 2,
    }
}

fn read_entry(row: &Row<'_>) -> Result<Diagnostic> {
    let level = match row.get::<_, i64>("level")? {
        0 => DiagnosticLevel::Info,
        1 => DiagnosticLevel::Warning,
        2 => DiagnosticLevel::Error,
        other => return Err(StoreError::corrupt("diagnostics.level", other)),
    };
    let run_id: String = row.get("run_id")?;
    let time: String = row.get("time")?;
    let source: String = row.get("source")?;
    Ok(Diagnostic {
        id: from_sql_int("diagnostics.seq", row.get("seq")?)?,
        run_id: uuid_from_text("diagnostics.run_id", &run_id)?,
        time: time_from_text("diagnostics.time", &time)?,
        level,
        source: enum_from_text("diagnostics.source", &source)?,
        code: row.get("code")?,
        message: row.get("message")?,
        game: row
            .get::<_, Option<String>>("game")?
            .map(|id| uuid_from_text("diagnostics.game", &id))
            .transpose()?,
    })
}

#[cfg(test)]
mod tests {
    use lapis_domain::DiagnosticSource;

    use super::*;
    use crate::test_support::at;

    fn entry(level: DiagnosticLevel, game: Option<Uuid>) -> NewDiagnostic {
        NewDiagnostic {
            level,
            source: DiagnosticSource::Launch,
            code: "c".to_owned(),
            message: "m".to_owned(),
            game,
        }
    }

    #[test]
    fn filters_pick_entries_newest_first() {
        let store = Store::open_in_memory().unwrap();
        let (run, game) = (Uuid::new_v4(), Uuid::new_v4());
        let first = entry(DiagnosticLevel::Info, None);
        let first = store.append_diagnostic(run, at(1), first).unwrap();
        let error = entry(DiagnosticLevel::Error, Some(game));
        let error = store
            .append_diagnostic(Uuid::new_v4(), at(2), error)
            .unwrap();

        let read = |filter| store.diagnostics(&filter).unwrap();
        let all = DiagnosticFilter::default();
        assert_eq!(read(all.clone()), [error.clone(), first.clone()]);
        let by_run = DiagnosticFilter {
            run_id: Some(run),
            ..all.clone()
        };
        assert_eq!(read(by_run), std::slice::from_ref(&first));
        for filter in [
            DiagnosticFilter {
                game: Some(game),
                ..all.clone()
            },
            DiagnosticFilter {
                min_level: Some(DiagnosticLevel::Warning),
                ..all.clone()
            },
            DiagnosticFilter {
                limit: Some(1),
                ..all.clone()
            },
        ] {
            assert_eq!(read(filter), std::slice::from_ref(&error));
        }
        let other = DiagnosticFilter {
            source: Some(DiagnosticSource::Engine),
            ..all
        };
        assert!(read(other).is_empty());
    }

    #[test]
    fn only_the_newest_2000_are_kept() {
        let store = Store::open_in_memory().unwrap();
        for _ in 0..2005 {
            let entry = entry(DiagnosticLevel::Info, None);
            store.append_diagnostic(Uuid::nil(), at(0), entry).unwrap();
        }
        let filter = DiagnosticFilter {
            limit: Some(u32::MAX),
            ..Default::default()
        };
        let kept = store.diagnostics(&filter).unwrap();
        assert_eq!(kept.len(), 2000);
        assert_eq!((kept[0].id, kept[1999].id), (2005, 6));
    }
}
