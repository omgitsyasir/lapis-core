use rusqlite::Connection;

use super::*;

#[test]
fn upgrading_from_version_13_adds_extension_configs_and_keeps_data() {
    let mut conn = Connection::open_in_memory().unwrap();
    apply(&mut conn, &MIGRATIONS[..13]).unwrap();
    conn.execute_batch("INSERT INTO settings (key, value, updated_at) VALUES ('k', '1', 't');")
        .unwrap();

    apply(&mut conn, &MIGRATIONS[..14]).unwrap();

    conn.execute_batch(
        "INSERT INTO extension_configs (id, value, updated_at) VALUES ('Ext', '{}', 't');",
    )
    .unwrap();
    let found: String = conn
        .query_row(
            "SELECT value FROM extension_configs WHERE id = 'ext'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(found, "{}");
    let kept: String = conn
        .query_row("SELECT value FROM settings WHERE key = 'k'", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(kept, "1");
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version, 14);
}
