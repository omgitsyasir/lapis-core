use rusqlite::Connection;

use super::*;

#[test]
fn upgrading_from_version_15_adds_secret_pointers_and_keeps_rows() {
    let mut conn = Connection::open_in_memory().unwrap();
    apply(&mut conn, &MIGRATIONS[..15]).unwrap();
    conn.execute_batch(
        "INSERT INTO games (id, canonical_id, title, state, document, created_at, updated_at)
             VALUES ('g', 'steam:70', 'G', 'Installed', '{}', 't', 't');
         INSERT INTO settings (key, value, updated_at)
             VALUES ('scripts.settings', '{\"enabled\":true}', 't');
         INSERT INTO extension_configs (id, value, updated_at) VALUES ('Depot', '{}', 't');",
    )
    .unwrap();

    migrate(&mut conn).unwrap();

    let count = |sql: &str| -> i64 { conn.query_row(sql, [], |r| r.get(0)).unwrap() };
    assert_eq!(count("SELECT count(*) FROM game_records"), 1);
    assert_eq!(count("SELECT count(*) FROM extension_configs"), 1);
    let value: String = conn
        .query_row(
            "SELECT value FROM settings WHERE key = 'scripts.settings'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(value, r#"{"enabled":true}"#);
    conn.execute_batch(
        "INSERT INTO extension_secrets (id, pointer, updated_at) VALUES ('Depot', '/k', 't');",
    )
    .unwrap();
    let dup = conn.execute(
        "INSERT INTO extension_secrets (id, pointer, updated_at) VALUES ('depot', '/k', 't')",
        [],
    );
    assert!(dup.is_err(), "the id is case-insensitive");
    assert_eq!(count("PRAGMA user_version"), 20);
}
