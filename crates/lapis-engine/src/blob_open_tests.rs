use lapis_domain::SaveLineageEntry;
use lapis_fs::{BlobStore, hash_bytes};

use crate::test_support::Bed;

fn kinds(store: &lapis_store::Store) -> Vec<String> {
    let ops = store.ops_since(0, 2000).unwrap();
    ops.into_iter().map(|l| l.op.kind).collect()
}

/// A game with a save that an earlier build stored under `save-snapshots/<game>/blobs/`.
fn old_install(bed: &Bed) -> (uuid::Uuid, String) {
    let id = bed.game(70);
    let device = bed.store().device_id().unwrap();
    let blob = hash_bytes(b"old slot");
    let rule = "{InstallDir}/save";
    bed.put(
        &format!("data/save-snapshots/{id}/blobs/{blob}"),
        "old slot",
    );
    let stream = format!("lapis-saves-v1\nfile\t8\t{blob}\t{rule}\tslot.sav\n");
    let hex = hash_bytes(stream.as_bytes());
    let manifest = format!(
        r#"{{"files":[{{"rule":"{rule}","relative":"slot.sav","size":8,"blake3":"{blob}"}}]}}"#
    );
    bed.put(
        &format!("data/save-snapshots/{id}/snapshots/{hex}.json"),
        &manifest,
    );
    let at = chrono::Utc::now();
    bed.store()
        .append_save(&SaveLineageEntry {
            game_id: id,
            provider: "local".into(),
            save_id: format!("saves:blake3:{hex}"),
            device_id: Some(device),
            saved_at: at,
            recorded_at: at,
            ..Default::default()
        })
        .unwrap();
    (id, blob)
}

#[tokio::test]
async fn the_first_open_after_an_upgrade_moves_blobs_and_writes_nodes_once() {
    let bed = Bed::new();
    let (id, blob) = old_install(&bed);

    let (engine, _) = bed.open().await;
    engine.shutdown().await;

    let blobs = BlobStore::in_data_dir(&bed.path("data"));
    assert!(blobs.verify(&blob).unwrap());
    assert!(
        !bed.path(&format!("data/save-snapshots/{id}/blobs"))
            .exists()
    );
    let store = bed.store();
    let kinds_after_first = kinds(&store);
    for kind in ["saveNode", "saveHead", "configProfile"] {
        assert_eq!(
            kinds_after_first.iter().filter(|k| *k == kind).count(),
            1,
            "{kind}"
        );
    }
    let node = store.save_head(id).unwrap().unwrap();
    assert_eq!(node.provider, "local");
    let manifests = store.blob_roots().unwrap().manifests;
    assert_eq!(manifests.len(), 1);
    let seq = store.newest_op_seq().unwrap();
    drop(store);

    let (engine, _) = bed.open().await;
    engine.shutdown().await;

    assert_eq!(bed.store().newest_op_seq().unwrap(), seq);
}

#[tokio::test]
async fn profile_edits_a_crashed_session_left_are_published_at_open() {
    let bed = Bed::new();
    let id = bed.game(70);
    let (engine, _) = bed.open().await;
    engine.shutdown().await;
    let store = bed.store();
    let before = kinds(&store)
        .iter()
        .filter(|k| *k == "configProfile")
        .count();
    assert_eq!(before, 1);
    drop(store);

    bed.put(
        &format!("data/config-profiles/{id}/video.ini"),
        "tv video, edited",
    );
    let (engine, _) = bed.open().await;
    engine.shutdown().await;

    let after = kinds(&bed.store())
        .iter()
        .filter(|k| *k == "configProfile")
        .count();
    assert_eq!(after, 2);
}

#[tokio::test]
async fn received_ops_that_were_stored_but_not_applied_are_applied_at_open() {
    use lapis_domain::{Hlc, OpChange};
    let bed = Bed::new();
    let id = uuid::Uuid::new_v4();
    let op = |wall, field: &str, value: serde_json::Value| {
        let kind = lapis_domain::OpKind::Game;
        let hlc = Hlc::new(wall, 0);
        let op = lapis_domain::SyncOp::local(
            "far",
            hlc,
            kind,
            &id.to_string(),
            field,
            OpChange::Set(value),
        );
        serde_json::to_value(op).unwrap()
    };
    let store = bed.store();
    store
        .append_received(&[
            op(1, "", serde_json::json!({})),
            op(2, "/canonicalId", serde_json::json!("steam:9")),
            op(3, "/title", serde_json::json!("Far")),
        ])
        .unwrap();
    assert!(store.game(id).unwrap().is_none());
    drop(store);

    let (engine, _) = bed.open().await;
    engine.shutdown().await;

    assert_eq!(bed.store().game(id).unwrap().unwrap().title, "Far");
}
