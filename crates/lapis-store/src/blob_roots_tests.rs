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
