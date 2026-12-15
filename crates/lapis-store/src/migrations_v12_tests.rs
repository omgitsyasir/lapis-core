use rusqlite::Connection;

use super::*;

fn names(conn: &Connection, sql: &str) -> Vec<String> {
    conn.prepare(sql)
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

#[test]
fn upgrading_from_version_11_drops_trust_and_keeps_extensions() {
    let mut conn = Connection::open_in_memory().unwrap();
    apply(&mut conn, &MIGRATIONS[..11]).unwrap();
    conn.execute_batch(
        "INSERT INTO trusted_publishers VALUES ('key', 'Publisher', 't');
         INSERT INTO extension_approvals VALUES ('program', '1', 'digest', 'key', 't');
         INSERT INTO extensions (id, version, kind, display_name, enabled, is_executable,
             folder, source_key, publisher_key, installed_at, approval, problem)
         VALUES ('program', '1', 'Overlay', 'P', 1, 1, 'g', 's', 'key', 't', 'approved',
             'it broke');",
    )
    .unwrap();

    apply(&mut conn, &MIGRATIONS[..12]).unwrap();

    let tables = names(
        &conn,
        "SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name",
    );
    assert!(
        !tables.iter().any(|t| t == "trusted_publishers"),
        "{tables:?}"
    );
    assert!(
        !tables.iter().any(|t| t == "extension_approvals"),
        "{tables:?}"
    );

    let columns = names(&conn, "SELECT name FROM pragma_table_info('extensions')");
    assert!(!columns.iter().any(|c| c == "approval"), "{columns:?}");
    assert!(!columns.iter().any(|c| c == "publisher_key"), "{columns:?}");

    let row: (String, String, bool, Option<String>) = conn
        .query_row(
            "SELECT id, version, enabled, problem FROM extensions",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .unwrap();
    assert_eq!(
        row,
        ("program".into(), "1".into(), true, Some("it broke".into()))
    );

    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version, 12);
}
