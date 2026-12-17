use super::*;
use crate::StoreError;

fn version(conn: &Connection) -> i64 {
    conn.query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap()
}

fn tables(conn: &Connection) -> Vec<String> {
    let mut statement = conn
        .prepare(
            "SELECT name FROM sqlite_master
             WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
        )
        .unwrap();
    let rows = statement.query_map([], |row| row.get(0)).unwrap();
    rows.collect::<rusqlite::Result<_>>().unwrap()
}

#[test]
fn creates_the_schema_once() {
    let mut conn = Connection::open_in_memory().unwrap();
    migrate(&mut conn).unwrap();
    migrate(&mut conn).unwrap();

    assert_eq!(version(&conn), MIGRATIONS.len() as i64);
    assert_eq!(
        tables(&conn),
        [
            "achievement_unlocks",
            "achievements",
            "action_marks",
            "device_installs",
            "diagnostics",
            "document_peers",
            "extension_configs",
            "extension_errors",
            "extension_origins",
            "extension_secrets",
            "extensions",
            "friend_avatars",
            "friend_documents",
            "friend_fields",
            "game_aliases",
            "game_records",
            "game_stats",
            "pending_forgets",
            "pending_rotations",
            "play_intervals",
            "play_sessions",
            "playtime_totals",
            "presence_text_cache",
            "save_conflicts",
            "save_lineage",
            "settings",
            "sync_clock",
            "sync_ops",
            "sync_remote_state",
            "sync_remote_unpushable",
            "sync_remotes",
            "transfer_jobs",
            "uninstalls",
        ]
    );
}

