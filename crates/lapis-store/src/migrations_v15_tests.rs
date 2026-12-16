use std::collections::BTreeMap;

use rusqlite::Connection;

use super::*;
use crate::Store;
use crate::test_support::{at, game};

#[test]
fn upgrading_from_version_14_adds_app_ids_and_stats() {
    let mut conn = Connection::open_in_memory().unwrap();
    apply(&mut conn, &MIGRATIONS[..14]).unwrap();
    conn.execute_batch(
        "INSERT INTO games (id, canonical_id, title, state, document, created_at, updated_at)
             VALUES ('g', 'steam:70', 'G', 'Installed', '{}', 't', 't');
         INSERT INTO play_sessions (id, game_id, device_id, started_at)
             VALUES ('s', 'g', 'pc', 't');",
    )
    .unwrap();

    apply(&mut conn, &MIGRATIONS[..15]).unwrap();

    let app_id: Option<String> = conn
        .query_row("SELECT app_id FROM play_sessions WHERE id = 's'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(app_id, None);
    conn.execute_batch(
        "INSERT INTO game_stats (game_id, platform, name, value, updated_at)
             VALUES ('g', 'steam', 'kills', '3', 't');",
    )
    .unwrap();
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version, 15);
}

#[test]
fn sessions_read_their_app_id_and_stats_go_with_their_game() {
    let store = Store::open_in_memory().unwrap();
    let id = store.upsert_game(&game(70)).unwrap();
    let session = store.start_session(id, "pc", at(0)).unwrap();
    assert_eq!(store.sessions(id).unwrap()[0].app_id, None);
    store.set_session_app_id(session.id, Some("70")).unwrap();
    assert_eq!(
        store.list_open_sessions().unwrap()[0].app_id.as_deref(),
        Some("70")
    );
    assert!(
        store
            .set_session_app_id(uuid::Uuid::new_v4(), None)
            .is_err()
    );

    let stats = BTreeMap::from([("kills".to_owned(), serde_json::Number::from(3))]);
    store.upsert_stats(id, "steam", &stats, at(1)).unwrap();
    assert_eq!(store.game_stats(id).unwrap().len(), 1);
    store.delete_game(id).unwrap();
    assert!(store.game_stats(id).unwrap().is_empty());
}
