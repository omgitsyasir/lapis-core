use std::path::Path;

use super::*;
use crate::Store;

fn count(store: &Store, sql: &str) -> i64 {
    store.lock().query_row(sql, [], |row| row.get(0)).unwrap()
}

fn v18_database(path: &Path) -> Connection {
    let mut conn = Connection::open(path).unwrap();
    apply(&mut conn, &MIGRATIONS[..18]).unwrap();
    conn
}

#[test]
fn a_v18_database_gains_the_node_columns_and_keeps_its_rows() {
    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("records.db");
    let conn = v18_database(&path);
    conn.execute_batch(
        "INSERT INTO game_records (id, canonical_id, title, document, created_at, updated_at)
             VALUES ('8a1c3f4e-0000-4000-8000-000000000001', 'steam:70', 'Half-Life',
                 '{\"id\":\"8a1c3f4e-0000-4000-8000-000000000001\",\"canonicalId\":\"steam:70\",\"title\":\"Half-Life\"}',
                 'c', 'u');
         INSERT INTO save_lineage (game_id, provider, save_id, device_id, saved_at, recorded_at)
             VALUES ('8a1c3f4e-0000-4000-8000-000000000001', 'local', 'saves:blake3:x', 'pc',
                 '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');",
    )
    .unwrap();
    drop(conn);

    let store = Store::open(&path).unwrap();

    assert_eq!(count(&store, "PRAGMA user_version"), 23);
    assert_eq!(count(&store, "SELECT count(*) FROM save_lineage"), 1);
    let nulls = "SELECT count(*) FROM save_lineage WHERE node_id IS NULL AND manifest IS NULL";
    assert_eq!(count(&store, nulls), 1);
    let index = "SELECT count(*) FROM sqlite_master WHERE name = 'save_lineage_node'";
    assert_eq!(count(&store, index), 1);
    drop(store);

    // Opening again changes nothing.
    let store = Store::open(&path).unwrap();
    assert_eq!(count(&store, "PRAGMA user_version"), 23);
}
