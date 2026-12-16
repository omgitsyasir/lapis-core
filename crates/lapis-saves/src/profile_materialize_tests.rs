use std::fs;

use lapis_domain::{CanonicalId, ConfigFileSwap, ConfigTarget, GameEntity};
use lapis_fs::hash_bytes;
use tempfile::TempDir;

use super::*;

struct Setup {
    dir: TempDir,
    store: Store,
    blobs: BlobStore,
    game: Uuid,
    profile: ConfigProfile,
}

fn swap(live: &str, stored: String) -> ConfigFileSwap {
    ConfigFileSwap {
        live_path: live.into(),
        stored_path: stored,
    }
}

/// A game with one received profile of two files: `present`'s blob is in the store, the other's
/// is not.
fn setup() -> Setup {
    let dir = TempDir::new().unwrap();
    let blobs = BlobStore::in_data_dir(dir.path());
    let store = Store::open_in_memory().unwrap();
    let mut game = GameEntity::new(CanonicalId::steam(70), "Game".to_owned());
    let mut profile = ConfigProfile::new("Deck", ConfigTarget::Default);
    let (present, _) = blobs.put_bytes(b"settings").unwrap();
    let absent = hash_bytes(b"not stored here");
    profile.files = vec![
        swap(
            "%APPDATA%/G/a.ini",
            format!("sync/{}/{present}", profile.id),
        ),
        swap("%APPDATA%/G/b.ini", format!("sync/{}/{absent}", profile.id)),
        swap("%APPDATA%/G/own.ini", "own.ini".into()),
    ];
    game.config_profiles = vec![profile.clone()];
    let game = store.upsert_game(&game).unwrap();
    Setup {
        dir,
        store,
        blobs,
        game,
        profile,
    }
}

fn folder(setup: &Setup) -> std::path::PathBuf {
    setup
        .dir
        .path()
        .join("config-profiles")
        .join(setup.game.to_string())
}

#[test]
fn present_blobs_are_written_and_absent_ones_counted() {
    let setup = setup();

    let report = materialize_profiles(&setup.store, setup.dir.path(), &setup.blobs).unwrap();

    assert_eq!(
        report,
        MaterializeReport {
            written: 1,
            missing: 1,
            pruned: 0
        }
    );
    let path = setup.profile.files[0].stored_path.clone();
    assert_eq!(fs::read(folder(&setup).join(path)).unwrap(), b"settings");
    // The profile's own, non-received file is not this function's business.
    assert!(!folder(&setup).join("own.ini").exists());
}

#[test]
fn a_file_already_there_is_left_as_edited_and_a_second_call_writes_nothing() {
    let setup = setup();
    materialize_profiles(&setup.store, setup.dir.path(), &setup.blobs).unwrap();
    let path = folder(&setup).join(&setup.profile.files[0].stored_path);
    fs::write(&path, "edited by a session").unwrap();

    let report = materialize_profiles(&setup.store, setup.dir.path(), &setup.blobs).unwrap();

    assert_eq!(report.written, 0);
    assert_eq!(fs::read(&path).unwrap(), b"edited by a session");
}

#[test]
fn only_unreferenced_sync_files_are_pruned() {
    let setup = setup();
    materialize_profiles(&setup.store, setup.dir.path(), &setup.blobs).unwrap();
    let base = folder(&setup);
    let stale = base.join(format!("sync/{}/{}", setup.profile.id, "0".repeat(64)));
    let other_profile = base.join(format!("sync/{}/x", Uuid::new_v4()));
    let outside = base.join("own.ini");
    fs::create_dir_all(other_profile.parent().unwrap()).unwrap();
    for path in [&stale, &other_profile, &outside] {
        fs::write(path, "x").unwrap();
    }

    let report = materialize_profiles(&setup.store, setup.dir.path(), &setup.blobs).unwrap();

    assert_eq!(report.pruned, 2);
    assert!(!stale.exists());
    assert!(!other_profile.exists());
    assert!(outside.exists());
    assert!(base.join(&setup.profile.files[0].stored_path).exists());
}
