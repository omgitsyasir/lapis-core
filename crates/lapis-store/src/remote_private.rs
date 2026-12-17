//! Making up for what an instance missed while it did not carry the private datasets
//! (`protocol/v1/lapis-sync.md` §6.8): pulls refused their ops and pushes went past them.

use rusqlite::Transaction;

use crate::remote_state::{forget_cursor_in, restart_push_in, touch};
use crate::{Result, Store};

/// Forgets that anything was missed: the caller restarts both positions.
pub(crate) fn clear_private_skipped_in(tx: &Transaction<'_>, id: &str) -> Result<()> {
    touch(tx, id)?;
    tx.execute(
        "UPDATE sync_remote_state SET private_skipped = 0 WHERE remote_id = ?1",
        [id],
    )?;
    Ok(())
}

impl Store {
    /// Notes that a pass is about to move the cursor or the push position of `id` while it
    /// carries no private datasets.
    pub fn note_private_skipped(&self, id: &str) -> Result<()> {
        self.write(|tx| {
            touch(tx, id)?;
            tx.execute(
                "UPDATE sync_remote_state SET private_skipped = 1
                 WHERE remote_id = ?1 AND private_skipped = 0",
                [id],
            )?;
            Ok(())
        })
    }

    /// For an instance that carries the private datasets now. When
    /// [`note_private_skipped`](Self::note_private_skipped) was called for it since the last
    /// time: forgets the pull cursor, restarts the push and returns true.
    pub fn restart_for_private(&self, id: &str) -> Result<bool> {
        self.write(|tx| {
            touch(tx, id)?;
            let skipped: bool = tx.query_row(
                "SELECT private_skipped FROM sync_remote_state WHERE remote_id = ?1",
                [id],
                |row| row.get(0),
            )?;
            if skipped {
                clear_private_skipped_in(tx, id)?;
                forget_cursor_in(tx, id)?;
                restart_push_in(tx, id)?;
            }
            Ok(skipped)
        })
    }
}
