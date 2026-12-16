use std::collections::BTreeMap;

use lapis_domain::MediaOverride;
use uuid::Uuid;

use crate::Store;
use crate::test_support::{all_ops, game};

fn hex(c: char) -> String {
    c.to_string().repeat(64)
}

fn store() -> Store {
    Store::open_in_memory_as(Some("pc")).unwrap()
}

fn with_cover(store: &Store, size: Option<u64>) -> (Uuid, String) {
    let id = store.upsert_game(&game(1)).unwrap();
    let path = format!("{id}/user/{}.png", hex('a'));
    let local = MediaOverride::Local {
        path: path.clone(),
        size_bytes: size,
    };
    store
        .edit_game(id, |g| {
            g.user.cover = Some(local);
            Ok(())
        })
        .unwrap();
    (id, path)
}

fn cover_ops(store: &Store) -> Vec<serde_json::Value> {
    all_ops(store)
        .into_iter()
        .filter(|op| op.op.field == "/user/cover")
        .filter_map(|op| op.op.value)
        .filter(|value| !value.is_null())
        .collect()
}

#[test]
fn local_media_lists_every_override_with_its_size() {
    let store = store();
    let (id, path) = with_cover(&store, None);
    assert_eq!(store.local_media().unwrap(), vec![(id, path, None)]);
}

#[test]
fn a_local_without_size_travels_as_a_path_until_its_size_is_set() {
    let store = store();
    let (id, path) = with_cover(&store, None);
    assert_eq!(cover_ops(&store)[0]["kind"], "local");

    let sizes = BTreeMap::from([(path.clone(), 42)]);
    assert!(store.set_media_sizes(&sizes).unwrap());

    let ops = cover_ops(&store);
    assert_eq!(ops.len(), 2);
    assert_eq!(
        ops[1],
        serde_json::json!({"blob": hex('a'), "sizeBytes": 42, "mediaType": "image/png"})
    );
    assert_eq!(store.local_media().unwrap(), vec![(id, path, Some(42))]);
}

#[test]
fn setting_sizes_twice_appends_once() {
    let store = store();
    let (_, path) = with_cover(&store, None);
    let sizes = BTreeMap::from([(path, 42)]);
    assert!(store.set_media_sizes(&sizes).unwrap());
    let before = all_ops(&store).len();
    assert!(!store.set_media_sizes(&sizes).unwrap());
    assert_eq!(all_ops(&store).len(), before);
}

#[test]
fn media_blobs_are_gc_roots() {
    let store = store();
    with_cover(&store, Some(3));
    assert!(store.blob_roots().unwrap().blobs.contains(&hex('a')));
}
