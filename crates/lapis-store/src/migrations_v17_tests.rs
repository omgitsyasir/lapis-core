use std::path::Path;

use lapis_domain::{CanonicalId, GameEntity, GameState};
use serde_json::{Value, json};

use super::*;
use crate::migrations_v17_fixture::{children, full_game, insert_v16_game, v16_document};
use crate::{Store, StoreError};

fn v16_database(path: &Path) -> Connection {
    let mut conn = Connection::open(path).unwrap();
    apply(&mut conn, &MIGRATIONS[..16]).unwrap();
    conn
}

fn count(store: &Store, sql: &str) -> i64 {
    store.lock().query_row(sql, [], |row| row.get(0)).unwrap()
}

#[test]
fn a_populated_game_reads_back_equal_with_every_child_row() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("records.db");
    let game = full_game();
    let conn = v16_database(&path);
    insert_v16_game(&conn, &game, &v16_document(&game));
    children(&conn, &game.id.to_string());
    drop(conn);

    let store = Store::open(&path).unwrap();

    assert_eq!(store.game(game.id).unwrap().unwrap(), game);
    assert_eq!(store.games().unwrap(), std::slice::from_ref(&game));
    for table in [
        "play_sessions",
        "playtime_totals",
        "achievements",
        "achievement_unlocks",
        "save_lineage",
        "uninstalls",
        "game_stats",
    ] {
        assert_eq!(count(&store, &format!("SELECT count(*) FROM {table}")), 1);
    }
    let job_game: Option<String> = store
        .lock()
        .query_row("SELECT game_id FROM transfer_jobs", [], |r| r.get(0))
        .unwrap();
    assert_eq!(job_game, Some(game.id.to_string()));
    assert_eq!(count(&store, "SELECT count(*) FROM device_installs"), 1);
}

#[test]
fn foreign_keys_hold_and_deleting_the_record_cascades_as_before() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("records.db");
    let game = full_game();
    let conn = v16_database(&path);
    insert_v16_game(&conn, &game, &v16_document(&game));
    children(&conn, &game.id.to_string());
    drop(conn);
    let store = Store::open(&path).unwrap();

    let violations: Vec<String> = store
        .lock()
        .prepare("PRAGMA foreign_key_check")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert!(violations.is_empty(), "{violations:?}");
    let parents: Vec<String> = store
        .lock()
        .prepare(
            "SELECT DISTINCT \"table\" FROM sqlite_master m, pragma_foreign_key_list(m.name)
             WHERE m.type = 'table' AND \"table\" LIKE 'game%'",
        )
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(parents, ["game_records"]);

    assert!(store.delete_game(game.id).unwrap());

    for table in [
        "device_installs",
        "play_sessions",
        "playtime_totals",
        "achievements",
        "achievement_unlocks",
        "save_lineage",
        "uninstalls",
        "game_stats",
    ] {
        assert_eq!(count(&store, &format!("SELECT count(*) FROM {table}")), 0);
    }
    let job_game: Option<String> = store
        .lock()
        .query_row("SELECT game_id FROM transfer_jobs", [], |r| r.get(0))
        .unwrap();
    assert_eq!(job_game, None);
}

#[test]
fn an_empty_document_and_unknown_keys_migrate() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("records.db");
    let conn = v16_database(&path);
    let bare = full_game();
    insert_v16_game(&conn, &bare, "{}");
    let mut other = GameEntity::new(CanonicalId::steam(80), "Other");
    other.state = GameState::Installed;
    let mut doc: Value = serde_json::from_str(&v16_document(&other)).unwrap();
    doc["futureField"] = json!({"a": 1});
    insert_v16_game(&conn, &other, &doc.to_string());
    drop(conn);

    let store = Store::open(&path).unwrap();

    assert_eq!(count(&store, "SELECT count(*) FROM game_records"), 2);
    let kept: String = store
        .lock()
        .query_row(
            "SELECT document FROM game_records WHERE title = 'Other'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let kept: Value = serde_json::from_str(&kept).unwrap();
    assert_eq!(kept["futureField"], json!({"a": 1}));
    assert!(kept.get("state").is_none() && kept.get("overlay").is_none());
    // The columns carried the install over even though its document said nothing.
    let (state, dir, document): (String, Option<String>, String) = store
        .lock()
        .query_row(
            "SELECT state, install_dir, document FROM device_installs WHERE game_id = ?1",
            [bare.id.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(
        (state.as_str(), dir),
        ("Installed", Some("games/half-life".into()))
    );
    assert_eq!(document, "{}");
}

#[test]
fn the_schema_is_version_18_without_the_install_columns() {
    let store = Store::open_in_memory().unwrap();

    assert_eq!(count(&store, "PRAGMA user_version"), 22);
    let columns = |table: &str| -> Vec<String> {
        store
            .lock()
            .prepare(&format!("SELECT name FROM pragma_table_info('{table}')"))
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    };
    assert_eq!(
        columns("game_records"),
        [
            "id",
            "canonical_id",
            "title",
            "document",
            "created_at",
            "updated_at"
        ]
    );
    assert_eq!(
        columns("device_installs"),
        [
            "game_id",
            "state",
            "state_detail",
            "install_dir",
            "install_size_bytes",
            "tree_hash",
            "document",
            "updated_at"
        ]
    );
    assert_eq!(
        count(
            &store,
            "SELECT count(*) FROM sqlite_master WHERE name = 'games'"
        ),
        0
    );
}

#[test]
fn a_document_that_is_not_an_object_fails_and_rolls_back() {
    for bad in ["[]", "not json", "null"] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("records.db");
        let game = full_game();
        let conn = v16_database(&path);
        insert_v16_game(&conn, &game, "{}");
        conn.execute("UPDATE games SET document = ?1", [bad])
            .unwrap();
        drop(conn);

        let error = Store::open(&path).unwrap_err();
        assert!(matches!(error, StoreError::Corrupt { .. }), "{error}");

        let conn = Connection::open(&path).unwrap();
        let version: i64 = conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, 16);
        let rows: i64 = conn
            .query_row("SELECT count(*) FROM games", [], |row| row.get(0))
            .unwrap();
        assert_eq!(rows, 1);
    }
}

#[test]
fn a_missing_install_row_reads_as_not_installed_and_is_created_on_write() {
    let store = Store::open_in_memory().unwrap();
    let id = store.upsert_game(&full_game()).unwrap();
    store
        .lock()
        .execute("DELETE FROM device_installs", [])
        .unwrap();

    let read = store.game(id).unwrap().unwrap();
    assert_eq!(read.state, GameState::Catalog);
    assert_eq!(read.install_dir, None);

    store.set_game_state(id, GameState::Queued, None).unwrap();
    assert_eq!(count(&store, "SELECT count(*) FROM device_installs"), 1);
    assert_eq!(store.game(id).unwrap().unwrap().state, GameState::Queued);
}
