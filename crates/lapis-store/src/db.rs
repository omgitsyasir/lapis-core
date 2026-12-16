use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use rusqlite::{Connection, Transaction, TransactionBehavior};

use crate::device::device_id_in;
use crate::{Result, migrations, op_backfill};

const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// One connection to `records.db`, shareable between threads.
#[derive(Debug)]
pub struct Store {
    conn: Mutex<Connection>,
}

impl Store {
    /// Opens (creating if needed) and migrates the database at `path`, in WAL mode.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Self::open_as(path, None)
    }

    /// Like [`open`](Self::open), writing ops as `device_id` when given (else as the stored
    /// `engine.deviceId`).
    pub fn open_as(path: impl AsRef<Path>, device_id: Option<&str>) -> Result<Self> {
        Self::setup(Connection::open(path)?, device_id)
    }

    /// A private, migrated database that lives as long as the value.
    pub fn open_in_memory() -> Result<Self> {
        Self::open_in_memory_as(None)
    }

    pub fn open_in_memory_as(device_id: Option<&str>) -> Result<Self> {
        Self::setup(Connection::open_in_memory()?, device_id)
    }

    fn setup(mut conn: Connection, device_id: Option<&str>) -> Result<Self> {
        conn.busy_timeout(BUSY_TIMEOUT)?;
        // In-memory databases answer "memory" and stay that way.
        conn.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        // Off while migrating (a table rebuild must not cascade); migrations check the keys.
        conn.pragma_update(None, "foreign_keys", false)?;
        migrations::migrate(&mut conn)?;
        conn.pragma_update(None, "foreign_keys", true)?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let device = match device_id {
            Some(id) => id.to_owned(),
            None => device_id_in(&tx)?,
        };
        tx.execute(
            "UPDATE sync_clock SET device_id = ?1 WHERE id = 1",
            [device],
        )?;
        op_backfill::run_if_pending(&tx)?;
        tx.commit()?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    /// Moves the write-ahead log into the database and empties it. While another
    /// connection is using the log, as much as can be is moved and that is not an error.
    pub fn checkpoint(&self) -> Result<()> {
        self.lock()
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
        Ok(())
    }

    /// Runs `work` on a consistent snapshot.
    pub(crate) fn read<T>(&self, work: impl FnOnce(&Transaction<'_>) -> Result<T>) -> Result<T> {
        self.run(TransactionBehavior::Deferred, work)
    }

    /// Runs `work` holding the write lock from the start, so a read-then-write can't race
    /// another writer. Any error rolls everything back.
    pub(crate) fn write<T>(&self, work: impl FnOnce(&Transaction<'_>) -> Result<T>) -> Result<T> {
        self.run(TransactionBehavior::Immediate, work)
    }

    fn run<T>(
        &self,
        behavior: TransactionBehavior,
        work: impl FnOnce(&Transaction<'_>) -> Result<T>,
    ) -> Result<T> {
        let mut conn = self.lock();
        let tx = conn.transaction_with_behavior(behavior)?;
        let value = work(&tx)?;
        tx.commit()?;
        Ok(value)
    }

    // A panic mid-transaction rolls it back on unwind, so a poisoned connection is still sound.
    pub(crate) fn lock(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
#[path = "db_tests.rs"]
mod tests;
