//! A `records.db` as 0.1.0-beta.11 left it (schema version 25), for the upgrade tests: rows
//! are inserted with the columns that release had, the way it wrote them.

use lapis_domain::{Hlc, OpChange, SyncOp, UserId, UserKeyRecord, base64url_encode};
use rusqlite::{Connection, params};
use serde_json::{Value, json};

use crate::Store;
use crate::migrations::MIGRATIONS;
use crate::migrations_v17::apply;
use crate::test_support::remote_op;

pub(crate) struct Beta11 {
    dir: tempfile::TempDir,
    conn: Connection,
}

impl Beta11 {
    pub(crate) fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = Connection::open(dir.path().join("records.db")).unwrap();
        apply(&mut conn, &MIGRATIONS[..25]).unwrap();
        Self { dir, conn }
    }

    /// An instance with a pull cursor, opted in to the private datasets or not.
    pub(crate) fn remote(&self, id: &str, sync_private: bool) -> &Self {
        self.conn
            .execute(
                "INSERT INTO sync_remotes (remote_id, extension_id, name, datasets, config,
                     created_at, updated_at, sync_private)
                 VALUES (?1, 'Vault', ?1, '[]', '{}', '2026-01-01T00:00:00Z',
                     '2026-01-01T00:00:00Z', ?2)",
                params![id, sync_private],
            )
            .unwrap();
        self.state(id)
    }

    /// The pull cursor of an instance.
    pub(crate) fn state(&self, id: &str) -> &Self {
        self.conn
            .execute(
                "INSERT OR IGNORE INTO sync_remote_state (remote_id, cursor) VALUES (?1, 'c')",
                [id],
            )
            .unwrap();
        self
    }

    /// One op row: `from_remote` and `remote` as beta.11 recorded where it came from.
    pub(crate) fn row(&self, op: &Value, from_remote: bool, remote: Option<&str>) -> &Self {
        let op: SyncOp = serde_json::from_value(op.clone()).unwrap();
        self.conn
            .execute(
                "INSERT INTO sync_ops (op_id, hlc, device_id, kind, entity, field, schema, op,
                     from_remote, applied, remote_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 1, ?10)",
                params![
                    op.op_id,
                    op.hlc.to_string(),
                    op.device_id,
                    op.kind,
                    op.entity,
                    op.field,
                    op.schema,
                    serde_json::to_string(&op).unwrap(),
                    from_remote,
                    remote,
                ],
            )
            .unwrap();
        self
    }

    /// The database migrated no further than schema `version`.
    pub(crate) fn upgrade_to(self, version: usize) -> (tempfile::TempDir, Connection) {
        let Self { dir, mut conn } = self;
        apply(&mut conn, &MIGRATIONS[..version]).unwrap();
        (dir, conn)
    }

    /// Opens the database with this build, which migrates it.
    pub(crate) fn upgrade(self) -> (tempfile::TempDir, Store) {
        let Self { dir, conn } = self;
        drop(conn);
        let store = Store::open(dir.path().join("records.db")).unwrap();
        (dir, store)
    }
}

/// The `userKey` op of the key `[seed; 32]`, as it travels.
pub(crate) fn user_key_op(seed: u8) -> Value {
    let key = [seed; 32];
    let record = UserKeyRecord {
        user_id: UserId::from_public_key(&key),
        public_key: base64url_encode(&key),
        created_at_ms: 0,
    };
    let entity = record.user_id.to_string();
    let change = OpChange::Set(json!(record));
    let at = Hlc::new(u64::from(seed), 0);
    remote_op("intruder", at, "userKey", &entity, "", change)
}

/// A `deviceCertificate` op nothing verifies, as it travels.
pub(crate) fn certificate_op(seed: u8) -> Value {
    let change = OpChange::Set(json!({}));
    let at = Hlc::new(u64::from(seed), 1);
    remote_op("intruder", at, "deviceCertificate", "u/d", "", change)
}

/// Whether the stored op of `op` is marked unvetted.
pub(crate) fn unvetted(conn: &Connection, op: &Value) -> bool {
    conn.query_row(
        "SELECT unvetted FROM sync_ops WHERE op_id = ?1",
        [op["opId"].as_str().unwrap()],
        |row| row.get(0),
    )
    .unwrap()
}
