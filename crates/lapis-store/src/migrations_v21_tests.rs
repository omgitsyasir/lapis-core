use std::path::Path;

use lapis_domain::{LaunchAction, action_fingerprint};
use rusqlite::Connection;

use crate::Store;
use crate::migrations::MIGRATIONS;
use crate::migrations_v17::apply;

const WITH_INSTALL: &str = "8a1c3f4e-0000-4000-8000-000000000001";
const WITHOUT_INSTALL: &str = "8a1c3f4e-0000-4000-8000-000000000002";

fn count(store: &Store, sql: &str) -> i64 {
    store.lock().query_row(sql, [], |row| row.get(0)).unwrap()
}

fn v20_database(path: &Path) {
    let mut conn = Connection::open(path).unwrap();
    apply(&mut conn, &MIGRATIONS[..20]).unwrap();
    for (id, canonical) in [(WITH_INSTALL, "steam:70"), (WITHOUT_INSTALL, "steam:71")] {
        let document = format!(
            "{{\"id\":\"{id}\",\"canonicalId\":\"{canonical}\",\"title\":\"G\",\
             \"actions\":[{{\"name\":\"Play\",\"executable\":\"a.exe\",\"isPrimary\":true}},\
             {{\"name\":\"Tool\",\"executable\":\"b.exe\",\"id\":\"tool\"}}]}}"
        );
        conn.execute(
            "INSERT INTO game_records (id, canonical_id, title, document, created_at, updated_at)
             VALUES (?1, ?2, 'G', ?3, 'c', 'u')",
            [id, canonical, &document],
        )
        .unwrap();
    }
    conn.execute(
        "INSERT INTO device_installs (game_id, state, document, updated_at)
         VALUES (?1, 'Installed', '{}', 'u')",
        [WITH_INSTALL],
    )
    .unwrap();
}

#[test]
fn a_v20_database_accepts_every_action_it_had() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("records.db");
    v20_database(&path);

    let store = Store::open(&path).unwrap();

    assert_eq!(count(&store, "PRAGMA user_version"), 25);
    let marks = format!(
        "SELECT count(*) FROM action_marks WHERE game_id = '{WITH_INSTALL}' AND mark = 'accepted'"
    );
    assert_eq!(count(&store, &marks), 2);
    let none = format!("SELECT count(*) FROM action_marks WHERE game_id = '{WITHOUT_INSTALL}'");
    assert_eq!(count(&store, &none), 0);
    let print = action_fingerprint(&LaunchAction {
        name: "Tool".into(),
        executable: "b.exe".into(),
        id: "tool".into(),
        ..Default::default()
    });
    let known = format!("SELECT count(*) FROM action_marks WHERE fingerprint = '{print}'");
    assert_eq!(count(&store, &known), 1);
    assert_eq!(count(&store, "SELECT count(*) FROM sync_remote_state"), 0);
    let remote = "SELECT count(*) FROM pragma_table_info('sync_ops') WHERE name = 'remote_id'";
    assert_eq!(count(&store, remote), 1);
}

#[test]
fn marks_go_with_their_record() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("records.db");
    v20_database(&path);
    let store = Store::open(&path).unwrap();

    store.delete_game(WITH_INSTALL.parse().unwrap()).unwrap();

    assert_eq!(count(&store, "SELECT count(*) FROM action_marks"), 0);
}
