use chrono::{DateTime, TimeZone, Utc};
use lapis_domain::Dataset;
use serde_json::json;

use super::RemoteRow;
use crate::{Store, StoreError};

fn at(second: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, second).unwrap()
}

fn row(id: &str, extension: &str, second: u32) -> RemoteRow {
    RemoteRow {
        remote_id: id.into(),
        extension_id: extension.into(),
        name: format!("name {id}"),
        datasets: vec![Dataset::Library, Dataset::Saves],
        sync_private_datasets: false,
        config: json!({"bucket": "b"}),
        created_at: at(second),
        updated_at: at(second),
    }
}

#[test]
fn a_row_round_trips_and_lists_oldest_first() {
    let store = Store::open_in_memory().unwrap();
    let (newer, older, same_time) = (row("b", "Ext", 5), row("z", "Ext", 1), row("a", "Ext", 5));
    for each in [&newer, &older, &same_time] {
        store.insert_remote(each).unwrap();
    }

    let ids: Vec<String> = store
        .remotes()
        .unwrap()
        .into_iter()
        .map(|r| r.remote_id)
        .collect();

    assert_eq!(ids, ["z", "a", "b"]);
    assert_eq!(store.remote("b").unwrap(), Some(newer));
    assert_eq!(store.remote("nope").unwrap(), None);
}

#[test]
fn remotes_of_matches_the_extension_in_any_case() {
    let store = Store::open_in_memory().unwrap();
    store.insert_remote(&row("a", "Example.Remote", 1)).unwrap();
    store.insert_remote(&row("b", "other", 2)).unwrap();

    let found = store.remotes_of("EXAMPLE.remote").unwrap();

    assert_eq!(found.len(), 1);
    assert_eq!(found[0].remote_id, "a");
    assert!(store.remotes_of("none").unwrap().is_empty());
}

#[test]
fn edits_change_one_field_and_the_time() {
    let store = Store::open_in_memory().unwrap();
    store.insert_remote(&row("a", "ext", 1)).unwrap();

    store
        .update_remote_config("a", &json!({"bucket": "c"}), at(2))
        .unwrap();
    store.rename_remote("a", "Work", at(3)).unwrap();
    store
        .set_remote_datasets("a", &[Dataset::Playtime], at(4), false)
        .unwrap();

    let after = store.remote("a").unwrap().unwrap();
    assert_eq!(after.config, json!({"bucket": "c"}));
    assert_eq!(after.name, "Work");
    assert_eq!(after.datasets, [Dataset::Playtime]);
    assert_eq!((after.created_at, after.updated_at), (at(1), at(4)));
}

#[test]
fn editing_a_missing_instance_is_not_found() {
    let store = Store::open_in_memory().unwrap();
    let results = [
        store.update_remote_config("x", &json!({}), at(1)),
        store.rename_remote("x", "n", at(1)),
        store.set_remote_datasets("x", &[Dataset::Saves], at(1), false),
    ];
    for result in results {
        assert!(matches!(
            result,
            Err(StoreError::NotFound {
                entity: "remote",
                ..
            })
        ));
    }
}

#[test]
fn datasets_this_build_does_not_know_are_skipped_on_read() {
    let store = Store::open_in_memory().unwrap();
    store.insert_remote(&row("a", "ext", 1)).unwrap();
    store
        .lock()
        .execute(
            "UPDATE sync_remotes SET datasets = '[\"saves\",\"stickers\",\"library\"]'",
            [],
        )
        .unwrap();

    let found = store.remote("a").unwrap().unwrap();

    assert_eq!(found.datasets, [Dataset::Saves, Dataset::Library]);
}

#[test]
fn deleting_removes_state_and_unpushable_rows_but_not_the_ops_origin() {
    let store = Store::open_in_memory().unwrap();
    store.insert_remote(&row("a", "ext", 1)).unwrap();
    store.insert_remote(&row("b", "ext", 2)).unwrap();
    for id in ["a", "b"] {
        store.advance_pushed(id, 7, 0).unwrap();
        store
            .mark_unpushable(id, &"f".repeat(64), 99, at(3))
            .unwrap();
    }
    assert_eq!(store.unpushable("a").unwrap(), [("f".repeat(64))].into());

    assert!(store.delete_remote("a").unwrap());

    assert_eq!(store.remote("a").unwrap(), None);
    assert_eq!(store.remote_state("a").unwrap().pushed_seq, 0);
    assert!(store.unpushable("a").unwrap().is_empty());
    assert_eq!(store.remote_state("b").unwrap().pushed_seq, 7);
    assert_eq!(store.unpushable("b").unwrap().len(), 1);
    assert!(!store.delete_remote("a").unwrap());
}

#[test]
fn marking_twice_keeps_one_row() {
    let store = Store::open_in_memory().unwrap();
    store.insert_remote(&row("a", "ext", 1)).unwrap();
    store.mark_unpushable("a", "h", 1, at(1)).unwrap();
    store.mark_unpushable("a", "h", 2, at(2)).unwrap();
    assert_eq!(store.unpushable("a").unwrap().len(), 1);
}

#[test]
fn a_duplicate_id_is_refused() {
    let store = Store::open_in_memory().unwrap();
    store.insert_remote(&row("a", "ext", 1)).unwrap();
    assert!(store.insert_remote(&row("a", "ext", 2)).is_err());
}

#[test]
fn a_restart_moves_the_push_position_back_in_the_same_write() {
    let store = Store::open_in_memory().unwrap();
    store.insert_remote(&row("a", "ext", 1)).unwrap();
    store.advance_pushed("a", 40, 0).unwrap();

    store
        .set_remote_datasets("a", &[Dataset::Library], at(2), false)
        .unwrap();
    store
        .set_remote_private_datasets("a", true, at(3), false)
        .unwrap();
    assert_eq!(store.remote_state("a").unwrap().pushed_seq, 40);

    store
        .set_remote_datasets("a", &[Dataset::Library, Dataset::History], at(4), true)
        .unwrap();
    assert_eq!(store.remote_state("a").unwrap().pushed_seq, 0);
    assert_eq!(store.remote_state("a").unwrap().push_generation, 1);
    store.advance_pushed("a", 7, 1).unwrap();
    assert_eq!(store.remote_state("a").unwrap().pushed_seq, 7);
    assert!(store.advance_cursor("a", "5", 1).unwrap());
    store
        .set_remote_private_datasets("a", false, at(5), true)
        .unwrap();
    assert_eq!(store.remote_state("a").unwrap().pushed_seq, 0);
    // The private datasets pull from the start too, and a running pass can't undo that.
    assert_eq!(store.remote_state("a").unwrap().cursor, None);
    assert!(!store.advance_cursor("a", "9", 1).unwrap());
    assert_eq!(store.remote_state("a").unwrap().cursor, None);

    // A pass that read generation 1 before that restart can no longer move the position.
    store.advance_pushed("a", 9, 1).unwrap();
    let state = store.remote_state("a").unwrap();
    assert_eq!((state.pushed_seq, state.push_generation), (0, 2));

    // An unknown instance is refused and nothing is written.
    let missing = store.set_remote_datasets("x", &[Dataset::Saves], at(1), true);
    assert!(matches!(missing, Err(StoreError::NotFound { .. })));
}
