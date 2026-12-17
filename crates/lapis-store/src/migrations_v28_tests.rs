use crate::beta11_fixture::Beta11;

#[test]
fn an_older_database_marks_the_instances_that_were_not_opted_in() {
    let db = Beta11::new();
    db.remote("plain", false)
        .state("plain")
        .remote("fresh", false)
        .remote("trusted", true)
        .state("trusted");
    let (_dir, store) = db.upgrade();

    for (id, again) in [("plain", true), ("fresh", true), ("trusted", false)] {
        assert_eq!(store.restart_for_private(id).unwrap(), again, "{id}");
    }
    // Once is enough.
    assert!(!store.restart_for_private("plain").unwrap());
    assert_eq!(store.remote_state("plain").unwrap().cursor, None);
    assert_eq!(
        store.remote_state("trusted").unwrap().cursor.as_deref(),
        Some("c")
    );
}
