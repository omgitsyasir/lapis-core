use rusqlite::Connection;

use crate::Store;
use crate::migrations::MIGRATIONS;
use crate::migrations_v17::apply;

fn count(store: &Store, sql: &str) -> i64 {
    store.lock().query_row(sql, [], |row| row.get(0)).unwrap()
}

#[test]
fn a_v21_database_migrates_and_keeps_its_instance_state() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("records.db");
    {
        let mut conn = Connection::open(&path).unwrap();
        apply(&mut conn, &MIGRATIONS[..21]).unwrap();
        conn.execute(
            "INSERT INTO sync_remote_state (remote_id, pushed_seq) VALUES ('r', 5)",
            [],
        )
        .unwrap();
    }

    let store = Store::open(&path).unwrap();

    assert_eq!(count(&store, "PRAGMA user_version"), 29);
    assert_eq!(store.remote_state("r").unwrap().pushed_seq, 5);
    assert_eq!(count(&store, "SELECT count(*) FROM sync_remotes"), 0);
    assert_eq!(
        count(&store, "SELECT count(*) FROM sync_remote_unpushable"),
        0
    );
    assert_eq!(
        count(&store, "SELECT count(*) FROM pragma_foreign_key_check"),
        0
    );
}

#[test]
fn the_extension_index_is_case_insensitive_and_unpushable_rows_cascade() {
    let store = Store::open_in_memory().unwrap();
    {
        let conn = store.lock();
        conn.execute(
            "INSERT INTO sync_remotes
                 (remote_id, extension_id, name, datasets, config, created_at, updated_at)
             VALUES ('r', 'Ext', 'n', '[]', '{}', 'c', 'u')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO sync_remote_unpushable VALUES ('r', 'h', 1, 'm')",
            [],
        )
        .unwrap();
        let plan: String = conn
            .query_row(
                "EXPLAIN QUERY PLAN SELECT * FROM sync_remotes WHERE lower(extension_id) = 'ext'",
                [],
                |row| row.get(3),
            )
            .unwrap();
        assert!(plan.contains("sync_remotes_extension"), "{plan}");
    }
    assert_eq!(
        count(&store, "SELECT count(*) FROM pragma_foreign_key_check"),
        0
    );

    store
        .lock()
        .execute("DELETE FROM sync_remotes WHERE remote_id = 'r'", [])
        .unwrap();

    assert_eq!(
        count(&store, "SELECT count(*) FROM sync_remote_unpushable"),
        0
    );
}

#[test]
fn an_unpushable_row_needs_its_instance() {
    let store = Store::open_in_memory().unwrap();
    let orphan = store.lock().execute(
        "INSERT INTO sync_remote_unpushable VALUES ('missing', 'h', 1, 'm')",
        [],
    );
    assert!(orphan.is_err());
}
