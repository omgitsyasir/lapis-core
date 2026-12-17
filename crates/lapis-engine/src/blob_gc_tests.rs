use std::collections::BTreeMap;
use std::fs;
use std::time::{Duration, SystemTime};

use lapis_domain::{
    BlobRef, CanonicalId, ConfigFileSwap, ConfigProfile, ConfigTarget, GameEntity, ManifestFile,
    SaveLineageEntry, SnapshotCategory, SnapshotManifest,
};
use lapis_fs::BlobStore;
use tempfile::TempDir;

use super::*;

const DAY: Duration = Duration::from_secs(86_400);

struct Bed {
    dir: TempDir,
    store: Store,
    blobs: BlobStore,
}

impl Bed {
    fn new() -> Self {
        let dir = TempDir::new().unwrap();
        let store = Store::open_as(dir.path().join("records.db"), Some("pc")).unwrap();
        let blobs = BlobStore::in_data_dir(dir.path());
        Self { dir, store, blobs }
    }

    /// A blob last written `age` ago.
    fn blob(&self, content: &[u8], age: Duration) -> String {
        let (hex, _) = self.blobs.put_bytes(content).unwrap();
        let path = self.blobs.path(&hex).unwrap();
        let file = fs::OpenOptions::new().write(true).open(path).unwrap();
        file.set_modified(SystemTime::now() - age).unwrap();
        hex
    }

    fn game(&self) -> uuid::Uuid {
        let game = GameEntity::new(CanonicalId::steam(70), "Game".to_owned());
        self.store.upsert_game(&game).unwrap()
    }

    fn collect(&self) -> SweepReport {
        collect(&self.store, self.dir.path(), SystemTime::now()).unwrap()
    }
}

#[test]
fn what_the_history_refers_to_stays_and_the_rest_goes_when_old() {
    let bed = Bed::new();
    let game = bed.game();
    let file = bed.blob(b"slot", 3 * DAY);
    let manifest = SnapshotManifest {
        files: vec![ManifestFile {
            rule: "r".into(),
            path: "slot".into(),
            size: 4,
            blake3: file.clone(),
            category: SnapshotCategory::Save,
        }],
    };
    let (manifest_hex, _) = bed.blobs.put_bytes(&manifest.to_canonical_bytes()).unwrap();
    let at = chrono::Utc::now();
    let entry = SaveLineageEntry {
        game_id: game,
        provider: "local".into(),
        save_id: "saves:blake3:x".into(),
        device_id: Some("pc".into()),
        saved_at: at,
        recorded_at: at,
        ..Default::default()
    };
    bed.store.append_local_save(&entry, &manifest_hex).unwrap();
    let unreferenced = bed.blob(b"nobody wants this", 3 * DAY);
    let fresh = bed.blob(b"just written", Duration::from_secs(60));

    let report = bed.collect();

    assert_eq!((report.deleted, report.failed), (1, 0));
    assert!(bed.blobs.contains(&file));
    assert!(bed.blobs.contains(&manifest_hex));
    assert!(bed.blobs.contains(&fresh));
    assert!(!bed.blobs.contains(&unreferenced));
}

#[test]
fn live_profiles_and_older_snapshot_manifests_keep_their_files() {
    let bed = Bed::new();
    let game = bed.game();
    let copy = bed.blob(b"video", 3 * DAY);
    let mut profile = ConfigProfile::new("tv", ConfigTarget::Default);
    profile.files = vec![ConfigFileSwap {
        live_path: "video.ini".into(),
        stored_path: "video.ini".into(),
    }];
    let refs = BTreeMap::from([(
        profile.id,
        BTreeMap::from([(
            "video.ini".to_owned(),
            BlobRef {
                blob: copy.clone(),
                size_bytes: 5,
                media_type: None,
            },
        )]),
    )]);
    bed.store
        .set_config_profiles(game, std::slice::from_ref(&profile), &refs)
        .unwrap();
    let legacy = bed.blob(b"legacy save", 3 * DAY);
    let manifest =
        format!(r#"{{"files":[{{"rule":"r","relative":"a","size":11,"blake3":"{legacy}"}}]}}"#);
    let path = bed
        .dir
        .path()
        .join(format!("save-snapshots/{game}/snapshots/x.json"));
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, manifest).unwrap();

    assert_eq!(bed.collect().deleted, 0);
    assert!(bed.blobs.contains(&copy) && bed.blobs.contains(&legacy));

    // The profile goes: its copy is no longer wanted.
    bed.store
        .set_config_profiles(game, &[], &BTreeMap::new())
        .unwrap();
    assert_eq!(bed.collect().deleted, 1);
    assert!(!bed.blobs.contains(&copy));
    assert!(bed.blobs.contains(&legacy));
}

#[test]
fn incoming_files_are_never_collected() {
    let bed = Bed::new();
    let half = bed.blobs.incoming_path().unwrap();
    fs::write(&half, b"being written").unwrap();
    let file = fs::OpenOptions::new().write(true).open(&half).unwrap();
    file.set_modified(SystemTime::now() - 30 * DAY).unwrap();

    assert_eq!(bed.collect().deleted, 0);
    assert!(half.exists());
}

#[tokio::test]
async fn the_task_ends_at_shutdown() {
    let (stop, stopping) = watch::channel(false);
    let task = start(Weak::new(), stopping);

    stop.send_replace(true);

    // Long before the first collection would have been due.
    tokio::time::timeout(Duration::from_secs(10), task)
        .await
        .unwrap()
        .unwrap();
}

fn instance(id: &str) -> lapis_store::RemoteRow {
    let now = chrono::Utc::now();
    lapis_store::RemoteRow {
        remote_id: id.into(),
        extension_id: "ext".into(),
        name: id.into(),
        datasets: lapis_domain::Dataset::SELECTABLE.to_vec(),
        sync_private_datasets: false,
        config: serde_json::json!({}),
        created_at: now,
        updated_at: now,
    }
}

#[test]
fn a_blob_that_only_an_unpushed_op_names_stays_until_every_instance_has_the_op() {
    let bed = Bed::new();
    let game = bed.game();
    let file = bed.blob(b"video settings", 3 * DAY);
    let mut deck = ConfigProfile::new("Deck", ConfigTarget::Default);
    deck.files = vec![ConfigFileSwap {
        live_path: "p".into(),
        stored_path: "a.ini".into(),
    }];
    let copy = BlobRef {
        blob: file.clone(),
        size_bytes: 14,
        media_type: None,
    };
    let copies = BTreeMap::from([(deck.id, BTreeMap::from([("a.ini".to_owned(), copy)]))]);
    bed.store
        .set_config_profiles(game, std::slice::from_ref(&deck), &copies)
        .unwrap();
    // Removed again: nothing in the database names the file any more, but its op is unsent.
    bed.store
        .set_config_profiles(game, &[], &BTreeMap::new())
        .unwrap();
    for id in ["r", "s"] {
        bed.store.insert_remote(&instance(id)).unwrap();
    }

    assert_eq!(bed.collect().deleted, 0);
    assert!(bed.blobs.contains(&file));

    let newest = bed.store.newest_op_seq().unwrap();
    bed.store.advance_pushed("r", newest, 0).unwrap();
    assert_eq!(bed.collect().deleted, 0, "one instance still lacks it");
    assert!(bed.blobs.contains(&file));

    bed.store.advance_pushed("s", newest, 0).unwrap();
    assert_eq!(bed.collect().deleted, 1);
    assert!(!bed.blobs.contains(&file));
}
