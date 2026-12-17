use std::path::Path;

use super::*;
use crate::Store;
use crate::migrations_v17_fixture::{children, full_game, insert_v16_game, v16_document};

fn count(store: &Store, sql: &str) -> i64 {
    store.lock().query_row(sql, [], |row| row.get(0)).unwrap()
}

fn v19_database(path: &Path) -> (Connection, String) {
    let game = full_game();
    let mut conn = Connection::open(path).unwrap();
    apply(&mut conn, &MIGRATIONS[..16]).unwrap();
    insert_v16_game(&conn, &game, &v16_document(&game));
    children(&conn, &game.id.to_string());
    apply(&mut conn, &MIGRATIONS[..19]).unwrap();
    let id = game.id.to_string();
    conn.execute(
        "INSERT INTO save_lineage (game_id, provider, save_id, device_id, saved_at, recorded_at,
             node_id, manifest) VALUES (?1, 'local', 's', 'pc', 'a', 'b', 'n', 'm')",
        [&id],
    )
    .unwrap();
    (conn, id)
}

#[test]
fn a_v19_database_keeps_every_child_row_and_its_cascades() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("records.db");
    let (conn, id) = v19_database(&path);
    drop(conn);

    let store = Store::open(&path).unwrap();

    assert_eq!(count(&store, "PRAGMA user_version"), 29);
    assert_eq!(count(&store, "PRAGMA foreign_keys"), 1);
    assert_eq!(count(&store, "SELECT count(*) FROM game_records"), 1);
    for table in [
        "play_sessions",
        "playtime_totals",
        "achievements",
        "achievement_unlocks",
        "save_lineage",
        "device_installs",
    ] {
        let rows = count(&store, &format!("SELECT count(*) FROM {table}"));
        assert!(rows >= 1, "{table} lost its rows");
    }
    let violations = count(&store, "SELECT count(*) FROM pragma_foreign_key_check");
    assert_eq!(violations, 0);

    store.delete_game(id.parse().unwrap()).unwrap();
    for table in [
        "play_sessions",
        "playtime_totals",
        "save_lineage",
        "device_installs",
    ] {
        assert_eq!(count(&store, &format!("SELECT count(*) FROM {table}")), 0);
    }
}

#[test]
fn two_records_may_share_a_canonical_id_and_the_lookup_ignores_case() {
    let store = Store::open_in_memory().unwrap();
    let insert = "INSERT INTO game_records (id, canonical_id, title, document, created_at,
                      updated_at) VALUES (?1, ?2, 't', '{}', 'c', 'u')";
    {
        let conn = store.lock();
        conn.execute(insert, ["a", "steam:1"]).unwrap();
        conn.execute(insert, ["b", "STEAM:1"]).unwrap();
    }
    let found = "SELECT count(*) FROM game_records WHERE canonical_id = 'Steam:1' COLLATE NOCASE";
    assert_eq!(count(&store, found), 2);
}

#[test]
fn a_dangling_child_row_fails_the_migration() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("records.db");
    let mut conn = Connection::open(&path).unwrap();
    apply(&mut conn, &MIGRATIONS[..19]).unwrap();
    conn.pragma_update(None, "foreign_keys", false).unwrap();
    conn.execute(
        "INSERT INTO play_sessions (id, game_id, device_id, started_at)
         VALUES ('s', 'nobody', 'pc', 'x')",
        [],
    )
    .unwrap();
    drop(conn);

    let error = Store::open(&path).unwrap_err();

    assert!(
        matches!(error, crate::StoreError::Corrupt { column, .. } if column == "foreign_key_check")
    );
}
