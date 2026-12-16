use std::fs;

use lapis_domain::{CanonicalId, ConfigFileSwap, ConfigTarget, GameEntity};
use lapis_fs::hash_bytes;
use tempfile::TempDir;

use super::*;

fn profile() -> ConfigProfile {
    let mut profile = ConfigProfile::new("Deck", ConfigTarget::Default);
    let swap = |live: &str, stored: &str| ConfigFileSwap {
        live_path: live.into(),
        stored_path: stored.into(),
    };
    profile.files = vec![
        swap("%APPDATA%/G/a.ini", "a.ini"),
        swap("%APPDATA%/G/b.ini", "sub\\b.ini"),
        swap("%APPDATA%/G/missing.ini", "missing.ini"),
        swap("%APPDATA%/G/escape.ini", "../escape.ini"),
    ];
    profile
}

fn put(dir: &TempDir, game: Uuid, relative: &str, text: &str) {
    let path = dir
        .path()
        .join("config-profiles")
        .join(game.to_string())
        .join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

#[test]
fn stored_copies_are_hashed_in_and_the_rest_is_left_out() {
    let dir = TempDir::new().unwrap();
    let blobs = BlobStore::in_data_dir(dir.path());
    let game = Uuid::new_v4();
    put(&dir, game, "a.ini", "one");
    put(&dir, game, "sub/b.ini", "two!");
    put(&dir, game, "../escape.ini", "outside");
    let profile = profile();

    let stored = profile_blobs(dir.path(), &blobs, game, std::slice::from_ref(&profile)).unwrap();

    let copies = &stored[&profile.id];
    assert_eq!(copies.len(), 2);
    assert_eq!(copies["a.ini"].blob, hash_bytes(b"one"));
    assert_eq!(copies["a.ini"].size_bytes, 3);
    assert_eq!(copies["sub\\b.ini"].blob, hash_bytes(b"two!"));
    assert!(blobs.verify(&hash_bytes(b"one")).unwrap());
    assert!(!blobs.contains(&hash_bytes(b"outside")));
}

#[test]
fn publishing_appends_the_ops_once() {
    let dir = TempDir::new().unwrap();
    let store = Store::open_in_memory().unwrap();
    let mut game = GameEntity::new(CanonicalId::steam(70), "Game".to_owned());
    let profile = profile();
    game.config_profiles = vec![profile.clone()];
    let id = store.upsert_game(&game).unwrap();
    put(&dir, id, "a.ini", "one");

    assert_eq!(publish_profiles(&store, dir.path(), id).unwrap(), 1);
    assert_eq!(publish_profiles(&store, dir.path(), id).unwrap(), 0);

    put(&dir, id, "a.ini", "one, edited");
    assert_eq!(publish_profiles(&store, dir.path(), id).unwrap(), 1);
    assert_eq!(
        publish_profiles(&store, dir.path(), Uuid::new_v4()).unwrap(),
        0
    );
}
