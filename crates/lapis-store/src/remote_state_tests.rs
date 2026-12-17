use chrono::Utc;
use lapis_domain::{Dataset, Hlc, OpChange};
use serde_json::json;
use uuid::Uuid;

use crate::Store;
use crate::test_support::{game, remote_op};

fn kinds(ops: &[crate::LoggedOp]) -> Vec<String> {
    ops.iter().map(|o| o.op.kind.clone()).collect()
}

#[test]
fn a_new_instance_has_a_default_state_and_moves_are_stored() {
    let store = Store::open_in_memory().unwrap();
    let fresh = store.remote_state("r").unwrap();
    assert_eq!((fresh.pushed_seq, fresh.cursor.clone()), (0, None));

    store.set_cursor("r", Some("17")).unwrap();
    store.advance_pushed("r", 9, 0).unwrap();
    store.advance_pushed("r", 4, 0).unwrap();
    let at = Utc::now();
    store.note_pass("r", false, at, Some("boom")).unwrap();
    let failed = store.remote_state("r").unwrap();
    assert_eq!(
        (failed.pushed_seq, failed.cursor.as_deref()),
        (9, Some("17"))
    );
    assert_eq!(failed.last_error.as_deref(), Some("boom"));
    assert_eq!(failed.last_ok_at, None);

    store.note_pass("r", true, at, None).unwrap();
    let ok = store.remote_state("r").unwrap();
    assert!(ok.last_ok_at.is_some() && ok.last_error.is_none());

    store.forget_remote_state("r").unwrap();
    assert_eq!(store.remote_state("r").unwrap().pushed_seq, 0);
}

#[test]
fn pending_skips_what_came_through_the_same_instance_and_other_datasets() {
    let store = Store::open_in_memory().unwrap();
    store.upsert_game(&game(1)).unwrap();
    let id = Uuid::new_v4().to_string();
    let theirs = remote_op(
        "far",
        Hlc::new(5, 0),
        "game",
        &id,
        "",
        OpChange::Set(json!({})),
    );
    store.receive_from(Some("r"), &[theirs]).unwrap();
    let other = remote_op(
        "far",
        Hlc::new(6, 0),
        "game",
        &Uuid::new_v4().to_string(),
        "",
        OpChange::Set(json!({})),
    );
    store.receive_from(Some("s"), &[other]).unwrap();
    let unknown = remote_op(
        "far",
        Hlc::new(7, 0),
        "hologram",
        "e",
        "",
        OpChange::Set(json!({})),
    );
    store.receive_from(Some("s"), &[unknown]).unwrap();

    let library = store
        .pending_for_remote("r", &[Dataset::Library], 100)
        .unwrap();
    // The local game ops, the op from "s" and the unknown kind (pushed onward); not "r"'s own game.
    assert!(library.iter().all(|o| o.op.entity != id));
    assert!(kinds(&library).contains(&"hologram".to_owned()));
    assert!(
        library
            .iter()
            .any(|o| o.op.device_id == "far" && o.op.kind == "game")
    );

    let saves = store
        .pending_for_remote("r", &[Dataset::Saves], 100)
        .unwrap();
    assert_eq!(kinds(&saves), ["hologram"]);

    let limited = store
        .pending_for_remote("r", &[Dataset::Library], 1)
        .unwrap();
    assert_eq!(limited.len(), 1);
}

#[test]
fn pushing_clears_pending_and_counts_per_game_once() {
    let store = Store::open_in_memory().unwrap();
    let mine = store.upsert_game(&game(1)).unwrap();
    let remotes = vec![
        ("r".to_owned(), vec![Dataset::Library]),
        ("s".to_owned(), vec![Dataset::Library]),
    ];

    let before = store.pending_by_game(&remotes).unwrap();
    assert!(before.total > 0);
    assert_eq!(before.by_game.get(&mine).copied(), Some(before.total));

    let newest = store.newest_op_seq().unwrap();
    store.advance_pushed("r", newest, 0).unwrap();
    let still = store.pending_by_game(&remotes).unwrap();
    assert_eq!(still, before, "s has had nothing");
    store.advance_pushed("s", newest, 0).unwrap();
    let none = store.pending_by_game(&remotes).unwrap();
    assert_eq!(none.total, 0);
    assert!(none.by_game.is_empty());
}

#[test]
fn settings_kinds_follow_library() {
    let store = Store::open_in_memory().unwrap();
    let settings = ["gameExtensionSettings", "extensionConfig", "hostSettings"];
    let entities = ["8a1c3f4e-0000-4000-8000-000000000001/ext", "ext", "desktop"];
    for (index, (kind, entity)) in settings.iter().zip(entities).enumerate() {
        let op = remote_op(
            "far",
            Hlc::new(5 + index as u64, 0),
            kind,
            entity,
            "/k",
            OpChange::Set(json!(1)),
        );
        store.receive_from(Some("s"), &[op]).unwrap();
    }
    let in_dataset = |dataset| {
        let found = store.pending_for_remote("r", &[dataset], 100).unwrap();
        found
            .iter()
            .filter(|o| settings.contains(&o.op.kind.as_str()))
            .count()
    };
    assert_eq!(in_dataset(Dataset::Library), 3);
    assert_eq!(in_dataset(Dataset::Saves), 0);
    assert_eq!(in_dataset(Dataset::Playtime), 0);
}
