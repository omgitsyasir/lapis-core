use rusqlite::Connection;

use crate::Store;
use crate::migrations::MIGRATIONS;
use crate::migrations_v17::apply;

fn count(store: &Store, sql: &str) -> i64 {
    store.lock().query_row(sql, [], |row| row.get(0)).unwrap()
}

#[test]
fn a_v25_database_opens_with_an_empty_friend_table() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("records.db");
    {
        let mut conn = Connection::open(&path).unwrap();
        apply(&mut conn, &MIGRATIONS[..25]).unwrap();
        let tables: i64 = conn
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE name = 'friend_fields'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(tables, 0);
    }
    let store = Store::open(&path).unwrap();
    assert_eq!(count(&store, "PRAGMA user_version"), 29);
    assert_eq!(count(&store, "SELECT count(*) FROM friend_fields"), 0);
    assert_eq!(count(&store, "SELECT count(*) FROM pending_forgets"), 0);
    assert_eq!(count(&store, "SELECT count(*) FROM sync_ops"), 0);
}
