use lapis_domain::{BlobRef, ProfileBlobs};
use lapis_domain::{ConfigFileSwap, ConfigProfile, ConfigTarget, GameState, Hlc, OpChange};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::Store;
use crate::test_support::{all_ops, game, remote_op};

const BLOB: &str = "ab00000000000000000000000000000000000000000000000000000000000001";
const BLOB2: &str = "ab00000000000000000000000000000000000000000000000000000000000002";

/// One base for the whole run, so ops built at different moments keep their order.
fn wall() -> u64 {
    static BASE: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *BASE.get_or_init(|| u64::try_from(chrono::Utc::now().timestamp_millis()).unwrap() + 10_000)
}

fn profile_op(offset: u64, profile: Uuid, game: Uuid, files: Value) -> Value {
    let value =
        json!({"gameId": game, "name": "Deck", "target": {"type": "default"}, "files": files});
    let hlc = Hlc::new(wall() + offset, 0);
    remote_op(
        "b",
        hlc,
        "configProfile",
        &profile.to_string(),
        "",
        OpChange::Set(value),
    )
}

fn profiles(store: &Store, game: Uuid) -> Vec<ConfigProfile> {
    store.game(game).unwrap().unwrap().config_profiles
}

fn fixture() -> (Store, Uuid) {
    let store = Store::open_in_memory_as(Some("me")).unwrap();
    let id = store.upsert_game(&game(1)).unwrap();
    (store, id)
}

#[test]
fn a_received_profile_is_stored_with_a_sync_path_per_file() {
    let (store, id) = fixture();
    let profile = Uuid::new_v4();
    let files = json!([{"livePath": "%APPDATA%/g/a.ini", "blob": BLOB, "sizeBytes": 12},
                       {"livePath": "%APPDATA%/g/b.ini"}]);

    let (_, report) = store
        .receive_batch(&[profile_op(0, profile, id, files)])
        .unwrap();

    assert!(report.profiles_changed.contains(&id));
    let stored = profiles(&store, id);
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].name, "Deck");
    assert_eq!(
        stored[0].files,
        [ConfigFileSwap {
            live_path: "%APPDATA%/g/a.ini".into(),
            stored_path: format!("sync/{profile}/{BLOB}"),
        }]
    );
}

#[test]
fn a_tombstone_removes_the_profile_and_the_newest_op_wins() {
    let (store, id) = fixture();
    let profile = Uuid::new_v4();
    let tombstone = remote_op(
        "b",
        Hlc::new(wall() + 5, 0),
        "configProfile",
        &profile.to_string(),
        "",
        OpChange::Tombstone,
    );
    store
        .receive_batch(&[profile_op(0, profile, id, json!([]))])
        .unwrap();
    assert_eq!(profiles(&store, id).len(), 1);

    store.receive_batch(&[tombstone]).unwrap();
    assert!(profiles(&store, id).is_empty());

    // An older set arriving later changes nothing.
    store
        .receive_batch(&[profile_op(2, profile, id, json!([]))])
        .unwrap();
    assert!(profiles(&store, id).is_empty());
}

#[test]
fn a_profile_of_a_running_game_waits_until_it_exits() {
    let store = Store::open_in_memory_as(Some("me")).unwrap();
    let mut entity = game(1);
    entity.state = GameState::Installed;
    let id = store.upsert_game(&entity).unwrap();
    store.claim_running(id).unwrap();
    let profile = Uuid::new_v4();

    let (_, report) = store
        .receive_batch(&[profile_op(0, profile, id, json!([]))])
        .unwrap();
    assert_eq!((report.applied, report.deferred), (0, 1));
    assert!(profiles(&store, id).is_empty());

    store.release_running(id).unwrap();
    let report = store.apply_pending().unwrap();
    assert_eq!(report.applied, 1);
    assert_eq!(profiles(&store, id).len(), 1);
}

#[test]
fn a_file_without_a_blob_keeps_what_this_record_has_for_it() {
    let (store, id) = fixture();
    let profile = Uuid::new_v4();
    let with = json!([{"livePath": "a.ini", "blob": BLOB, "sizeBytes": 1}]);
    store
        .receive_batch(&[profile_op(0, profile, id, with)])
        .unwrap();

    let without = json!([{"livePath": "a.ini"}, {"livePath": "c.ini"}]);
    store
        .receive_batch(&[profile_op(1, profile, id, without)])
        .unwrap();

    let files = &profiles(&store, id)[0].files;
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].stored_path, format!("sync/{profile}/{BLOB}"));
}

#[test]
fn a_received_profile_is_not_sent_back() {
    let (store, id) = fixture();
    let profile = Uuid::new_v4();
    let files = json!([{"livePath": "a.ini", "blob": BLOB, "sizeBytes": 1}]);
    store
        .receive_batch(&[profile_op(0, profile, id, files)])
        .unwrap();
    let before = all_ops(&store).len();

    let appended = store
        .note_config_profiles(id, &ProfileBlobs::new())
        .unwrap();

    assert_eq!(appended, 0);
    assert_eq!(all_ops(&store).len(), before);

    // A blob this device really has is a change worth an op.
    let mut blobs = ProfileBlobs::new();
    let copy = BlobRef {
        blob: BLOB2.into(),
        size_bytes: 9,
        media_type: None,
    };
    blobs
        .entry(profile)
        .or_default()
        .insert(format!("sync/{profile}/{BLOB}"), copy);
    assert_eq!(store.note_config_profiles(id, &blobs).unwrap(), 1);
}

#[test]
fn a_profile_moves_to_the_game_its_newest_op_names() {
    let (store, first) = fixture();
    let second = store.upsert_game(&game(2)).unwrap();
    let profile = Uuid::new_v4();
    store
        .receive_batch(&[profile_op(0, profile, first, json!([]))])
        .unwrap();

    store
        .receive_batch(&[profile_op(1, profile, second, json!([]))])
        .unwrap();

    assert!(profiles(&store, first).is_empty());
    assert_eq!(profiles(&store, second)[0].id, profile);
    let local = ConfigProfile::new("x", ConfigTarget::Default);
    assert_ne!(local.id, profile);
}
