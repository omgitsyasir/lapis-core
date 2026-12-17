use rusqlite::Connection;

use crate::Store;
use crate::migrations::MIGRATIONS;
use crate::migrations_v17::apply;

fn count(store: &Store, sql: &str) -> i64 {
    store.lock().query_row(sql, [], |row| row.get(0)).unwrap()
}

#[test]
fn a_v24_database_opens_at_v25_with_empty_document_tables() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("records.db");
    {
        let mut conn = Connection::open(&path).unwrap();
        apply(&mut conn, &MIGRATIONS[..24]).unwrap();
        let tables: i64 = conn
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE name = 'document_peers'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(tables, 0);
    }
    let store = Store::open(&path).unwrap();
    assert_eq!(count(&store, "PRAGMA user_version"), 25);
    for table in [
        "document_peers",
        "friend_documents",
        "friend_avatars",
        "pending_rotations",
    ] {
        assert_eq!(count(&store, &format!("SELECT count(*) FROM {table}")), 0);
    }
    // Opening wrote no op and nothing to the clock.
    assert_eq!(count(&store, "SELECT count(*) FROM sync_ops"), 0);
}

#[test]
fn the_document_kinds_are_checked_by_the_table() {
    let store = Store::open_in_memory().unwrap();
    let insert = |kind: &str| {
        store.lock().execute(
            "INSERT INTO friend_documents
                 (user_id, kind, version, issued_at_ms, received_at_ms, doc)
             VALUES ('u', ?1, 'v', 1, 1, '{}')",
            [kind],
        )
    };
    assert!(insert("keyRotation").is_err());
    assert!(insert("avatarChunk").is_err());
    assert!(insert("profile").is_ok());
    assert!(insert("revokedTokens").is_ok());
}
