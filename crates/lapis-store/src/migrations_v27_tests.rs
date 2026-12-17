use rusqlite::Connection;

use crate::beta11_fixture::{Beta11, certificate_op, unvetted, user_key_op};

fn cursor(conn: &Connection, id: &str) -> Option<String> {
    let query = "SELECT cursor FROM sync_remote_state WHERE remote_id = ?1";
    conn.query_row(query, [id], |row| row.get(0)).unwrap()
}

#[test]
fn a_v25_database_marks_user_keys_pulled_without_private_datasets() {
    let [pulled, opted_in, local, unnamed, deleted] = [1, 2, 3, 4, 5].map(user_key_op);
    let certificate = certificate_op(6);
    let other_certificate = certificate_op(7);
    let db = Beta11::new();
    db.remote("plain", false)
        .remote("trusted", true)
        .remote("quiet", false)
        .row(&pulled, true, Some("plain"))
        .row(&opted_in, true, Some("trusted"))
        .row(&local, false, None)
        .row(&unnamed, true, None)
        // An instance that was removed since: no row, but its ops still name it.
        .row(&deleted, true, Some("gone"))
        .state("gone")
        .row(&certificate, true, Some("plain"))
        .row(&other_certificate, true, Some("quiet"));
    let (_dir, store) = db.upgrade_to(28);

    let version: i64 = store
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version, 28);
    assert!(unvetted(&store, &pulled));
    assert!(unvetted(&store, &deleted));
    for op in [
        &opted_in,
        &local,
        &unnamed,
        &certificate,
        &other_certificate,
    ] {
        assert!(!unvetted(&store, op), "{op}");
    }
    // Only an instance that delivered a marked record is pulled from the start again.
    assert_eq!(cursor(&store, "plain"), None);
    assert_eq!(cursor(&store, "gone"), None);
    assert_eq!(cursor(&store, "trusted").as_deref(), Some("c"));
    assert_eq!(cursor(&store, "quiet").as_deref(), Some("c"));
}