#[test]
fn upgrading_from_version_3_keeps_extensions() {
    let mut conn = Connection::open_in_memory().unwrap();
    apply(&mut conn, &MIGRATIONS[..3]).unwrap();
    conn.execute(
        "INSERT INTO extensions VALUES ('a', '1', 'Companion', 'A', 1, 1, 'f', 's', NULL, 't')",
        [],
    )
    .unwrap();

    migrate(&mut conn).unwrap();

    let row: (String, String, String) = conn
        .query_row(
            "SELECT id, provides, permissions FROM extensions",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!(row, ("a".into(), "[]".into(), "[]".into()));
    assert_eq!(version(&conn), MIGRATIONS.len() as i64);
}

#[test]
fn upgrading_from_version_4_flags_the_conflict_copies() {
    let mut conn = Connection::open_in_memory().unwrap();
    apply(&mut conn, &MIGRATIONS[..4]).unwrap();
    conn.execute_batch(
        "INSERT INTO games VALUES ('g', 'c', 't', 's', NULL, NULL, NULL, NULL, '{}', 't', 't');
         INSERT INTO save_lineage (game_id, provider, save_id, saved_at, recorded_at, note)
         VALUES ('g', 'local', 'a', 't', 't', 'conflict copy'),
                ('g', 'local', 'b', 't', 't', 'restored'),
                ('g', 'local', 'c', 't', 't', NULL);",
    )
    .unwrap();

    migrate(&mut conn).unwrap();

    let flags: Vec<(bool, Option<i64>, Option<String>)> = conn
        .prepare("SELECT conflict, size_bytes, label FROM save_lineage ORDER BY seq")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(
        flags,
        [(true, None, None), (false, None, None), (false, None, None)]
    );
}

#[test]
fn upgrading_from_version_5_keeps_what_sessions_counted() {
    let mut conn = Connection::open_in_memory().unwrap();
    apply(&mut conn, &MIGRATIONS[..5]).unwrap();
    conn.execute_batch(
        "INSERT INTO games VALUES ('g', 'c', 't', 's', NULL, NULL, NULL, NULL, '{}', 't', 't');
         INSERT INTO play_sessions (id, game_id, device_id, started_at, ended_at)
         VALUES ('counted', 'g', 'pc', 'a', 'b'), ('abandoned', 'g', 'pc', 'c', 'c'),
                ('open', 'g', 'pc', 'd', NULL);",
    )
    .unwrap();

    migrate(&mut conn).unwrap();

    let intervals: Vec<(String, String, Option<String>)> = conn
        .prepare("SELECT * FROM play_intervals ORDER BY started_at")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(
        intervals,
        [
            ("counted".into(), "a".into(), Some("b".into())),
            ("open".into(), "d".into(), None)
        ]
    );
}

#[test]
fn upgrading_from_version_6_keeps_play_history() {
    let mut conn = Connection::open_in_memory().unwrap();
    apply(&mut conn, &MIGRATIONS[..6]).unwrap();
    conn.execute_batch(
        "INSERT INTO games VALUES ('g', 'c', 't', 's', NULL, NULL, NULL, NULL, '{}', 't', 't');
         INSERT INTO play_sessions (id, game_id, device_id, started_at, ended_at)
         VALUES ('counted', 'g', 'pc', 'a', 'b'), ('open', 'g', 'pc', 'c', NULL);
         INSERT INTO play_intervals VALUES ('counted', 'a', 'b'), ('open', 'c', NULL);
         INSERT INTO playtime_totals VALUES ('g', 'pc', 90, 1, 'a', 'a');",
    )
    .unwrap();

    migrate(&mut conn).unwrap();

    let count = |sql: &str| -> i64 { conn.query_row(sql, [], |row| row.get(0)).unwrap() };
    assert_eq!(count("SELECT count(*) FROM play_sessions"), 2);
    assert_eq!(count("SELECT count(*) FROM play_intervals"), 2);
    assert_eq!(count("SELECT seconds FROM playtime_totals"), 90);
    let unseen = "SELECT count(*) FROM play_sessions WHERE last_seen IS NULL AND estimated = 0";
    assert_eq!(count(unseen), 2);
}

#[test]
fn upgrading_a_beta_1_database_adds_the_uninstall_journal() {
    let mut conn = Connection::open_in_memory().unwrap();
    apply(&mut conn, &MIGRATIONS[..4]).unwrap();
    conn.execute_batch(
        "INSERT INTO games VALUES ('g', 'c', 't', 's', NULL, NULL, NULL, NULL, '{}', 't', 't');",
    )
    .unwrap();

    migrate(&mut conn).unwrap();

    assert_eq!(version(&conn), MIGRATIONS.len() as i64);
    let count = |sql: &str| -> i64 { conn.query_row(sql, [], |row| row.get(0)).unwrap() };
    assert_eq!(count("SELECT count(*) FROM game_records"), 1);
    assert_eq!(count("SELECT count(*) FROM uninstalls"), 0);
}

#[test]
fn upgrading_from_version_8_adds_achievements() {
    let mut conn = Connection::open_in_memory().unwrap();
    apply(&mut conn, &MIGRATIONS[..8]).unwrap();
    conn.execute_batch(
        "INSERT INTO games VALUES ('g', 'c', 't', 's', NULL, NULL, NULL, NULL, '{}', 't', 't');",
    )
    .unwrap();

    migrate(&mut conn).unwrap();

    assert_eq!(version(&conn), MIGRATIONS.len() as i64);
    let count = |sql: &str| -> i64 { conn.query_row(sql, [], |row| row.get(0)).unwrap() };
    assert_eq!(count("SELECT count(*) FROM game_records"), 1);
    assert_eq!(count("SELECT count(*) FROM achievements"), 0);
    // Definitions may arrive after unlocks, so only the game is referred to.
    let parents: Vec<String> = conn
        .prepare("SELECT \"table\" FROM pragma_foreign_key_list('achievement_unlocks')")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(parents, ["game_records"]);
}

#[test]
fn upgrading_a_beta_1_database_records_where_extensions_stand() {
    let mut conn = Connection::open_in_memory().unwrap();
    apply(&mut conn, &MIGRATIONS[..4]).unwrap();
    conn.execute_batch(
        "INSERT INTO extensions VALUES
             ('data', '1', 'Preset', 'D', 1, 0, 'f', 's', NULL, 't', '[]', '[]'),
             ('program', '1', 'Overlay', 'P', 1, 1, 'g', 's', 'k', 't', '[]', '[]');",
    )
    .unwrap();

    // V12 drops the column again, so this stops just after V10.
    apply(&mut conn, &MIGRATIONS[..10]).unwrap();

    let rows: Vec<(String, String, Option<String>)> = conn
        .prepare("SELECT id, approval, problem FROM extensions ORDER BY id")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(
        rows,
        [
            ("data".into(), "notRequired".into(), None),
            ("program".into(), "needed".into(), None)
        ]
    );
}

#[test]
fn upgrading_from_version_10_adds_the_save_reason_and_keeps_rows() {
    let mut conn = Connection::open_in_memory().unwrap();
    apply(&mut conn, &MIGRATIONS[..10]).unwrap();
    conn.execute_batch(
        "INSERT INTO games VALUES ('g', 'c', 't', 's', NULL, NULL, NULL, NULL, '{}', 't', 't');
         INSERT INTO save_lineage (game_id, provider, save_id, saved_at, recorded_at)
         VALUES ('g', 'local', 'a', 't', 't');",
    )
    .unwrap();

    migrate(&mut conn).unwrap();

    let rows: Vec<(String, Option<String>)> = conn
        .prepare("SELECT save_id, reason FROM save_lineage")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(rows, [("a".into(), None)]);
    assert_eq!(version(&conn), MIGRATIONS.len() as i64);
}

#[test]
fn upgrades_only_what_is_pending() {
    let mut conn = Connection::open_in_memory().unwrap();
    apply(&mut conn, &["CREATE TABLE a (x)"]).unwrap();
    apply(&mut conn, &["CREATE TABLE a (x)", "CREATE TABLE b (x)"]).unwrap();

    assert_eq!(version(&conn), 2);
    assert_eq!(tables(&conn), ["a", "b"]);
}

#[test]
fn a_failing_migration_changes_nothing() {
    let mut conn = Connection::open_in_memory().unwrap();

    assert!(apply(&mut conn, &["CREATE TABLE a (x)", "NOT SQL"]).is_err());
    assert_eq!(version(&conn), 0);
    assert!(tables(&conn).is_empty());
}

#[test]
fn refuses_a_newer_database() {
    let mut conn = Connection::open_in_memory().unwrap();
    conn.pragma_update(None, "user_version", 99).unwrap();

    let error = migrate(&mut conn).unwrap_err();
    assert!(matches!(
        error,
        StoreError::UnsupportedSchema { found: 99, .. }
    ));
}
