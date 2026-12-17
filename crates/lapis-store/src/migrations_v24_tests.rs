use chrono::{TimeZone, Utc};
use lapis_domain::Dataset;
use rusqlite::Connection;
use serde_json::json;

use crate::migrations::MIGRATIONS;
use crate::migrations_v17::apply;
use crate::{RemoteRow, Store, StoreError};

fn count(store: &Store, sql: &str) -> i64 {
    store.lock().query_row(sql, [], |row| row.get(0)).unwrap()
}

#[test]
fn a_v23_database_opens_at_v24_with_private_datasets_off() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("records.db");
    {
        let mut conn = Connection::open(&path).unwrap();
        apply(&mut conn, &MIGRATIONS[..23]).unwrap();
        conn.execute(
            "INSERT INTO sync_remotes
                 (remote_id, extension_id, name, datasets, config, created_at, updated_at)
             VALUES ('r', 'ext', 'n', '[\"library\"]', '{}', 't', 't')",
            [],
        )
        .unwrap();
    }

    let store = Store::open(&path).unwrap();

    assert_eq!(count(&store, "PRAGMA user_version"), 25);
    assert_eq!(count(&store, "SELECT sync_private FROM sync_remotes"), 0);
    store.advance_pushed("r", 3, 0).unwrap();
    assert_eq!(store.remote_state("r").unwrap().push_generation, 0);
}

#[test]
fn set_remote_private_datasets_round_trips() {
    let store = Store::open_in_memory().unwrap();
    let at = Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap();
    let row = RemoteRow {
        remote_id: "r".into(),
        extension_id: "ext".into(),
        name: "n".into(),
        datasets: vec![Dataset::Library],
        sync_private_datasets: false,
        config: json!({}),
        created_at: at,
        updated_at: at,
    };
    store.insert_remote(&row).unwrap();
    assert!(!store.remote("r").unwrap().unwrap().sync_private_datasets);

    store
        .set_remote_private_datasets("r", true, at, false)
        .unwrap();
    assert!(store.remote("r").unwrap().unwrap().sync_private_datasets);
    store
        .set_remote_private_datasets("r", false, at, false)
        .unwrap();
    assert!(!store.remote("r").unwrap().unwrap().sync_private_datasets);

    let missing = store.set_remote_private_datasets("nope", true, at, false);
    assert!(matches!(missing, Err(StoreError::NotFound { .. })));
}
