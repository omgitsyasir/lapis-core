use std::collections::BTreeMap;

use lapis_domain::{BlobRef, ConfigFileSwap, ConfigProfile, ConfigTarget, ProfileBlobs};
use uuid::Uuid;

use crate::test_support::game;
use crate::{LoggedOp, Store, StoreError};

fn profile(name: &str) -> ConfigProfile {
    let mut profile = ConfigProfile::new(name, ConfigTarget::Default);
    profile.files = vec![ConfigFileSwap {
        live_path: "%APPDATA%/G/a.ini".into(),
        stored_path: "a.ini".into(),
    }];
    profile
}

fn blobs(profile: &ConfigProfile, c: char) -> ProfileBlobs {
    let copy = BlobRef {
        blob: c.to_string().repeat(64),
        size_bytes: 12,
        media_type: None,
    };
    BTreeMap::from([(profile.id, BTreeMap::from([("a.ini".to_owned(), copy)]))])
}

fn profile_ops(store: &Store) -> Vec<LoggedOp> {
    let ops = store.ops_since(0, 2000).unwrap();
    ops.into_iter()
        .filter(|l| l.op.kind == "configProfile")
        .collect()
}

fn setup() -> (Store, Uuid) {
    let store = Store::open_in_memory().unwrap();
    let id = store.upsert_game(&game(70)).unwrap();
    (store, id)
}

#[test]
fn a_new_profile_is_one_op_holding_its_blob_references() {
    let (store, id) = setup();
    let deck = profile("Deck");

    store
        .set_config_profiles(id, std::slice::from_ref(&deck), &blobs(&deck, 'a'))
        .unwrap();

    let ops = profile_ops(&store);
    assert_eq!(ops.len(), 1);
    assert_eq!(ops[0].op.entity, deck.id.to_string());
    assert_eq!(ops[0].op.field, "");
    let value = ops[0].op.value.clone().unwrap();
    assert_eq!(value["gameId"], id.to_string());
    assert_eq!(value["name"], "Deck");
    assert_eq!(value["files"][0]["blob"], "a".repeat(64));
    assert_eq!(value["files"][0]["sizeBytes"], 12);
    assert_eq!(value["files"][0]["livePath"], "%APPDATA%/G/a.ini");
}

#[test]
fn an_unchanged_set_appends_nothing_and_a_change_appends_one() {
    let (store, id) = setup();
    let mut deck = profile("Deck");
    let set = |p: &ConfigProfile, c| {
        store
            .set_config_profiles(id, std::slice::from_ref(p), &blobs(p, c))
            .unwrap();
    };
    set(&deck, 'a');
    set(&deck, 'a');
    assert_eq!(profile_ops(&store).len(), 1);

    deck.name = "Deck 2".into();
    set(&deck, 'a');
    assert_eq!(profile_ops(&store).len(), 2);

    set(&deck, 'b');
    assert_eq!(profile_ops(&store).len(), 3);
}

#[test]
fn a_removed_profile_is_a_tombstone_and_can_come_back() {
    let (store, id) = setup();
    let deck = profile("Deck");
    let none = ProfileBlobs::new();
    store
        .set_config_profiles(id, std::slice::from_ref(&deck), &blobs(&deck, 'a'))
        .unwrap();

    store.set_config_profiles(id, &[], &none).unwrap();
    let ops = profile_ops(&store);
    assert_eq!(ops.len(), 2);
    assert_eq!(ops[1].op.tombstone, Some(true));
    assert_eq!(ops[1].op.entity, deck.id.to_string());

    store.set_config_profiles(id, &[], &none).unwrap();
    assert_eq!(profile_ops(&store).len(), 2);

    store
        .set_config_profiles(id, std::slice::from_ref(&deck), &blobs(&deck, 'a'))
        .unwrap();
    assert_eq!(profile_ops(&store).len(), 3);
}

#[test]
fn noting_after_a_blob_change_appends_one_op() {
    let (store, id) = setup();
    let deck = profile("Deck");
    store
        .set_config_profiles(id, std::slice::from_ref(&deck), &blobs(&deck, 'a'))
        .unwrap();

    assert_eq!(
        store.note_config_profiles(id, &blobs(&deck, 'a')).unwrap(),
        0
    );
    assert_eq!(
        store.note_config_profiles(id, &blobs(&deck, 'b')).unwrap(),
        1
    );
    assert_eq!(profile_ops(&store).len(), 2);
}

#[test]
fn a_file_without_a_stored_copy_carries_only_where_it_goes() {
    let (store, id) = setup();
    let deck = profile("Deck");

    store
        .set_config_profiles(id, std::slice::from_ref(&deck), &ProfileBlobs::new())
        .unwrap();

    let value = profile_ops(&store)[0].op.value.clone().unwrap();
    assert_eq!(
        value["files"][0],
        serde_json::json!({"livePath": "%APPDATA%/G/a.ini"})
    );
}

#[test]
fn another_games_profiles_are_left_alone() {
    let (store, id) = setup();
    let other = store.upsert_game(&game(71)).unwrap();
    let deck = profile("Deck");
    store
        .set_config_profiles(id, std::slice::from_ref(&deck), &blobs(&deck, 'a'))
        .unwrap();

    store
        .set_config_profiles(other, &[], &ProfileBlobs::new())
        .unwrap();
    assert_eq!(
        store
            .note_config_profiles(other, &ProfileBlobs::new())
            .unwrap(),
        0
    );

    assert_eq!(profile_ops(&store).len(), 1);
}

#[test]
fn an_unknown_game_has_no_profiles_to_note() {
    let (store, _) = setup();
    assert_eq!(
        store
            .note_config_profiles(Uuid::new_v4(), &ProfileBlobs::new())
            .unwrap(),
        0
    );
    assert!(matches!(
        store.set_config_profiles(Uuid::new_v4(), &[], &ProfileBlobs::new()),
        Err(StoreError::NotFound { .. })
    ));
}
