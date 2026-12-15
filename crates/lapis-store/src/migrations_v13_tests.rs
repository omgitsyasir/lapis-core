use rusqlite::Connection;

use super::*;

fn rows(conn: &Connection, sql: &str) -> Vec<(String, String)> {
    conn.prepare(sql)
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

#[test]
fn upgrading_from_version_12_records_sources_and_drops_removed_kinds() {
    let mut conn = Connection::open_in_memory().unwrap();
    apply(&mut conn, &MIGRATIONS[..12]).unwrap();
    conn.execute_batch(
        "INSERT INTO extensions (id, version, kind, display_name, enabled, is_executable,
             folder, source_key, installed_at)
         VALUES ('fetched', '1', 'Acquisition', 'F', 1, 1, 'a', 'github:o/r', 't'),
                ('tagged', '1', 'Companion', 'T', 1, 1, 'b', 'folder', 't'),
                ('local', '1', 'Overlay', 'L', 0, 1, 'c', 'folder', 't'),
                ('presets', '1', 'Preset', 'P', 1, 0, 'd', 'github:o/p', 't'),
                ('sync', '1', 'SaveSync', 'S', 1, 1, 'e', 'folder', 't');
         INSERT INTO extension_origins VALUES ('tagged', '{}'), ('presets', '{}');",
    )
    .unwrap();

    apply(&mut conn, &MIGRATIONS[..13]).unwrap();

    assert_eq!(
        rows(&conn, "SELECT id, source FROM extensions ORDER BY id"),
        [
            ("fetched".to_owned(), "github".to_owned()),
            ("local".to_owned(), "file".to_owned()),
            ("tagged".to_owned(), "github".to_owned()),
        ]
    );
    assert_eq!(
        rows(&conn, "SELECT id, document FROM extension_origins"),
        [("tagged".to_owned(), "{}".to_owned())]
    );
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version, 13);
}
