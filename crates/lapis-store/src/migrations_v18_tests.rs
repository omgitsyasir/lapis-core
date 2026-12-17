use std::path::Path;

use super::*;
use crate::Store;

fn v17_database(path: &Path) -> Connection {
    let mut conn = Connection::open(path).unwrap();
    apply(&mut conn, &MIGRATIONS[..17]).unwrap();
    conn
}

fn count(store: &Store, sql: &str) -> i64 {
    store.lock().query_row(sql, [], |row| row.get(0)).unwrap()
}

fn seed(conn: &Connection) {
    conn.execute_batch(
        "INSERT INTO game_records (id, canonical_id, title, document, created_at, updated_at)
             VALUES ('8a1c3f4e-0000-4000-8000-000000000001', 'steam:70', 'Half-Life',
                 '{\"id\":\"8a1c3f4e-0000-4000-8000-000000000001\",\"canonicalId\":\"steam:70\",\"title\":\"Half-Life\",
                   \"artwork\":{\"images\":[{\"kind\":\"Poster\",\"localPath\":\"c/a.png\",
                                             \"remoteUrl\":\"http://x\"}]},
                   \"user\":{\"favorite\":true}}', 'c', 'u');
         INSERT INTO device_installs (game_id, state, document, updated_at)
             VALUES ('8a1c3f4e-0000-4000-8000-000000000001', 'Installed', '{}', 'u');
         INSERT INTO playtime_totals (game_id, device_id, seconds, sessions, first_played, last_played)
             VALUES ('8a1c3f4e-0000-4000-8000-000000000001', 'old-dev', 60, 1, '2026-01-01T00:00:00Z', '2026-01-01T00:01:00Z'),
                    ('8a1c3f4e-0000-4000-8000-000000000001', 'remote-dev', 5, 1, NULL, NULL);
         INSERT INTO achievements (game_id, api_name, position, document)
             VALUES ('8a1c3f4e-0000-4000-8000-000000000001', 'A', 0, '{\"apiName\":\"A\",\"name\":\"A\"}');
         INSERT INTO achievement_unlocks (game_id, api_name, device, unlocked_at)
             VALUES ('8a1c3f4e-0000-4000-8000-000000000001', 'A', 'old-dev', '2026-01-01T00:00:30Z'),
                    ('8a1c3f4e-0000-4000-8000-000000000001', 'A', 'remote-dev', '2026-01-01T00:00:10Z');
         INSERT INTO play_sessions (id, game_id, device_id, started_at, ended_at)
             VALUES ('s1', '8a1c3f4e-0000-4000-8000-000000000001', 'old-dev', '2026-01-01T00:00:00Z', '2026-01-01T00:01:00Z'),
                    ('s2', '8a1c3f4e-0000-4000-8000-000000000001', 'old-dev', '2026-01-02T00:00:00Z', '2026-01-02T00:00:00Z'),
                    ('s3', '8a1c3f4e-0000-4000-8000-000000000001', 'remote-dev', '2026-01-01T00:00:00Z', '2026-01-01T00:00:05Z'),
                    ('s4', '8a1c3f4e-0000-4000-8000-000000000001', 'old-dev', '2026-01-03T00:00:00Z', NULL);
         INSERT INTO play_intervals (session_id, started_at, ended_at)
             VALUES ('s1', '2026-01-01T00:00:00Z', '2026-01-01T00:01:00Z'),
                    ('s3', '2026-01-01T00:00:00Z', '2026-01-01T00:00:05Z'),
                    ('s4', '2026-01-03T00:00:00Z', NULL);",
    )
    .unwrap();
}

#[test]
fn the_schema_is_version_18_with_the_op_tables() {
    let store = Store::open_in_memory().unwrap();
    assert_eq!(count(&store, "PRAGMA user_version"), 29);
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
        columns("sync_ops"),
        [
            "seq",
            "op_id",
            "hlc",
            "device_id",
            "kind",
            "entity",
            "field",
            "schema",
            "op",
            "from_remote",
            "applied",
            "remote_id",
            "unvetted"
        ]
    );
    assert_eq!(
        columns("sync_clock"),
        ["id", "wall", "counter", "device_id", "backfilled"]
    );
    let indexes = count(
        &store,
        "SELECT count(*) FROM sqlite_master WHERE name IN ('sync_ops_target', 'sync_ops_device')",
    );
    assert_eq!(indexes, 2);
}

#[test]
fn upgrading_from_version_17_writes_each_synced_value_as_an_op() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("records.db");
    seed(&v17_database(&path));

    let store = Store::open_as(&path, Some("old-dev")).unwrap();
    assert_eq!(count(&store, "PRAGMA user_version"), 29);
    let ops = store.ops_since(0, 2000).unwrap();
    let of = |kind: &str| ops.iter().filter(|l| l.op.kind == kind).collect::<Vec<_>>();

    assert_eq!(of("playtime").len(), 1);
    assert_eq!(
        of("playtime")[0].op.entity,
        "8a1c3f4e-0000-4000-8000-000000000001/old-dev"
    );
    assert_eq!(of("achievementDefinitions").len(), 1);
    assert_eq!(of("achievement").len(), 1);
    assert_eq!(of("achievement")[0].op.field, "/devices/old-dev");
    // s1 only: s2 was abandoned, s3 is another device's, s4 is open.
    assert_eq!(of("session").len(), 1);
    assert_eq!(of("session")[0].op.entity, "s1");
    let game: Vec<&str> = of("game").iter().map(|l| l.op.field.as_str()).collect();
    assert_eq!(game[0], "");
    assert!(game.contains(&"/title") && game.contains(&"/user/favorite"));

    assert!(ops.iter().all(|l| l.op.device_id == "old-dev"));
    assert!(ops.windows(2).all(|p| p[0].op.hlc < p[1].op.hlc));
    let text =
        serde_json::to_string(&of("game").iter().map(|l| &l.op).collect::<Vec<_>>()).unwrap();
    assert!(!text.contains("localPath") && !text.contains("c/a.png"));
    assert!(text.contains("http://x"));

    let seq = store.newest_op_seq().unwrap();
    drop(store);
    let again = Store::open_as(&path, Some("old-dev")).unwrap();
    assert_eq!(again.newest_op_seq().unwrap(), seq);
}

#[test]
fn the_stored_device_id_is_the_op_device_when_none_is_configured() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("records.db");
    seed(&v17_database(&path));

    let store = Store::open(&path).unwrap();
    let device = store.device_id().unwrap();
    assert_eq!(store.op_device_id().unwrap(), device);
    let ops = store.ops_since(0, 2000).unwrap();
    assert!(ops.iter().all(|l| l.op.device_id == device));
    // Nothing played under the generated id: only the game's own ops and its definitions.
    assert!(
        ops.iter()
            .all(|l| l.op.kind == "game" || l.op.kind == "achievementDefinitions")
    );
}
