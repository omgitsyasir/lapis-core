use std::fs;

use chrono::{TimeZone, Utc};
use lapis_domain::{CanonicalId, GameEntity, SaveLineageEntry, SnapshotManifest};
use lapis_fs::{BlobStore, hash_bytes};
use lapis_store::Store;
use tempfile::TempDir;
use uuid::Uuid;

use super::*;
use crate::{FileFilter, SaveLocation, SaveSession, SnapshotCategory, capture};

fn put(root: &Path, relative: &str, text: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

#[test]
fn old_per_game_blobs_move_into_the_store_once() {
    let dir = TempDir::new().unwrap();
    let store_dir = dir.path().join("save-snapshots");
    let blobs = BlobStore::in_data_dir(dir.path());
    let (good, other) = (hash_bytes(b"slot"), hash_bytes(b"other"));
    put(&store_dir, &format!("g1/blobs/{good}"), "slot");
    put(&store_dir, &format!("g2/blobs/{good}"), "slot");
    put(&store_dir, &format!("g2/blobs/{other}"), "tampered");
    put(&store_dir, "g2/blobs/notes.txt", "mine");
    put(&store_dir, "g3/snapshots/x.json", "{}");

    let report = migrate_snapshot_blobs(&store_dir, &blobs).unwrap();

    assert_eq!(
        report,
        MigrateReport {
            moved: 1,
            already: 1,
            corrupt: 1,
            failed: 0
        }
    );
    assert_eq!(blobs.read_verified(&good).unwrap(), b"slot");
    assert!(!blobs.contains(&other));
    assert!(store_dir.join(format!("g2/blobs/{other}")).exists());
    assert!(!store_dir.join("g1/blobs").exists());
    assert!(store_dir.join("g3/snapshots/x.json").exists());

    // Nothing more to move; the corrupt file is still counted.
    let again = migrate_snapshot_blobs(&store_dir, &blobs).unwrap();
    assert_eq!(
        again,
        MigrateReport {
            corrupt: 1,
            ..Default::default()
        }
    );
    let nothing = migrate_snapshot_blobs(&dir.path().join("none"), &blobs).unwrap();
    assert_eq!(nothing, MigrateReport::default());
}

struct History {
    dir: TempDir,
    store: Store,
    game: Uuid,
    save: std::path::PathBuf,
}

impl History {
    fn new() -> Self {
        let store = Store::open_in_memory_as(Some("pc")).unwrap();
        let game = store
            .upsert_game(&GameEntity::new(CanonicalId::steam(70), "Game".to_owned()))
            .unwrap();
        let dir = TempDir::new().unwrap();
        let save = dir.path().join("game");
        Self {
            dir,
            store,
            game,
            save,
        }
    }

    fn store_dir(&self) -> std::path::PathBuf {
        self.dir.path().join("save-snapshots")
    }

    fn location(&self) -> SaveLocation {
        SaveLocation {
            rule: "{InstallDir}".into(),
            path: self.save.clone(),
            broad: false,
            ignore_case: false,
            filter: FileFilter::default(),
            category: SnapshotCategory::Save,
        }
    }

    /// What an earlier build recorded: a snapshot and a lineage row, no node.
    fn legacy_save(&self, text: &str, parent: Option<&str>, second: u32) -> String {
        put(self.dir.path(), "game/slot.sav", text);
        let captured = capture(&[self.location()]).unwrap();
        let snapshots = SnapshotStore::new(&self.store_dir(), self.game);
        let id = snapshots.save(&captured).unwrap().unwrap();
        let at = Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, second).unwrap();
        self.store
            .append_save(&SaveLineageEntry {
                game_id: self.game,
                provider: "local".into(),
                save_id: id.clone(),
                parent_save_id: parent.map(str::to_owned),
                device_id: Some("pc".into()),
                saved_at: at,
                recorded_at: at,
                ..Default::default()
            })
            .unwrap();
        id
    }

    fn node_ops(&self, kind: &str) -> usize {
        let ops = self.store.ops_since(0, 2000).unwrap();
        ops.iter().filter(|l| l.op.kind == kind).count()
    }
}

