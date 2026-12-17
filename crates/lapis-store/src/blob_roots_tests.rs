use std::collections::BTreeMap;

use lapis_domain::{BlobRef, ConfigFileSwap, ConfigProfile, ConfigTarget, SaveLineageEntry};

use crate::Store;
use crate::test_support::{at, game};

fn hex(c: char) -> String {
    c.to_string().repeat(64)
}

fn store() -> Store {
    Store::open_in_memory_as(Some("pc")).unwrap()
}

fn entry(game_id: uuid::Uuid, save_id: &str, second: u32) -> SaveLineageEntry {
    SaveLineageEntry {
        game_id,
        provider: "local".into(),
        save_id: save_id.into(),
        device_id: Some("pc".into()),
        saved_at: at(second),
        recorded_at: at(second),
        ..Default::default()
    }
}

#[test]
fn every_manifest_of_the_history_is_a_root() {
    let store = store();
    let id = store.upsert_game(&game(70)).unwrap();
    store
        .append_local_save(&entry(id, "a", 1), &hex('1'))
        .unwrap();
    store
        .append_local_save(&entry(id, "b", 2), &hex('2'))
        .unwrap();

    let roots = store.blob_roots().unwrap();

    assert_eq!(roots.manifests, [hex('1'), hex('2')].into());
    assert_eq!(roots.blobs, roots.manifests);
}

#[test]
fn the_newest_head_of_a_device_keeps_its_manifest_without_history() {
    let store = store();
    let id = store.upsert_game(&game(70)).unwrap();
    store
        .append_local_save(&entry(id, "a", 1), &hex('1'))
        .unwrap();
    store
        .append_local_save(&entry(id, "b", 2), &hex('2'))
        .unwrap();
    store
        .lock()
        .execute("DELETE FROM save_lineage", [])
        .unwrap();

    let roots = store.blob_roots().unwrap();

    // `a` is no longer the head; `b` is.
    assert_eq!(roots.manifests, [hex('2')].into());
}

#[test]
fn the_files_of_live_profiles_are_roots_and_a_removed_profile_is_not() {
    let store = store();
    let id = store.upsert_game(&game(70)).unwrap();
    let mut deck = ConfigProfile::new("Deck", ConfigTarget::Default);
    deck.files = vec![ConfigFileSwap {
        live_path: "p".into(),
        stored_path: "a.ini".into(),
    }];
    let copy = BlobRef {
        blob: hex('c'),
        size_bytes: 1,
        media_type: None,
    };
    let blobs = BTreeMap::from([(deck.id, BTreeMap::from([("a.ini".to_owned(), copy)]))]);
    store
        .set_config_profiles(id, std::slice::from_ref(&deck), &blobs)
        .unwrap();
    assert_eq!(store.blob_roots().unwrap().blobs, [hex('c')].into());
    assert!(store.blob_roots().unwrap().manifests.is_empty());

    store
        .set_config_profiles(id, &[], &BTreeMap::new())
        .unwrap();

    assert!(store.blob_roots().unwrap().blobs.is_empty());
}

fn remote(id: &str, datasets: Vec<lapis_domain::Dataset>) -> crate::RemoteRow {
    crate::RemoteRow {
        remote_id: id.into(),
        extension_id: "ext".into(),
        name: id.into(),
        datasets,
        sync_private_datasets: false,
        config: serde_json::json!({}),
        created_at: at(1),
        updated_at: at(1),
    }
}

fn saved(store: &Store) {
    let id = store.upsert_game(&game(70)).unwrap();
    store
        .append_local_save(&entry(id, "a", 1), &hex('1'))
        .unwrap();
}

#[test]
fn without_an_instance_no_unpushed_blob_is_a_root() {
    let store = store();
    saved(&store);
    assert_eq!(store.unpushed_blob_roots().unwrap(), Default::default());
}

#[test]
fn a_blob_stays_a_root_until_every_instance_has_the_op() {
    use lapis_domain::Dataset;
    let store = store();
    for id in ["r", "s"] {
        store
            .insert_remote(&remote(id, Dataset::ALL.to_vec()))
            .unwrap();
    }
    saved(&store);
    let roots = store.unpushed_blob_roots().unwrap();
    assert_eq!(roots.manifests, [hex('1')].into());
    assert_eq!(roots.blobs, [hex('1')].into());

    let newest = store.newest_op_seq().unwrap();
    store.advance_pushed("r", newest, 0).unwrap();
    assert_eq!(
        store.unpushed_blob_roots().unwrap().manifests,
        [hex('1')].into()
    );

    store.advance_pushed("s", newest, 0).unwrap();
    assert_eq!(store.unpushed_blob_roots().unwrap(), Default::default());
}

#[test]
fn an_instance_without_the_dataset_does_not_hold_the_blob() {
    use lapis_domain::Dataset;
    let store = store();
    store
        .insert_remote(&remote("r", vec![Dataset::Playtime]))
        .unwrap();
    saved(&store);
    assert!(store.unpushed_blob_roots().unwrap().blobs.is_empty());
}

#[test]
fn ops_received_through_an_instance_are_not_its_to_push() {
    use lapis_domain::Dataset;
    let store = store();
    store
        .insert_remote(&remote("r", Dataset::ALL.to_vec()))
        .unwrap();
    saved(&store);
    store
        .lock()
        .execute(
            "UPDATE sync_ops SET remote_id = 'r' WHERE kind = 'saveNode'",
            [],
        )
        .unwrap();
    assert!(store.unpushed_blob_roots().unwrap().blobs.is_empty());

    store
        .insert_remote(&remote("s", Dataset::ALL.to_vec()))
        .unwrap();
    assert_eq!(
        store.unpushed_blob_roots().unwrap().blobs,
        [hex('1')].into()
    );
}

#[test]
fn the_files_of_pending_config_profiles_and_media_are_roots() {
    use lapis_domain::Dataset;
    let store = store();
    store
        .insert_remote(&remote("r", Dataset::ALL.to_vec()))
        .unwrap();
    let id = store.upsert_game(&game(70)).unwrap();
    let mut deck = ConfigProfile::new("Deck", ConfigTarget::Default);
    deck.files = vec![ConfigFileSwap {
        live_path: "p".into(),
        stored_path: "a.ini".into(),
    }];
    let copy = BlobRef {
        blob: hex('c'),
        size_bytes: 1,
        media_type: None,
    };
    let blobs = BTreeMap::from([(deck.id, BTreeMap::from([("a.ini".to_owned(), copy)]))]);
    store
        .set_config_profiles(id, std::slice::from_ref(&deck), &blobs)
        .unwrap();
    // The profile is removed again, but its op has not been pushed.
    store
        .set_config_profiles(id, &[], &BTreeMap::new())
        .unwrap();

    assert!(
        store
            .unpushed_blob_roots()
            .unwrap()
            .blobs
            .contains(&hex('c'))
    );
    assert!(store.blob_roots().unwrap().blobs.is_empty());
}
