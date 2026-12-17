use rusqlite::Connection;

use crate::Store;
use crate::migrations::MIGRATIONS;
use crate::migrations_v17::apply;

fn count(store: &Store, sql: &str) -> i64 {
    store.lock().query_row(sql, [], |row| row.get(0)).unwrap()
}

#[test]
fn a_v22_database_migrates_and_gets_an_empty_presence_cache() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("records.db");
    {
        let mut conn = Connection::open(&path).unwrap();
        apply(&mut conn, &MIGRATIONS[..22]).unwrap();
    }

    let store = Store::open(&path).unwrap();

    assert_eq!(count(&store, "PRAGMA user_version"), 29);
    assert_eq!(count(&store, "SELECT count(*) FROM presence_text_cache"), 0);
}