#[test]
fn older_history_gets_nodes_oldest_first_and_a_head() {
    let h = History::new();
    let a = h.legacy_save("one", None, 1);
    let b = h.legacy_save("two", Some(&a), 2);
    let blobs = BlobStore::in_data_dir(h.dir.path());

    assert_eq!(
        backfill_save_nodes(&h.store, &h.store_dir(), &blobs).unwrap(),
        2
    );

    assert_eq!(h.node_ops("saveNode"), 2);
    assert_eq!(h.node_ops("saveHead"), 1);
    let nodes: Vec<_> = h
        .store
        .ops_since(0, 2000)
        .unwrap()
        .into_iter()
        .filter(|l| l.op.kind == "saveNode")
        .collect();
    let first = &nodes[0].op;
    let second = nodes[1].op.value.clone().unwrap();
    assert_eq!(second["parents"][0], first.entity.as_str());
    // The manifest is a blob that parses.
    let manifest = first.value.as_ref().unwrap()["manifest"].as_str().unwrap();
    let bytes = blobs.read_verified(manifest).unwrap();
    let parsed: SnapshotManifest = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(parsed.files[0].path, "slot.sav");
    assert_eq!(parsed.files[0].rule, "{InstallDir}");
    assert_eq!(parsed.files[0].blake3, hash_bytes(b"one"));
    let head = h.store.save_head(h.game).unwrap().unwrap();
    assert_eq!(head.save_id, b);

    // A second open adds nothing.
    let before = h.store.newest_op_seq().unwrap();
    assert_eq!(
        backfill_save_nodes(&h.store, &h.store_dir(), &blobs).unwrap(),
        0
    );
    assert_eq!(h.store.newest_op_seq().unwrap(), before);
}

#[test]
fn a_save_whose_snapshot_is_gone_is_skipped_and_kept_for_later() {
    let h = History::new();
    let a = h.legacy_save("one", None, 1);
    let hex = a.trim_start_matches("saves:blake3:");
    fs::remove_file(
        h.store_dir()
            .join(format!("{}/snapshots/{hex}.json", h.game)),
    )
    .unwrap();
    let blobs = BlobStore::in_data_dir(h.dir.path());

    assert_eq!(
        backfill_save_nodes(&h.store, &h.store_dir(), &blobs).unwrap(),
        0
    );

    assert_eq!(h.store.saves_without_node().unwrap().len(), 1);
    assert_eq!(h.node_ops("saveNode"), 0);
}

#[test]
fn snapshot_manifests_name_the_files_to_keep() {
    let h = History::new();
    h.legacy_save("one", None, 1);
    h.legacy_save("two", None, 2);
    put(&h.store_dir(), "g/snapshots/broken.json", "not json");

    let roots = snapshot_blob_roots(&h.store_dir()).unwrap();

    assert_eq!(roots, [hash_bytes(b"one"), hash_bytes(b"two")].into());
    assert!(
        snapshot_blob_roots(&h.dir.path().join("none"))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn a_new_save_lands_in_the_shared_store_with_its_node() {
    let h = History::new();
    put(h.dir.path(), "game/slot.sav", "fresh");
    let session = SaveSession::new(&h.store, &h.store_dir(), h.game, "pc", vec![h.location()]);

    session.pre_launch(Utc::now()).unwrap();

    let hash = hash_bytes(b"fresh");
    let blobs = BlobStore::in_data_dir(h.dir.path());
    assert!(blobs.verify(&hash).unwrap());
    assert!(!h.store_dir().join(format!("{}/blobs", h.game)).exists());
    assert_eq!((h.node_ops("saveNode"), h.node_ops("saveHead")), (1, 1));
    let roots = h.store.blob_roots().unwrap();
    let manifest = roots.manifests.iter().next().unwrap();
    let parsed: SnapshotManifest =
        serde_json::from_slice(&blobs.read_verified(manifest).unwrap()).unwrap();
    assert_eq!(parsed.files[0].blake3, hash);
}

#[test]
fn restoring_a_beta8_snapshot_reads_the_blobs_an_old_build_left_in_the_game_folder() {
    let h = History::new();
    let binary: Vec<u8> = (0..=255u8).cycle().take(5000).collect();
    fs::create_dir_all(&h.save).unwrap();
    fs::write(h.save.join("other.bin"), &binary).unwrap();
    let id = h.legacy_save("slot text", None, 1);

    // The layout of the earlier build: every blob under <game>/blobs/, none in the store.
    let shared = h.dir.path().join("blobs");
    let legacy = h.store_dir().join(h.game.to_string()).join("blobs");
    fs::create_dir_all(&legacy).unwrap();
    for shard in fs::read_dir(&shared).unwrap() {
        let shard = shard.unwrap().path();
        for blob in fs::read_dir(&shard).unwrap() {
            let blob = blob.unwrap().path();
            fs::rename(&blob, legacy.join(blob.file_name().unwrap())).unwrap();
        }
    }
    assert!(!BlobStore::in_data_dir(h.dir.path()).contains(&hash_bytes(b"slot text")));
    fs::write(h.save.join("slot.sav"), "changed").unwrap();
    fs::remove_file(h.save.join("other.bin")).unwrap();
    let session = SaveSession::new(&h.store, &h.store_dir(), h.game, "pc", vec![h.location()]);

    session
        .restore(&id, Utc.with_ymd_and_hms(2026, 1, 2, 0, 0, 0).unwrap())
        .unwrap();

    assert_eq!(fs::read(h.save.join("slot.sav")).unwrap(), b"slot text");
    assert_eq!(fs::read(h.save.join("other.bin")).unwrap(), binary);
}
